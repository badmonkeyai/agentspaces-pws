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

import ai.badmonkey.agentspaces.bootstrap.BeaconDocument;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.net.ServerSocket;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermissions;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

class PwsStartTest {

    private static final HttpClient HTTP = HttpClient.newHttpClient();

    @TempDir
    Path dir;

    static int freePort() throws Exception {
        try (ServerSocket socket = new ServerSocket(0, 0, java.net.InetAddress.getLoopbackAddress())) {
            return socket.getLocalPort();
        }
    }

    static String[] args(Path dir, int peerPort) throws Exception {
        return new String[] {"--pws.directory=" + dir.resolve("pws"), "--pws.http.port=0",
                "--pws.peer.port=" + peerPort, "--pws.address-file=" + dir.resolve("pws.json"),
                "--pws.console.port=" + freePort()};
    }

    @Test
    void aFirstStartFoundsHomeServesItsSignedBeaconAndWritesTheAddress() throws Exception {
        int peerPort = freePort();
        // What a library left group- or world-readable under the directory is narrowed at start.
        Path loose = dir.resolve("pws/content/leftover.bin");
        Files.createDirectories(loose.getParent());
        Files.writeString(loose, "x");
        Files.setPosixFilePermissions(loose, PosixFilePermissions.fromString("rw-r--r--"));
        Files.setPosixFilePermissions(loose.getParent(), PosixFilePermissions.fromString("rwxr-xr-x"));
        String home;
        String url;
        try (Pws.Running pws = Pws.start(args(dir, peerPort))) {
            url = pws.url();
            HttpResponse<byte[]> response = HTTP.send(HttpRequest.newBuilder(
                    URI.create(url + BeaconDocument.WELL_KNOWN)).build(), HttpResponse.BodyHandlers.ofByteArray());
            assertThat(response.statusCode()).isEqualTo(200);
            BeaconDocument document = BeaconDocument.parse(response.body());
            assertThat(document.verifies()).as("the PWS signs its beacon document").isTrue();
            BeaconDocument.Group group = document.groupByName("home").orElseThrow();
            home = group.id();
            assertThat(group.founding()).as("the signed founding travels in the document").isNotBlank();
            assertThat(group.seeds()).anySatisfy(s -> assertThat(s.address()).isEqualTo("127.0.0.1:" + peerPort));
            assertThat(response.headers().firstValue("ETag")).isPresent();

            AddressFile.Address address = AddressFile.read(dir.resolve("pws.json")).orElseThrow();
            assertThat(address.url()).isEqualTo(url);
            assertThat(address.home()).isEqualTo(home);
            assertThat(address.alive()).isTrue();
            assertThat(address.version()).isEqualTo(AddressFile.VERSION);
            assertThat(Files.readString(dir.resolve("pws.json"))).as("local clients find local invites here (PWS-N-09)")
                    .contains("\"directory\" : \"" + dir.resolve("pws").toAbsolutePath() + "\"");
            assertThat(PosixFilePermissions.toString(Files.getPosixFilePermissions(dir.resolve("pws.json"))))
                    .isEqualTo("rw-------");
            assertThat(Files.readString(dir.resolve("pws/pws.yml"))).contains("admission: open");
            assertThat(PosixFilePermissions.toString(Files.getPosixFilePermissions(loose))).isEqualTo("rw-------");
            assertThat(PosixFilePermissions.toString(Files.getPosixFilePermissions(loose.getParent())))
                    .isEqualTo("rwx------");
            Path processLog = dir.resolve("pws/logs/pws.log");
            assertThat(processLog).as("the process log goes to a file too (PWS-Q-MNT-02)").exists();
            assertThat(PosixFilePermissions.toString(Files.getPosixFilePermissions(processLog.getParent())))
                    .isEqualTo("rwx------");
        }
        assertThat(dir.resolve("pws.json")).as("a clean stop removes the address").doesNotExist();

        try (Pws.Running again = Pws.start(args(dir, freePort()))) {
            BeaconDocument document = BeaconDocument.parse(HTTP.send(HttpRequest.newBuilder(
                    URI.create(again.url() + BeaconDocument.WELL_KNOWN)).build(),
                    HttpResponse.BodyHandlers.ofByteArray()).body());
            assertThat(document.groupByName("home").orElseThrow().id()).as("the home group keeps its id")
                    .isEqualTo(home);
        }
    }

    @Test
    void theApiNeedsTheTokenAndALoopbackHostAndASecondPwsOnTheDirectoryRefuses() throws Exception {
        try (Pws.Running pws = Pws.start(args(dir, freePort()))) {
            String token = Files.readString(dir.resolve("pws/token")).strip();
            URI status = URI.create(pws.url() + PwsHttp.STATUS);

            assertThat(HTTP.send(HttpRequest.newBuilder(status).build(), HttpResponse.BodyHandlers.ofString())
                    .statusCode()).isEqualTo(401);
            HttpResponse<String> ok = HTTP.send(HttpRequest.newBuilder(status)
                    .header("Authorization", "Bearer " + token).build(), HttpResponse.BodyHandlers.ofString());
            assertThat(ok.statusCode()).isEqualTo(200);
            assertThat(ok.body()).contains("\"name\":\"home\"").contains("\"founded\":true")
                    .contains("\"admission\":\"open\"");

            assertThat(PwsHttp.loopbackHost("evil.example:7670")).isFalse();
            assertThat(PwsHttp.loopbackHost("127.0.0.1:7670")).isTrue();
            assertThat(PwsHttp.loopbackHost("[::1]:7670")).isTrue();
            assertThat(PwsHttp.loopbackHost("localhost")).isTrue();

            assertThatThrownBy(() -> Pws.start(args(dir, freePort()))).hasMessageContaining("another PWS is running");
            assertThat(new String(Files.readAllBytes(dir.resolve("pws.json")), StandardCharsets.UTF_8))
                    .as("the refused start left the running PWS's address alone").contains(pws.url());
        }
    }

    @Test
    void theConsoleRunsBesideThePwsByDefaultAndTurnsOff() throws Exception {
        int consolePort = freePort();
        String[] base = args(dir, freePort());
        // One value per property: Spring joins a repeated command-line property with a comma.
        String[] withConsole = base.clone();
        withConsole[base.length - 1] = "--pws.console.port=" + consolePort;
        try (Pws.Running pws = Pws.start(withConsole)) {
            HttpResponse<String> overview = HTTP.send(HttpRequest.newBuilder(
                    URI.create("http://127.0.0.1:" + consolePort + "/api/v1/overview")).build(),
                    HttpResponse.BodyHandlers.ofString());
            assertThat(overview.statusCode()).isEqualTo(200);
            String token = Files.readString(dir.resolve("pws/token")).strip();
            assertThat(HTTP.send(HttpRequest.newBuilder(URI.create(pws.url() + PwsHttp.STATUS))
                    .header("Authorization", "Bearer " + token).build(), HttpResponse.BodyHandlers.ofString()).body())
                    .contains("\"console\":\"http://127.0.0.1:" + consolePort + "\"");
        }
        String[] off = java.util.Arrays.copyOf(base, base.length + 1);
        off[base.length] = "--pws.console.enabled=false";
        try (Pws.Running pws = Pws.start(off)) {
            assertThat(Files.readString(dir.resolve("pws/.generated.yml"))).doesNotContain("console:");
            // The Groovy console's data space is held beside the harness spaces and the file notices.
            assertThat(Files.readString(dir.resolve("pws/.generated.yml")))
                    .contains("- name: harness-spaces", "- name: harness-reviews", "- name: files", "- name: data");
            String token = Files.readString(dir.resolve("pws/token")).strip();
            assertThat(HTTP.send(HttpRequest.newBuilder(URI.create(pws.url() + "/pws/api/v1/groups"))
                    .header("Authorization", "Bearer " + token).build(), HttpResponse.BodyHandlers.ofString()).body())
                    .contains("\"data\"").doesNotContain("\"notebook\"");
        }
    }

    @Test
    void aTakenPortIsNamedAndAReadableKeyIsRefused() throws Exception {
        try (ServerSocket taken = new ServerSocket(0, 1, java.net.InetAddress.getLoopbackAddress())) {
            assertThatThrownBy(() -> Pws.start(args(dir, taken.getLocalPort())))
                    .hasMessageContaining("port " + taken.getLocalPort()).hasMessageContaining("pws.peer.port");
        }
        try (Pws.Running pws = Pws.start(args(dir, freePort()))) {
            assertThat(pws.url()).startsWith("http://127.0.0.1:");
        }
        Files.setPosixFilePermissions(dir.resolve("pws/keys/peer.key"), PosixFilePermissions.fromString("rw-r--r--"));
        assertThatThrownBy(() -> Pws.start(args(dir, freePort()))).hasMessageContaining("readable by others");
    }
}
