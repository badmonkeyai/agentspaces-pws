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
import ai.badmonkey.agentspaces.pwsclient.ClientPeer;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.net.URI;
import java.net.URLEncoder;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;

import static org.assertj.core.api.Assertions.assertThat;

/** Phase 2 (agentspaces-pws.md): found, join, and leave groups, and share and fetch files, from the API. */
class PwsActionsTest {

    private static final HttpClient HTTP = HttpClient.newHttpClient();
    private static final ObjectMapper JSON = new ObjectMapper();

    @TempDir
    Path dir;

    /** One PWS under test: its URL and token. */
    record Node(Pws.Running pws, String url, String token, int peerPort) {
    }

    private Node start(String name, int peerPort) throws Exception {
        Path home = dir.resolve(name);
        Pws.Running pws = Pws.start("--pws.directory=" + home, "--pws.http.port=0", "--pws.peer.port=" + peerPort,
                "--pws.address-file=" + dir.resolve(name + ".json"), "--pws.console.port=" + ClientPeer.freePort());
        return new Node(pws, pws.url(), Files.readString(home.resolve("token")).strip(), peerPort);
    }

    @Test
    void foundingAndLeavingAGroupRestartsInPlaceAndKeepsTheUrlAndTheSession() throws Exception {
        Node a = start("a", ClientPeer.freePort());
        try (Pws.Running ignored = a.pws()) {
            String link = PwsAuth.link(a.token(), Instant.now());
            String cookie = HTTP.send(HttpRequest.newBuilder(URI.create(a.url() + link)).build(),
                    HttpResponse.BodyHandlers.discarding()).headers().firstValue("Set-Cookie").orElseThrow();
            cookie = cookie.substring(0, cookie.indexOf(';'));

            HttpResponse<String> founded = send(a, "POST", "groups", "{\"name\":\"team\",\"admission\":\"invite\"}");
            assertThat(founded.statusCode()).isEqualTo(202);
            assertThat(JSON.readTree(founded.body()).path("restarting").asBoolean()).isTrue();
            awaitIdle(a);
            JsonNode groups = get(a, "groups");
            assertThat(groups.findValuesAsText("name")).containsExactly("home", "team");
            assertThat(groups.get(1).path("admission").asText()).isEqualTo("invite");
            assertThat(a.pws().url()).as("the same port after the restart").isEqualTo(a.url());
            assertThat(AddressFile.read(dir.resolve("a.json")).orElseThrow().url()).isEqualTo(a.url());
            assertThat(HTTP.send(HttpRequest.newBuilder(URI.create(a.url() + "/pws/api/v1/groups"))
                    .header("Cookie", cookie).build(), HttpResponse.BodyHandlers.discarding()).statusCode())
                    .as("the browser's session survives the restart").isEqualTo(200);
            BeaconDocument document = BeaconDocument.parse(HTTP.send(HttpRequest.newBuilder(
                    URI.create(a.url() + BeaconDocument.WELL_KNOWN)).build(), HttpResponse.BodyHandlers.ofByteArray()).body());
            assertThat(document.groupByName("team").orElseThrow().founding()).isNotBlank();

            assertThat(send(a, "POST", "groups", "{\"name\":\"Bad!\"}").statusCode()).isEqualTo(400);
            assertThat(send(a, "POST", "groups", "{\"name\":\"team\"}").statusCode()).isEqualTo(409);
            assertThat(HTTP.send(HttpRequest.newBuilder(URI.create(a.url() + "/pws/api/v1/groups"))
                    .header("Authorization", "Bearer " + a.token()).header("Content-Type", "text/plain")
                    .POST(HttpRequest.BodyPublishers.ofString("{\"name\":\"x\"}")).build(),
                    HttpResponse.BodyHandlers.ofString()).statusCode()).isEqualTo(400);
            String homeKey = groups.get(0).path("key").asText();
            assertThat(send(a, "DELETE", "groups/" + homeKey, null).statusCode()).isEqualTo(400);

            String teamKey = groups.get(1).path("key").asText();
            assertThat(send(a, "DELETE", "groups/" + teamKey, null).statusCode()).isEqualTo(202);
            awaitIdle(a);
            assertThat(get(a, "groups").findValuesAsText("name")).containsExactly("home");
            assertThat(Files.list(dir.resolve("a/groups/archive")).toList()).singleElement()
                    .satisfies(f -> assertThat(f.getFileName().toString()).endsWith("team.founding"));
            assertThat(get(a, "log?kind=group").toString()).contains("group.founded").contains("group.left");
        }
    }

    @Test
    void aPwsJoinsAnotherThroughItsBeaconAndAFileOneSharesTheOtherFetches() throws Exception {
        Node b = start("b", ClientPeer.freePort());
        Node a = start("a", ClientPeer.freePort());
        try {
            String bHome = get(b, "groups").get(0).path("id").asText();
            String bKey = bHome.substring("aspace://".length());

            HttpResponse<String> joined = send(a, "POST", "groups/join",
                    "{\"beacon\":\"" + b.url() + "\",\"group\":\"home\"}");
            assertThat(joined.statusCode()).as(joined.body()).isEqualTo(202);
            assertThat(JSON.readTree(joined.body()).path("name").asText()).as("home is taken here").isEqualTo("home-2");
            awaitIdle(a);
            assertThat(get(a, "groups").findValuesAsText("id")).contains(bHome);
            String aPeer = get(a, "status").path("peer").asText();
            await(() -> get(b, "groups/" + bKey + "/members").toString().contains(aPeer));

            assertThat(send(a, "POST", "groups/join", "{\"beacon\":\"" + b.url() + "\",\"group\":\"home\"}")
                    .statusCode()).as("already in it").isEqualTo(409);
            assertThat(send(a, "POST", "groups/join", "{\"beacon\":\"http://127.0.0.1:1/\"}").statusCode())
                    .isEqualTo(400);

            byte[] plan = "# plan\nship phase 2\n".getBytes(StandardCharsets.UTF_8);
            HttpResponse<String> shared = HTTP.send(HttpRequest.newBuilder(URI.create(a.url() + "/pws/api/v1/groups/"
                    + bKey + "/files")).header("Authorization", "Bearer " + a.token()).header("X-PWS-Upload", "1")
                    .header("X-File-Name", URLEncoder.encode("plan.md", StandardCharsets.UTF_8))
                    .header("Content-Type", "text/markdown").POST(HttpRequest.BodyPublishers.ofByteArray(plan)).build(),
                    HttpResponse.BodyHandlers.ofString());
            assertThat(shared.statusCode()).as(shared.body()).isEqualTo(201);
            assertThat(JSON.readTree(shared.body()).path("key").asText()).isEqualTo("files/plan.md");

            assertThat(get(a, "groups/" + bKey + "/files").path("shared").get(0).path("heldHere").asBoolean())
                    .as("the sharer holds what it shared").isTrue();
            await(() -> get(b, "groups/" + bKey + "/files").path("shared").toString().contains("files/plan.md"));
            assertThat(get(b, "groups/" + bKey + "/files").path("shared").get(0).path("heldHere").asBoolean())
                    .as("B holds nothing before it fetches").isFalse();
            HttpResponse<byte[]> fetched = HTTP.send(HttpRequest.newBuilder(URI.create(b.url() + "/pws/api/v1/groups/"
                    + bKey + "/files/content?key=" + URLEncoder.encode("files/plan.md", StandardCharsets.UTF_8)))
                    .header("Authorization", "Bearer " + b.token()).build(), HttpResponse.BodyHandlers.ofByteArray());
            assertThat(fetched.statusCode()).isEqualTo(200);
            assertThat(fetched.body()).as("B fetched A's bytes through the swarm").isEqualTo(plan);
            assertThat(fetched.headers().firstValue("Content-Disposition").orElse("")).contains("attachment")
                    .contains("plan.md");
            await(() -> get(b, "groups/" + bKey + "/files").path("shared").get(0).path("heldHere").asBoolean());

            // Leave, then join again with the founding document and a seed handed over by hand.
            assertThat(send(a, "DELETE", "groups/" + bKey, null).statusCode()).isEqualTo(202);
            awaitIdle(a);
            String founding = get(b, "groups/" + bKey + "/founding").path("base64").asText();
            HttpResponse<String> byHand = send(a, "POST", "groups/join", "{\"founding\":\"" + founding
                    + "\",\"seeds\":[\"tcp://127.0.0.1:" + b.peerPort() + "\"],\"name\":\"bs-home\"}");
            assertThat(byHand.statusCode()).as(byHand.body()).isEqualTo(202);
            awaitIdle(a);
            assertThat(get(a, "groups").findValuesAsText("name")).containsExactly("home", "bs-home");
        } finally {
            b.pws().close();
        }
        // B is gone; A still starts, holding B's group by its founding.
        a.pws().close();
        Node again = start("a", a.peerPort());
        try (Pws.Running ignored = again.pws()) {
            assertThat(get(again, "groups").findValuesAsText("name")).containsExactly("home", "bs-home");
        }
    }

    private static HttpResponse<String> send(Node node, String method, String route, String json) throws Exception {
        HttpRequest.Builder request = HttpRequest.newBuilder(URI.create(node.url() + "/pws/api/v1/" + route))
                .header("Authorization", "Bearer " + node.token());
        if (json == null) {
            request.method(method, HttpRequest.BodyPublishers.noBody());
        } else {
            request.header("Content-Type", "application/json").method(method, HttpRequest.BodyPublishers.ofString(json));
        }
        return HTTP.send(request.build(), HttpResponse.BodyHandlers.ofString());
    }

    private static JsonNode get(Node node, String route) throws Exception {
        return JSON.readTree(HTTP.send(HttpRequest.newBuilder(URI.create(node.url() + "/pws/api/v1/" + route))
                .header("Authorization", "Bearer " + node.token()).build(), HttpResponse.BodyHandlers.ofString()).body());
    }

    /** Waits until the restart a change asked for has finished, and checks that it worked. */
    private static void awaitIdle(Node node) throws Exception {
        await(() -> {
            try {
                JsonNode status = get(node, "status");
                return !status.path("restarting").asBoolean() && status.has("lastRestart");
            } catch (java.io.IOException restarting) {
                return false;
            }
        });
        JsonNode last = get(node, "status").path("lastRestart");
        assertThat(last.path("ok").asBoolean()).as(last.toString()).isTrue();
    }

    private static void await(Check check) throws Exception {
        long deadline = System.nanoTime() + Duration.ofSeconds(30).toNanos();
        while (!check.ok()) {
            if (System.nanoTime() > deadline) {
                throw new AssertionError("timed out after 30 s");
            }
            Thread.sleep(100);
        }
    }

    @FunctionalInterface
    private interface Check {
        boolean ok() throws Exception;
    }

    /** A shared file's name is a relative path, as Desktop and the console share them (phase 6 found the PWS refused folders). */
    @Test
    void aSharedFileNameIsARelativePath() {
        assertThat(PwsActions.checkName("notes/2026/a.bin")).isEqualTo("notes/2026/a.bin");
        assertThat(PwsActions.checkName(" ledger.bin ")).isEqualTo("ledger.bin");
        for (String bad : new String[] {"", "/abs", "a//b", "a/../b", "./a", "a/", "a\\b", "a\u0001b", "x".repeat(201)}) {
            org.assertj.core.api.Assertions.assertThatThrownBy(() -> PwsActions.checkName(bad)).as(bad)
                    .isInstanceOf(IllegalArgumentException.class);
        }
    }
}
