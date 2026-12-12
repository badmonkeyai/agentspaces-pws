/*
 * Copyright 2026 Bad Monkey, Inc.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      https://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package ai.badmonkey.agentspaces.pws;

import ai.badmonkey.agentspaces.identity.FileKeystore;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import org.springframework.boot.SpringApplication;
import org.springframework.context.ConfigurableApplicationContext;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.channels.FileChannel;
import java.nio.channels.FileLock;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;

/**
 * Starts a PWS (agentspaces-pws.md PWS-P-01, PWS-P-02, PWS-P-05): takes the directory's lock so a
 * second PWS on it refuses, writes the first-start {@code pws.yml}, checks the ports, loads or
 * creates the peer's key, founds the home group with that key when the PWS has none, writes the
 * starter configuration for every group it founded or joined, and boots Spring with it.
 */
public final class Pws {

    private static final String DIRECTORY_ARG = "--pws.directory=";
    private static final String HTTP_ARG = "--pws.http.port=";

    private Pws() {
    }

    /**
     * Starts a PWS.
     *
     * @param args Spring Boot arguments; {@code --pws.directory=<dir>} moves the directory
     * @return the running PWS, to close
     */
    public static Running start(String... args) {
        List<String> list = new ArrayList<>(List.of(args));
        PwsDirectory directory = PwsDirectory.defaultDirectory();
        boolean given = false;
        for (String arg : list) {
            if (arg.startsWith(DIRECTORY_ARG)) {
                directory = new PwsDirectory(Path.of(arg.substring(DIRECTORY_ARG.length())));
                given = true;
            }
        }
        if (!given) {
            // Only when absent: Spring joins a repeated command-line property with a comma.
            list.add(DIRECTORY_ARG + directory.root().toAbsolutePath());
        }
        OwnerFiles.directory(directory.root());
        // The private keys and the token are judged, never narrowed: one readable by others refuses the start.
        OwnerFiles.tighten(directory.root(), directory.keys().resolve("peer.key"),
                directory.keys().resolve("peer-x25519.key"), directory.token());
        if (list.stream().noneMatch(a -> a.startsWith("--logging.file.name="))) {
            // The process log goes to a file as well as the console, rolled at 10 MB with five kept (PWS-Q-MNT-02).
            OwnerFiles.directory(directory.processLog().getParent());
            list.add("--logging.file.name=" + directory.processLog().toAbsolutePath());
            list.add("--logging.logback.rollingpolicy.max-file-size=10MB");
            list.add("--logging.logback.rollingpolicy.max-history=5");
            list.add("--logging.logback.rollingpolicy.total-size-cap=60MB");
        }
        Lock lock = Lock.take(directory.lock());
        try {
            if (!Files.exists(directory.settings())) {
                OwnerFiles.write(directory.settings(), Settings.firstStart());
            }
            Settings settings = Settings.read(directory.settings(), list);
            Ports.requireFree(settings.httpPort(), "pws.http.port");
            Ports.requireFree(settings.peerPort(), "pws.peer.port");
            if (settings.console()) {
                Ports.requireFree(settings.consolePort(), "pws.console.port");
            }
            Running running = new Running(directory, lock, list);
            running.boot();
            return running;
        } catch (RuntimeException e) {
            lock.close();
            throw e;
        }
    }

    /** A running PWS. */
    public static final class Running implements AutoCloseable {

        private final PwsDirectory directory;
        private final Lock lock;
        private final List<String> args;
        private final PwsControl control = new PwsControl();
        /** Sign-ins outlive a restart: the browser stays signed in across a change to the groups. */
        private final PwsAuth auth;
        private volatile ConfigurableApplicationContext context;

        Running(PwsDirectory directory, Lock lock, List<String> args) {
            this.directory = directory;
            this.lock = lock;
            this.args = new ArrayList<>(args);
            this.auth = new PwsAuth(TokenFile.loadOrCreate(directory.token()), java.time.InstantSource.system());
            control.attach(this);
        }

        /** Writes the configuration from the founding and join stores, and boots Spring with it. */
        synchronized void boot() {
            Settings settings = Settings.read(directory.settings(), args);
            OwnerFiles.directory(directory.keys());
            PeerIdentity identity = FileKeystore.loadOrCreate(directory.keys());
            OwnerFiles.requirePrivate(directory.keys().resolve("peer.key"), directory.token());
            FoundingStore foundings = new FoundingStore(directory.groups());
            foundings.home(identity, settings.admission(), Instant.now());
            OwnerFiles.write(directory.generated(), GeneratedConfig.render(directory, settings, foundings.all(),
                    new JoinStore(directory.groups()).all()));
            List<String> run = new ArrayList<>(args);
            // Later locations win: the developer's pws.yml over what the PWS generates.
            run.add("--spring.config.additional-location=optional:file:" + directory.generated().toAbsolutePath()
                    + ",optional:file:" + directory.settings().toAbsolutePath());
            SpringApplication application = new SpringApplication(PwsApplication.class);
            application.addInitializers(c -> {
                c.getBeanFactory().registerSingleton("pwsControl", control);
                c.getBeanFactory().registerSingleton("pwsAuth", auth);
            });
            context = application.run(run.toArray(String[]::new));
        }

        /**
         * Boots again with the configuration the stores hold now, on the same HTTP port; when that fails,
         * runs {@code rollback} and boots the configuration that worked.
         */
        synchronized void reload(String reason, Runnable rollback) {
            int port = context.getBean(PwsHttp.class).port();
            args.removeIf(a -> a.startsWith(HTTP_ARG));
            args.add(HTTP_ARG + port);
            context.getBean(PwsLog.class).write("pws.restarting", null, null, "the PWS restarts: " + reason,
                    java.util.Map.of());
            context.close();
            try {
                boot();
            } catch (RuntimeException e) {
                if (rollback != null) {
                    rollback.run();
                }
                boot();
                context.getBean(PwsLog.class).write("pws.change-undone", null, null,
                        "the change was undone: " + reason + ": " + e.getMessage(), java.util.Map.of());
                throw e;
            }
        }

        public ConfigurableApplicationContext context() {
            return context;
        }

        /** The HTTP address, {@code http://127.0.0.1:<port>}. */
        public String url() {
            return context.getBean(PwsHttp.class).url();
        }

        @Override
        public void close() {
            try {
                context.close();
            } finally {
                lock.close();
            }
        }
    }

    /** The directory's lock, held while the PWS runs. */
    static final class Lock implements AutoCloseable {

        private final FileChannel channel;
        private final FileLock lock;

        private Lock(FileChannel channel, FileLock lock) {
            this.channel = channel;
            this.lock = lock;
        }

        static Lock take(Path file) {
            try {
                FileChannel channel = FileChannel.open(file, StandardOpenOption.CREATE, StandardOpenOption.WRITE);
                FileLock lock;
                try {
                    lock = channel.tryLock();
                } catch (java.nio.channels.OverlappingFileLockException e) {
                    lock = null;
                }
                if (lock == null) {
                    channel.close();
                    throw new IllegalStateException("another PWS is running on " + file.getParent()
                            + "; stop it first, or start this one with --pws.directory=<another directory>");
                }
                return new Lock(channel, lock);
            } catch (IOException e) {
                throw new UncheckedIOException("cannot lock " + file, e);
            }
        }

        @Override
        public void close() {
            try {
                if (lock.isValid()) {
                    lock.release();
                }
                channel.close();
            } catch (IOException ignored) {
                // the process exit releases it anyway
            }
        }
    }
}
