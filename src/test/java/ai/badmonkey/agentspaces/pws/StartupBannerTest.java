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

import static org.assertj.core.api.Assertions.assertThat;

class StartupBannerTest {

    @TempDir
    Path dir;

    @Test
    void startingPrintsTheBeaconTheHomeIdAndAStarterSnippetButNoSecret() throws Exception {
        int peerPort = PwsStartTest.freePort();
        PrintStream original = System.out;
        ByteArrayOutputStream captured = new ByteArrayOutputStream();
        String printed;
        AddressFile.Address address;
        String token;
        System.setOut(new PrintStream(captured, true, StandardCharsets.UTF_8));
        try (Pws.Running pws = Pws.start(PwsStartTest.args(dir, peerPort))) {
            address = AddressFile.read(dir.resolve("pws.json")).orElseThrow();
            token = Files.readString(dir.resolve("pws/token")).strip();
        } finally {
            System.setOut(original);
            printed = captured.toString(StandardCharsets.UTF_8);
        }

        assertThat(address.home()).startsWith("aspace://");
        assertThat(printed)
                .contains("beacon          " + address.url() + "/.well-known/agentspaces/beacon.json")
                .contains("home group id   " + address.home())
                .contains("home admission  open")
                .contains("peer            127.0.0.1:" + peerPort)
                .contains("peer id         " + address.peer())
                .contains("web UI          " + address.url())
                .contains("address file    " + dir.resolve("pws.json"))
                .contains("          join: " + address.home() + "\n")
                .contains("            url: " + address.url() + "/.well-known/agentspaces/beacon.json\n")
                .doesNotContain(token);
    }

    @Test
    void anInviteHomeNamesTheLocalInviteAndANetworkExposureItsBeacon() {
        StartupBanner banner = new StartupBanner("9.9.9", "http://127.0.0.1:7670", 7671, "peer-1",
                "aspace://abc", Admission.INVITE, 0, "http://192.168.1.5:7670/.well-known/agentspaces/beacon.json",
                dir.resolve("pws.json"), dir.resolve("pws"));

        assertThat(banner.render())
                .contains("home admission  invite")
                .contains("network beacon  http://192.168.1.5:7670/.well-known/agentspaces/beacon.json")
                .contains(dir.resolve("pws").resolve("local").resolve("home.invite").toString())
                .contains("java -jar agentspaces-pws-9.9.9-exec.jar open")
                .doesNotContain("console");
    }
}
