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
import ai.badmonkey.agentspaces.api.space.Lease;
import ai.badmonkey.agentspaces.harness.records.SpaceInfo;
import ai.badmonkey.agentspaces.pwsclient.ClientPeer;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.springframework.context.ConfigurableApplicationContext;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

/** D13 (agentspaces-harness.md): a member's SpaceInfo makes the PWS open the space, and keep it across restarts. */
class CreatedSpacesTest {

    private static final HttpClient HTTP = HttpClient.newHttpClient();
    private static final ObjectMapper JSON = new ObjectMapper();

    @TempDir
    Path dir;

    @Test
    void aMembersSpaceInfoOpensTheSpaceOnThePwsWithItsPurpose() throws Exception {
        String[] args = {"--pws.directory=" + dir.resolve("pws"), "--pws.http.port=0",
                "--pws.peer.port=" + ClientPeer.freePort(), "--pws.address-file=" + dir.resolve("pws.json"),
                "--pws.console.enabled=false", "--pws.spaces.every=500ms"};
        Pws.Running pws = Pws.start(args);
        try {
            String url = pws.url();
            String token = Files.readString(dir.resolve("pws/token")).strip();
            JsonNode groups = get(url, token, "groups");
            String home = groups.get(0).path("id").asText();
            String key = groups.get(0).path("key").asText();
            assertThat(groups.get(0).path("spaces").toString()).contains(SpaceRegistrar.SPACES);
            assertThatThrownBy(() -> new SpaceInfo("Team-Bad", "p", null, List.of())).isInstanceOf(IllegalArgumentException.class);

            try (ConfigurableApplicationContext client = ClientPeer.join(dir.resolve("client-keys"),
                    url + "/.well-known/agentspaces/beacon.json", home, "dev-local",
                    "--agentspaces.groups[0].spaces[4].name=" + SpaceRegistrar.SPACES)) {
                AgentSpaces fleet = client.getBean(AgentSpaces.class);
                long started = System.nanoTime();
                fleet.group("home").space(SpaceRegistrar.SPACES).write(new SpaceInfo("team-upload-retry",
                        "The upload retry work", "git@github.com:acme/app.git", List.of(SpaceInfo.TASKS)),
                        Lease.of(Duration.ofHours(1)));
                await(() -> spaceOf(url, token, key, "team-upload-retry") != null);
                System.out.println("measured: a created space was open on the PWS "
                        + Duration.ofNanos(System.nanoTime() - started).toMillis() + " ms after its SpaceInfo was written");
                assertThat(get(url, token, "status").has("lastRestart"))
                        .as("the space opens in the running peer: no restart, so no member is dropped").isFalse();
                JsonNode space = spaceOf(url, token, key, "team-upload-retry");
                assertThat(space.path("purpose").asText()).isEqualTo("The upload retry work");
                assertThat(space.path("createdBy").asText()).isNotBlank();
                assertThat(Files.readString(dir.resolve("pws/groups/home.spaces"))).isEqualTo("team-upload-retry\n");

                // A member opens the same space while running too, and what it writes there reaches the PWS.
                fleet.group("home").open("team-upload-retry").write(new ai.badmonkey.agentspaces.harness.records.Note(
                        null, "retry decision", "back off 2 s then 8 s", List.of(), List.of(), null, null, null, null),
                        Lease.of(Duration.ofHours(1)));
                await(() -> get(url, token, "groups/" + key + "/spaces/team-upload-retry/entries").path("total").asInt() == 1);
                assertThat(get(url, token, "groups/" + key + "/spaces/team-upload-retry/entries").toString())
                        .contains("retry decision");
                assertThat(get(url, token, "log?kind=space").toString()).contains("space.created");
            }
        } finally {
            pws.close();
        }
        assertThat(Files.readString(dir.resolve("pws/.generated.yml")))
                .as("written at the next start, not before").doesNotContain("team-upload-retry");
        // The store is the PWS's own: the space is declared again on the next start.
        Pws.Running again = Pws.start(args);
        try {
            String token = Files.readString(dir.resolve("pws/token")).strip();
            assertThat(get(again.url(), token, "groups").get(0).path("spaces").toString()).contains("team-upload-retry");
            assertThat(Files.readString(dir.resolve("pws/.generated.yml"))).contains("- name: team-upload-retry");
        } finally {
            again.close();
        }
    }

    @Test
    void aGroupOpensAtMostSixteenCreatedSpaces() throws Exception {
        String[] args = {"--pws.directory=" + dir.resolve("pws"), "--pws.http.port=0",
                "--pws.peer.port=" + ClientPeer.freePort(), "--pws.address-file=" + dir.resolve("pws.json"),
                "--pws.console.enabled=false", "--pws.spaces.every=500ms"};
        Pws.Running pws = Pws.start(args);
        try {
            String url = pws.url();
            String token = Files.readString(dir.resolve("pws/token")).strip();
            JsonNode groups = get(url, token, "groups");
            String home = groups.get(0).path("id").asText();
            try (ConfigurableApplicationContext client = ClientPeer.join(dir.resolve("client-keys"),
                    url + "/.well-known/agentspaces/beacon.json", home, "dev-local",
                    "--agentspaces.groups[0].spaces[4].name=" + SpaceRegistrar.SPACES)) {
                var spaces = client.getBean(AgentSpaces.class).group("home").space(SpaceRegistrar.SPACES);
                for (int i = 1; i <= CreatedSpaces.MAX_PER_GROUP + 1; i++) {
                    spaces.write(new SpaceInfo("team-cap-" + i, "space " + i, null, List.of()),
                            Lease.of(Duration.ofHours(1)));
                }
                await(() -> get(url, token, "log?kind=space").toString().contains("space.refused"));
                long opened = 0;
                for (JsonNode name : get(url, token, "groups").get(0).path("spaces")) {
                    if (name.asText().startsWith("team-cap-")) {
                        opened++;
                    }
                }
                assertThat(opened).isEqualTo(CreatedSpaces.MAX_PER_GROUP);
                assertThat(Files.readAllLines(dir.resolve("pws/groups/home.spaces"))).hasSize(CreatedSpaces.MAX_PER_GROUP);
            }
        } finally {
            pws.close();
        }
    }

    private static JsonNode spaceOf(String url, String token, String key, String name) throws Exception {
        try {
            for (JsonNode space : get(url, token, "groups/" + key + "/spaces")) {
                if (space.path("name").asText().equals(name)) {
                    return space;
                }
            }
        } catch (java.io.IOException restarting) {
            return null;
        }
        return null;
    }

    private static JsonNode get(String url, String token, String route) throws Exception {
        return JSON.readTree(HTTP.send(HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/" + route))
                .header("Authorization", "Bearer " + token).build(), HttpResponse.BodyHandlers.ofString()).body());
    }

    private static void await(Check check) throws Exception {
        long deadline = System.nanoTime() + Duration.ofSeconds(60).toNanos();
        while (!check.ok()) {
            if (System.nanoTime() > deadline) {
                throw new AssertionError("timed out after 60 s");
            }
            Thread.sleep(200);
        }
    }

    @FunctionalInterface
    private interface Check {
        boolean ok() throws Exception;
    }
}
