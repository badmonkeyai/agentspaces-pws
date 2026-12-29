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
import ai.badmonkey.agentspaces.harness.records.Note;
import ai.badmonkey.agentspaces.peering.membership.GroupMembership;
import ai.badmonkey.agentspaces.peering.node.PeerNode;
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
import java.nio.file.attribute.PosixFilePermissions;
import java.time.Duration;
import java.util.List;

import static org.assertj.core.api.Assertions.assertThat;

/** srad/durable-spaces.md DS-04, DS-05, DS-07: the PWS keeps what members wrote through a restart with nobody online. */
class SpaceStoreTest {

    private static final HttpClient HTTP = HttpClient.newHttpClient();
    private static final ObjectMapper JSON = new ObjectMapper();

    @TempDir
    Path dir;

    @Test
    void aPwsRestartedWithNoMemberOnlineComesBackWithWhatMembersWrote() throws Exception {
        String[] args = {"--pws.directory=" + dir.resolve("pws"), "--pws.http.port=0",
                "--pws.peer.port=" + ClientPeer.freePort(), "--pws.address-file=" + dir.resolve("pws.json"),
                "--pws.console.enabled=false", "--pws.durable.every=300ms"};
        String key;
        Path file;
        Pws.Running pws = Pws.start(args);
        try {
            String url = pws.url();
            String token = token();
            JsonNode groups = get(url, token, "groups");
            String home = groups.get(0).path("id").asText();
            key = groups.get(0).path("key").asText();
            String groupId = home.substring(home.lastIndexOf('/') + 1);
            file = dir.resolve("pws/spaces").resolve(groupId).resolve(SessionsView.NOTES + SpaceStore.SUFFIX);

            try (ConfigurableApplicationContext client = ClientPeer.join(dir.resolve("client-keys"),
                    url + "/.well-known/agentspaces/beacon.json", home, "dev-local")) {
                // DS-07: the member sees the PWS advertise itself a keeper.
                PeerNode node = client.getBean(PeerNode.class);
                await(() -> node.groups().stream().flatMap(g -> g.membership().allMembers().stream())
                        .map(GroupMembership.Member::id).anyMatch(node::isKeeper));

                client.getBean(AgentSpaces.class).group("home").space(SessionsView.NOTES).write(new Note(null,
                        "kept decision", "the PWS keeps this through a restart", List.of(), List.of(), null, null,
                        null, null), Lease.of(Duration.ofHours(1)));
                await(() -> entries(url, token, key) == 1);
                // A file published to the content swarm: its manifest lives in the swarm's own space.
                ai.badmonkey.agentspaces.content.Content content = client.getBean(AgentSpaces.class).group("home")
                        .provider(ai.badmonkey.agentspaces.content.Content.TYPE)
                        .map(ai.badmonkey.agentspaces.content.Content.class::cast).orElseThrow();
                content.publish("kept through a restart".getBytes(), content.publishOptions().withName("kept.txt"));
                await(() -> swarm(url, token, key).contains("kept.txt"));
            }
            // DS-05: written within a few looks, owner-only, then left alone while the space does not change.
            await(() -> Files.isRegularFile(file) && Files.size(file) > 0);
            assertThat(PosixFilePermissions.toString(Files.getPosixFilePermissions(file))).isEqualTo("rw-------");
            assertThat(PosixFilePermissions.toString(Files.getPosixFilePermissions(dir.resolve("pws/spaces"))))
                    .isEqualTo("rwx------");
            var written = Files.getLastModifiedTime(file);
            Thread.sleep(1_500); // five looks
            assertThat(Files.getLastModifiedTime(file)).as("an unchanged space is not written").isEqualTo(written);
            try (var temps = Files.list(file.getParent())) {
                assertThat(temps.filter(p -> p.getFileName().toString().endsWith(".tmp")))
                        .as("replaced through a temporary file, which is gone").isEmpty();
            }
        } finally {
            pws.close();
        }

        // DS-04: nobody else is online; the PWS comes back with the note as it starts.
        long started = System.nanoTime();
        Pws.Running again = Pws.start(args);
        try {
            long ready = Duration.ofNanos(System.nanoTime() - started).toMillis();
            JsonNode page = get(again.url(), token(), "groups/" + key + "/spaces/" + SessionsView.NOTES + "/entries");
            System.out.println("measured: the PWS held its notes again " + ready + " ms after start was called");
            assertThat(page.path("total").asInt()).as("restored before any member is heard from").isEqualTo(1);
            assertThat(page.toString()).contains("kept decision");
            assertThat(swarm(again.url(), token(), key)).as("the swarm's file list is kept too").contains("kept.txt");
        } finally {
            again.close();
        }
    }

    @Test
    void theStoreIsOffWhenDurableIsDisabled() throws Exception {
        String[] args = {"--pws.directory=" + dir.resolve("pws"), "--pws.http.port=0",
                "--pws.peer.port=" + ClientPeer.freePort(), "--pws.address-file=" + dir.resolve("pws.json"),
                "--pws.console.enabled=false", "--pws.durable.enabled=false"};
        Pws.Running pws = Pws.start(args);
        try {
            assertThat(Files.exists(dir.resolve("pws/spaces"))).isFalse();
        } finally {
            pws.close();
        }
        assertThat(Files.exists(dir.resolve("pws/spaces"))).isFalse();
    }

    private String token() throws Exception {
        return Files.readString(dir.resolve("pws/token")).strip();
    }

    private static String swarm(String url, String token, String key) throws Exception {
        return get(url, token, "groups/" + key + "/files").path("swarm").toString();
    }

    private static int entries(String url, String token, String key) throws Exception {
        return get(url, token, "groups/" + key + "/spaces/" + SessionsView.NOTES + "/entries").path("total").asInt();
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
            Thread.sleep(100);
        }
    }

    @FunctionalInterface
    private interface Check {
        boolean ok() throws Exception;
    }
}
