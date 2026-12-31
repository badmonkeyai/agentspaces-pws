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

import ai.badmonkey.agentspaces.agent.AgentSpaces;
import org.springframework.context.SmartLifecycle;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;

/**
 * Runs the SFS child beside the PWS (srad/developer-tools/pws-sfs-planner.md §6.10): {@code java -jar
 * sfs-planner.jar}, the SFS Planner and the Developer SME, each a peer of its own in the home group. Starts once the
 * home group is open and the HTTP listener (and so the beacon) is up; stops the child on shutdown by closing its
 * standard input, the pipe it watches, then by signal if it is slow. The PWS runs fully without it: absent jar or
 * {@code pws.sfs.enabled=false}.
 *
 * <p>Phase 0 starts the child once. Restarts with backoff, {@code sfs.yml} and the model settings are phase 5.
 */
final class SfsChild implements SmartLifecycle {

    /** The jar's file name, beside {@code agentspaces-pws.jar}. */
    static final String JAR = "sfs-planner.jar";
    private final PwsProperties.Sfs settings;
    private final PwsDirectory directory;
    private final AgentSpaces fleet;
    private final PwsHttp http;
    private final PwsLog log;
    private volatile Process process;
    private volatile boolean started;

    SfsChild(PwsProperties properties, AgentSpaces fleet, PwsHttp http, PwsLog log) {
        this.settings = properties.getSfs();
        this.directory = properties.resolvedDirectory();
        this.fleet = fleet;
        this.http = http;
        this.log = log;
    }

    @Override
    public void start() {
        started = true;
        if (!settings.isEnabled()) {
            log.write("sfs.off", FoundingStore.HOME, null, "the SFS planner is off (pws.sfs.enabled=false)", Map.of());
            return;
        }
        Path jar = jar();
        if (jar == null || !Files.isRegularFile(jar)) {
            log.write("sfs.absent", FoundingStore.HOME, null, "no SFS planner jar"
                    + (jar == null ? " (the PWS runs from classes)" : " at " + jar), Map.of());
            return;
        }
        String home = "aspace://" + fleet.group(FoundingStore.HOME).id().value();
        launch(command(java(), jar, settings.getHeap(), home, http.url() + ai.badmonkey.agentspaces.bootstrap.BeaconDocument.WELL_KNOWN, directory.sfs()));
    }

    /** Starts {@code command} with its output appended to {@code logs/sfs-planner.log} and its stdin a pipe. */
    void launch(List<String> command) {
        try {
            OwnerFiles.directory(directory.sfs());
            Path out = directory.processLog().resolveSibling("sfs-planner.log");
            OwnerFiles.directory(out.getParent());
            process = new ProcessBuilder(command)
                    .redirectErrorStream(true)
                    .redirectOutput(ProcessBuilder.Redirect.appendTo(out.toFile()))
                    .start();
            log.write("sfs.started", FoundingStore.HOME, null, "the SFS planner started, pid " + process.pid(),
                    Map.of("pid", Long.toString(process.pid()), "log", out.toString()));
            // A child that leaves on its own (a bad setting, a failed join) is logged; stop() clears process first.
            Process child = process;
            child.onExit().thenAccept(p -> {
                if (process == child) {
                    log.write("sfs.failed", FoundingStore.HOME, null, "the SFS planner exited with code " + p.exitValue()
                            + "; see " + out, Map.of("pid", Long.toString(p.pid()), "code", Integer.toString(p.exitValue())));
                }
            });
        } catch (IOException e) {
            log.write("sfs.failed", FoundingStore.HOME, null, "the SFS planner did not start: " + e.getMessage(),
                    Map.of());
        }
    }

    /** The child's command line: no secret on it; the model key reaches the child through the environment. */
    static List<String> command(Path java, Path jar, String heap, String home, String beacon, Path sfsHome) {
        List<String> command = new ArrayList<>();
        command.add(java.toString());
        command.add("-Xmx" + heap);
        command.add("-jar");
        command.add(jar.toString());
        command.add("--sfs.join=" + home);
        command.add("--sfs.beacon=" + beacon);
        command.add("--sfs.home=" + sfsHome);
        return command;
    }

    /**
     * {@code pws.sfs.jar}, else {@code sfs-planner.jar} beside the running {@code agentspaces-pws.jar}; null when the
     * PWS runs from classes (tests, an IDE), so those never start a child by accident.
     */
    Path jar() {
        if (settings.getJar() != null) {
            return settings.getJar();
        }
        String classPath = System.getProperty("java.class.path", "");
        if (!classPath.endsWith(".jar") || classPath.contains(java.io.File.pathSeparator)) {
            return null;
        }
        return Path.of(classPath).toAbsolutePath().resolveSibling(JAR);
    }

    private static Path java() {
        return Path.of(System.getProperty("java.home"), "bin", "java");
    }

    /** The running child, if any. */
    Process process() {
        return process;
    }

    @Override
    public void stop() {
        started = false;
        Process child = process;
        process = null;
        if (child == null || !child.isAlive()) {
            return;
        }
        try {
            child.getOutputStream().close(); // the child leaves when its stdin closes (PSP-LC-04)
            if (!child.waitFor(10, TimeUnit.SECONDS)) {
                child.destroy();
                if (!child.waitFor(5, TimeUnit.SECONDS)) {
                    child.destroyForcibly();
                }
            }
        } catch (IOException e) {
            child.destroy();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            child.destroyForcibly();
        }
        log.write("sfs.stopped", FoundingStore.HOME, null, "the SFS planner stopped", Map.of());
    }

    @Override
    public boolean isRunning() {
        return started;
    }

    /** After the HTTP listener (and so the beacon and pws.json): a higher phase starts later and stops sooner. */
    @Override
    public int getPhase() {
        return Integer.MAX_VALUE - 256;
    }
}
