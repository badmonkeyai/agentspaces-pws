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

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

/** PWS-P-07: the service files and the commands, with launchctl and systemctl stood in for; nothing is installed. */
class PwsServiceTest {

    @TempDir
    Path home;

    private final List<List<String>> ran = new ArrayList<>();
    private final ByteArrayOutputStream printed = new ByteArrayOutputStream();

    private PwsService service(String os, int status) {
        return service(os, command -> status);
    }

    private PwsService service(String os, java.util.function.ToIntFunction<List<String>> answer) {
        return new PwsService(home, os, Path.of("/opt/jdk 25/bin/java"), Path.of("/apps/agentspaces-pws-0.7.0-exec.jar"),
                home.resolve(".agentspaces/pws"), "501", command -> {
                    ran.add(command);
                    return answer.applyAsInt(command);
                }, new PrintStream(printed, true, StandardCharsets.UTF_8)).pause(millis -> paused.add(millis));
    }

    private final List<Long> paused = new ArrayList<>();

    /**
     * launchd as launchctl shows it: bootout of a loaded label answers 0 and leaves it loaded for {@code lingers}
     * more prints (bootout returns before the service is gone), during which bootstrap answers 5; bootout of a
     * label not loaded answers 3; print answers 113 for a label not loaded.
     */
    private static final class FakeLaunchd implements java.util.function.ToIntFunction<List<String>> {
        boolean loaded;
        int lingers;
        int settling;

        FakeLaunchd(boolean loaded, int lingers) {
            this.loaded = loaded;
            this.lingers = lingers;
        }

        @Override
        public int applyAsInt(List<String> command) {
            switch (command.get(1)) {
                case "bootout" -> {
                    if (!loaded) {
                        return 3;
                    }
                    settling = lingers;
                    loaded = settling > 0;
                    return 0;
                }
                case "print" -> {
                    if (settling > 0 && --settling == 0) {
                        loaded = false;
                        return 0;
                    }
                    return loaded ? 0 : 113;
                }
                case "bootstrap" -> {
                    if (loaded) {
                        return 5;
                    }
                    loaded = true;
                    return 0;
                }
                default -> {
                    return 1;
                }
            }
        }
    }

    @Test
    void onMacOsALaunchAgentRunsThisJarAtLoginAndRestartsItOnFailure() throws Exception {
        PwsService mac = service("Mac OS X", new FakeLaunchd(false, 0));
        assertThat(mac.install(List.of("--pws.directory=" + home.resolve(".agentspaces/pws")), true)).isZero();
        assertThat(mac.file()).as("a dry run writes nothing").doesNotExist();
        assertThat(ran).isEmpty();
        assertThat(printed.toString(StandardCharsets.UTF_8)).contains("# would run: launchctl bootstrap gui/501");

        assertThat(mac.install(List.of(), false)).isZero();
        Path plist = home.resolve("Library/LaunchAgents/ai.badmonkey.agentspaces.pws.plist");
        String text = Files.readString(plist);
        assertThat(text).contains("<string>/opt/jdk 25/bin/java</string>", "<string>-jar</string>",
                "<string>/apps/agentspaces-pws-0.7.0-exec.jar</string>", "<key>RunAtLoad</key>", "<key>SuccessfulExit</key>",
                "<key>Umask</key>\n    <integer>63</integer>",
                home.resolve(".agentspaces/pws/logs/service.log").toString());
        assertThat(ran).as("nothing was loaded: no wait").containsExactly(
                List.of("launchctl", "bootout", "gui/501/ai.badmonkey.agentspaces.pws"),
                List.of("launchctl", "bootstrap", "gui/501", plist.toString()));
        assertThat(mac.status()).isZero();

        ran.clear();
        assertThat(mac.uninstall(false)).isZero();
        assertThat(plist).doesNotExist();
        assertThat(ran).containsExactly(List.of("launchctl", "bootout", "gui/501/ai.badmonkey.agentspaces.pws"));
        assertThat(mac.status()).isEqualTo(3);
    }

    /** A reinstall over a loaded service: launchd still holds the old one just after bootout (bootstrap answers 5). */
    @Test
    void aReinstallWaitsForTheOldServiceToGoBeforeLoadingTheNewOne() throws Exception {
        FakeLaunchd launchd = new FakeLaunchd(true, 3);
        PwsService mac = service("Mac OS X", launchd);
        assertThat(mac.install(List.of(), false)).isZero();
        assertThat(launchd.loaded).isTrue();
        assertThat(ran.stream().map(c -> c.get(1)).toList())
                .containsExactly("bootout", "print", "print", "print", "print", "bootstrap");
        assertThat(paused).as("polled, never slept for real").containsExactly(250L, 250L, 250L);

        // launchd that never lets go: the install says so, and fails, after its tries.
        ran.clear();
        paused.clear();
        PwsService stuck = service("Mac OS X", command -> switch (command.get(1)) {
            case "bootout", "print" -> 0;
            default -> 5;
        });
        assertThat(stuck.install(List.of(), false)).isEqualTo(1);
        assertThat(ran.stream().filter(c -> c.get(1).equals("bootstrap")).count()).isEqualTo(PwsService.BOOTSTRAP_TRIES);
        assertThat(printed.toString(StandardCharsets.UTF_8)).contains("still loaded", "exited 5 after 4 tries",
                "launchctl bootstrap gui/501");
    }

    @Test
    void onLinuxASystemdUserUnitIsEnabledAndAFailedStepIsReported() throws Exception {
        PwsService linux = service("Linux", 0);
        assertThat(linux.install(List.of("--pws.http.port=7671"), false)).isZero();
        String unit = Files.readString(home.resolve(".config/systemd/user/agentspaces-pws.service"));
        assertThat(unit).contains("ExecStart=\"/opt/jdk 25/bin/java\" \"-jar\" \"/apps/agentspaces-pws-0.7.0-exec.jar\" \"--pws.http.port=7671\"",
                "Restart=on-failure", "UMask=0077", "WantedBy=default.target");
        assertThat(ran).containsExactly(List.of("systemctl", "--user", "daemon-reload"),
                List.of("systemctl", "--user", "enable", "--now", "agentspaces-pws.service"));

        ran.clear();
        assertThat(service("Linux", 1).install(List.of(), false)).as("systemctl failing fails the install").isEqualTo(1);
    }

    @Test
    void anArgumentIsQuotedForSystemdAndAControlCharacterIsRefused() {
        assertThat(PwsService.systemdQuote("a \"b\" 100% $HOME\\x")).isEqualTo("\"a \\\"b\\\" 100%% $$HOME\\\\x\"");
        assertThatThrownBy(() -> PwsService.systemdQuote("a\nExecStartPre=/bin/evil")).isInstanceOf(IllegalArgumentException.class);
        assertThat(PwsService.xml("<a & \"b\">")).isEqualTo("&lt;a &amp; &quot;b&quot;&gt;");
    }
}
