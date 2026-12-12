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

import java.io.File;
import java.io.IOException;
import java.io.PrintStream;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * {@code agentspaces-pws service install|uninstall|status [--dry-run] [--pws.*=...]} (agentspaces-pws.md
 * PWS-P-07): runs the PWS at login as this user, a launchd agent on macOS
 * ({@code ~/Library/LaunchAgents/ai.badmonkey.agentspaces.pws.plist}) or a systemd user unit on Linux
 * ({@code ~/.config/systemd/user/agentspaces-pws.service}). The service runs this jar with this Java and
 * the {@code --pws.*} arguments given, under umask 077 so every file it makes is owner-only, restarts it when it
 * fails (not when it stops cleanly), and sends its
 * standard output and error to {@code <pws dir>/logs/service.log}; the PWS's own log rolls beside it.
 * {@code --dry-run} prints the file and the commands and changes nothing.
 */
final class PwsService {

    static final String LABEL = "ai.badmonkey.agentspaces.pws";
    static final String UNIT = "agentspaces-pws.service";
    private static final String PATH_SEPARATOR = File.pathSeparator;

    /** Runs a command and returns its exit status; the tests stand in for launchctl and systemctl. */
    @FunctionalInterface
    interface Runner {
        int run(List<String> command);

        /** As {@link #run} with the command's output discarded (the polls after a bootout). */
        default int runQuietly(List<String> command) {
            return run(command);
        }
    }

    private final Path userHome;
    private final boolean mac;
    private final Path java;
    private final Path jar;
    private final Path pwsDirectory;
    private final Runner runner;
    private final PrintStream out;
    private final String uid;
    /** Waits between launchctl checks; the tests stand in for it so they never sleep. */
    private java.util.function.LongConsumer pause = PwsService::sleep;

    /** How long a reinstall waits for the old service to go after {@code launchctl bootout}. */
    static final long BOOTOUT_WAIT_MILLIS = 10_000;
    static final long POLL_MILLIS = 250;
    /** {@code launchctl bootstrap} tries, a second apart: it answers 5 while a bootout is still settling. */
    static final int BOOTSTRAP_TRIES = 4;

    PwsService(Path userHome, String osName, Path java, Path jar, Path pwsDirectory, String uid, Runner runner,
               PrintStream out) {
        this.userHome = userHome;
        this.mac = osName.toLowerCase(Locale.ROOT).contains("mac");
        this.java = java;
        this.jar = jar;
        this.pwsDirectory = pwsDirectory;
        this.uid = uid;
        this.runner = runner;
        this.out = out;
    }

    /** The command line entry: {@code service <install|uninstall|status> [--dry-run] [--pws.*=...]}. */
    static int main(String[] args) {
        if (args.length < 2 || !List.of("install", "uninstall", "status").contains(args[1])) {
            System.err.println("usage: java -jar agentspaces-pws.jar service install|uninstall|status [--dry-run]"
                    + " [--java=<path>] [--pws.directory=<dir> ...]");
            return 2;
        }
        String os = System.getProperty("os.name", "");
        String lower = os.toLowerCase(Locale.ROOT);
        if (!lower.contains("mac") && !lower.contains("linux")) {
            System.err.println("agentspaces-pws: service install knows macOS (launchd) and Linux (systemd); this is " + os);
            return 2;
        }
        String classPath = System.getProperty("java.class.path", "");
        if (!classPath.endsWith(".jar") || classPath.contains(PATH_SEPARATOR)) {
            System.err.println("agentspaces-pws: run this from the jar: java -jar agentspaces-pws-<version>-exec.jar service ...");
            return 2;
        }
        Path jar = Path.of(classPath).toAbsolutePath();
        // java.home has its links resolved (an SDK manager's "current" becomes one version's directory), so
        // --java names the command to keep, such as ~/.sdkman/candidates/java/current/bin/java.
        Path java = Path.of(System.getProperty("java.home"), "bin", "java");
        PwsDirectory directory = PwsDirectory.defaultDirectory();
        List<String> pwsArgs = new ArrayList<>();
        boolean dryRun = false;
        for (int i = 2; i < args.length; i++) {
            String arg = args[i];
            if (arg.equals("--dry-run")) {
                dryRun = true;
            } else if (arg.startsWith("--java=")) {
                java = Path.of(arg.substring("--java=".length())).toAbsolutePath();
                if (!Files.isExecutable(java)) {
                    System.err.println("agentspaces-pws: --java names no runnable file: " + java);
                    return 2;
                }
            } else if (arg.startsWith("--pws.")) {
                if (arg.startsWith("--pws.directory=")) {
                    directory = new PwsDirectory(Path.of(arg.substring("--pws.directory=".length())).toAbsolutePath());
                    arg = "--pws.directory=" + directory.root();
                }
                pwsArgs.add(arg);
            } else {
                System.err.println("agentspaces-pws: service takes --dry-run, --java=<path>, and --pws.* settings, not " + arg);
                return 2;
            }
        }
        String uid = uid();
        PwsService service = new PwsService(Path.of(System.getProperty("user.home")), os, java, jar, directory.root(),
                uid, new Runner() {
                    @Override
                    public int run(List<String> command) {
                        return exec(command, false);
                    }

                    @Override
                    public int runQuietly(List<String> command) {
                        return exec(command, true);
                    }
                }, System.out);
        return switch (args[1]) {
            case "install" -> service.install(pwsArgs, dryRun);
            case "uninstall" -> service.uninstall(dryRun);
            default -> service.status();
        };
    }

    /** The service file: the plist on macOS, the unit on Linux. */
    Path file() {
        return mac ? userHome.resolve("Library/LaunchAgents/" + LABEL + ".plist")
                : userHome.resolve(".config/systemd/user/" + UNIT);
    }

    Path serviceLog() {
        return pwsDirectory.resolve("logs").resolve("service.log");
    }

    int install(List<String> pwsArgs, boolean dryRun) {
        List<String> command = new ArrayList<>(List.of(java.toString(), "-jar", jar.toString()));
        command.addAll(pwsArgs);
        String text = mac ? plist(command) : unit(command);
        List<List<String>> steps = mac
                ? List.of(List.of("launchctl", "bootout", "gui/" + uid + "/" + LABEL),
                        List.of("launchctl", "bootstrap", "gui/" + uid, file().toString()))
                : List.of(List.of("systemctl", "--user", "daemon-reload"),
                        List.of("systemctl", "--user", "enable", "--now", UNIT));
        if (dryRun) {
            out.println("# would write " + file());
            out.print(text);
            steps.forEach(step -> out.println("# would run: " + String.join(" ", step)));
            return 0;
        }
        try {
            Files.createDirectories(file().getParent());
            OwnerFiles.directory(serviceLog().getParent());
            Files.writeString(file(), text, StandardCharsets.UTF_8);
        } catch (IOException e) {
            throw new UncheckedIOException("cannot write " + file(), e);
        }
        out.println("Wrote " + file());
        if (mac) {
            if (!launchdSwap(steps.get(0), steps.get(1))) {
                return 1;
            }
        } else {
            for (List<String> step : steps) {
                int status = runner.run(step);
                if (status != 0) {
                    out.println("agentspaces-pws: " + String.join(" ", step) + " exited " + status);
                    return 1;
                }
            }
        }
        out.println("The PWS now starts at login and restarts when it fails. Its output goes to " + serviceLog()
                + "; java -jar " + jar.getFileName() + " service uninstall removes it.");
        return 0;
    }

    /**
     * macOS: boots out a service already loaded, so the new file takes, then bootstraps it. {@code bootout}
     * returns before launchd has removed the service, and a {@code bootstrap} in that window fails with
     * "5: Input/output error", leaving nothing loaded; so this waits until {@code launchctl print} no longer
     * finds the label, and tries the bootstrap again while it still answers 5.
     */
    private boolean launchdSwap(List<String> bootout, List<String> bootstrap) {
        List<String> print = List.of("launchctl", "print", "gui/" + uid + "/" + LABEL);
        if (runner.run(bootout) == 0) { // it was loaded: wait for it to go
            long waited = 0;
            while (runner.runQuietly(print) == 0) {
                if (waited >= BOOTOUT_WAIT_MILLIS) {
                    out.println("agentspaces-pws: the old service is still loaded " + waited / 1000
                            + " s after launchctl bootout; trying to load the new one anyway");
                    break;
                }
                pause.accept(POLL_MILLIS);
                waited += POLL_MILLIS;
            }
        }
        int status = 0;
        for (int attempt = 1; attempt <= BOOTSTRAP_TRIES; attempt++) {
            status = runner.run(bootstrap);
            if (status == 0) {
                return true;
            }
            if (attempt < BOOTSTRAP_TRIES) {
                pause.accept(1_000);
            }
        }
        out.println("agentspaces-pws: " + String.join(" ", bootstrap) + " exited " + status + " after "
                + BOOTSTRAP_TRIES + " tries. The service file is written but not loaded; run that command once"
                + " launchctl print " + print.get(2) + " no longer finds it, or run service install again.");
        return false;
    }

    /** Stands in for the waits between launchctl checks (tests). */
    PwsService pause(java.util.function.LongConsumer pause) {
        this.pause = pause;
        return this;
    }

    private static void sleep(long millis) {
        try {
            Thread.sleep(millis);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    int uninstall(boolean dryRun) {
        List<List<String>> steps = mac
                ? List.of(List.of("launchctl", "bootout", "gui/" + uid + "/" + LABEL))
                : List.of(List.of("systemctl", "--user", "disable", "--now", UNIT));
        List<String> after = mac ? List.of() : List.of("systemctl", "--user", "daemon-reload");
        if (dryRun) {
            steps.forEach(step -> out.println("# would run: " + String.join(" ", step)));
            out.println("# would remove " + file());
            if (!after.isEmpty()) {
                out.println("# would run: " + String.join(" ", after));
            }
            return 0;
        }
        if (!Files.exists(file())) {
            out.println("No service installed (" + file() + " is missing).");
            return 0;
        }
        steps.forEach(runner::run); // a service already stopped makes these fail, which is fine
        try {
            Files.deleteIfExists(file());
        } catch (IOException e) {
            throw new UncheckedIOException("cannot remove " + file(), e);
        }
        if (!after.isEmpty()) {
            runner.run(after);
        }
        out.println("Removed " + file() + "; the PWS no longer starts at login.");
        return 0;
    }

    int status() {
        if (!Files.exists(file())) {
            out.println("not installed (" + file() + " is missing)");
            return 3;
        }
        out.println("installed: " + file());
        int status = runner.run(mac ? List.of("launchctl", "print", "gui/" + uid + "/" + LABEL)
                : List.of("systemctl", "--user", "is-active", UNIT));
        out.println(status == 0 ? "loaded" : "not loaded (exit " + status + ")");
        return status == 0 ? 0 : 3;
    }

    String plist(List<String> command) {
        StringBuilder args = new StringBuilder();
        for (String arg : command) {
            args.append("        <string>").append(xml(arg)).append("</string>\n");
        }
        return """
                <?xml version="1.0" encoding="UTF-8"?>
                <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
                <plist version="1.0">
                <dict>
                    <key>Label</key>
                    <string>%s</string>
                    <key>ProgramArguments</key>
                    <array>
                %s    </array>
                    <key>RunAtLoad</key>
                    <true/>
                    <key>KeepAlive</key>
                    <dict>
                        <key>SuccessfulExit</key>
                        <false/>
                    </dict>
                    <key>ThrottleInterval</key>
                    <integer>10</integer>
                    <key>ProcessType</key>
                    <string>Background</string>
                    <key>Umask</key>
                    <integer>63</integer>
                    <key>StandardOutPath</key>
                    <string>%s</string>
                    <key>StandardErrorPath</key>
                    <string>%s</string>
                </dict>
                </plist>
                """.formatted(LABEL, args, xml(serviceLog().toString()), xml(serviceLog().toString()));
    }

    String unit(List<String> command) {
        StringBuilder exec = new StringBuilder();
        for (String arg : command) {
            if (!exec.isEmpty()) {
                exec.append(' ');
            }
            exec.append(systemdQuote(arg));
        }
        return """
                [Unit]
                Description=AgentSpaces personal workspace
                After=network-online.target

                [Service]
                ExecStart=%s
                Restart=on-failure
                RestartSec=10
                UMask=0077
                StandardOutput=append:%s
                StandardError=append:%s

                [Install]
                WantedBy=default.target
                """.formatted(exec, systemdPath(serviceLog()), systemdPath(serviceLog()));
    }

    static String xml(String text) {
        return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;");
    }

    /** One ExecStart word: double-quoted, with systemd's escapes for {@code \}, {@code "}, and specifiers. */
    static String systemdQuote(String word) {
        requireOneLine(word);
        return "\"" + word.replace("\\", "\\\\").replace("\"", "\\\"").replace("%", "%%").replace("$", "$$") + "\"";
    }

    private static String systemdPath(Path path) {
        String text = path.toString();
        requireOneLine(text);
        if (text.contains(" ")) {
            throw new IllegalArgumentException("systemd cannot append output to a path with a space: " + text);
        }
        return text.replace("%", "%%");
    }

    private static void requireOneLine(String text) {
        if (text.chars().anyMatch(c -> c < 0x20)) {
            throw new IllegalArgumentException("a control character in a service argument: " + text);
        }
    }

    private static int exec(List<String> command, boolean quiet) {
        try {
            ProcessBuilder builder = new ProcessBuilder(command);
            if (quiet) {
                builder.redirectOutput(ProcessBuilder.Redirect.DISCARD).redirectError(ProcessBuilder.Redirect.DISCARD)
                        .redirectInput(ProcessBuilder.Redirect.INHERIT);
            } else {
                builder.inheritIO();
            }
            return builder.start().waitFor();
        } catch (IOException e) {
            System.err.println("agentspaces-pws: cannot run " + command.get(0) + ": " + e.getMessage());
            return 127;
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return 130;
        }
    }

    private static String uid() {
        try {
            Object uid = Files.getAttribute(Path.of(System.getProperty("user.home")), "unix:uid");
            return String.valueOf(uid);
        } catch (IOException | UnsupportedOperationException | IllegalArgumentException e) {
            try {
                Process id = new ProcessBuilder("id", "-u").start();
                String text = new String(id.getInputStream().readAllBytes(), StandardCharsets.US_ASCII).strip();
                if (id.waitFor() == 0 && text.matches("[0-9]+")) {
                    return text;
                }
            } catch (IOException ignored) {
                // fall through
            } catch (InterruptedException interrupted) {
                Thread.currentThread().interrupt();
            }
            throw new IllegalStateException("cannot tell this user's id for launchctl");
        }
    }
}
