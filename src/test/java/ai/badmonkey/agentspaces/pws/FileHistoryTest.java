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
import ai.badmonkey.agentspaces.content.Content;
import ai.badmonkey.agentspaces.pdt.Pdt;
import ai.badmonkey.agentspaces.pdt.blob.PBlob;
import ai.badmonkey.agentspaces.pdt.values.Codec;
import ai.badmonkey.agentspaces.pwsclient.ClientPeer;
import ai.badmonkey.agentspaces.spring.Pdts;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.springframework.context.ConfigurableApplicationContext;

import java.net.URI;
import java.net.URLEncoder;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * The harness file history on the PWS (srad/developer-tools/harness-file-history.md, phase 3): a member writes a
 * repository tree as the resident does (path to {@code FileVersion}, the text in a blob); the PWS lists the
 * repository, its current files, a file's versions newest first, and any version's text, which it fetches and holds.
 */
class FileHistoryTest {

    private static final HttpClient HTTP = HttpClient.newHttpClient();
    private static final ObjectMapper JSON = new ObjectMapper();
    private static final String ID = "0123456789abcdef";

    @TempDir
    Path dir;

    @Test
    void thePwsListsARepositorysFilesTheirVersionsAndAnyVersionsText() throws Exception {
        String[] args = {"--pws.directory=" + dir.resolve("pws"), "--pws.http.port=0",
                "--pws.peer.port=" + ClientPeer.freePort(), "--pws.address-file=" + dir.resolve("pws.json"),
                "--pws.console.enabled=false", "--pws.file-history.every=500ms"};
        Pws.Running pws = Pws.start(args);
        try {
            String url = pws.url();
            String token = Files.readString(dir.resolve("pws/token")).strip();
            JsonNode groups = get(url, token, "groups");
            String home = groups.get(0).path("id").asText();
            String key = groups.get(0).path("key").asText();
            try (ConfigurableApplicationContext client = ClientPeer.join(dir.resolve("client-keys"),
                    url + "/.well-known/agentspaces/beacon.json", home, "dev-local")) {
                Pdt pdt = client.getBean(Pdts.class).find("home").orElseThrow();
                Content content = client.getBean(AgentSpaces.class).group("home").provider(Content.TYPE)
                        .map(Content.class::cast).orElseThrow();
                var ref = pdt.mapRef(FileHistory.PREFIX + ID, Codec.of(String.class), Codec.of(FileHistory.FileVersion.class));
                String[] texts = {"class App {}\n", "class App { int x; }\n"};
                for (int i = 0; i < texts.length; i++) {
                    PBlob blob = PBlob.of(texts[i].getBytes(StandardCharsets.UTF_8), pdt.store());
                    content.holdTree(blob.root());
                    var version = new FileHistory.FileVersion(blob.root(), texts[i].length(), "sha" + i,
                            i == 0 ? "source" : "edited", "s-1", "claude-code", 1_800_000_000_000L + i);
                    ref.swap(map -> map.assoc("src/App.java", version));
                }

                await(() -> get(url, token, "groups/" + key + "/repos").toString().contains(ID));
                JsonNode repos = get(url, token, "groups/" + key + "/repos");
                assertThat(repos.get(0).path("files").asInt()).isEqualTo(1);
                await(() -> get(url, token, "groups/" + key + "/repos/" + ID + "/files").toString().contains("edited"));
                JsonNode files = get(url, token, "groups/" + key + "/repos/" + ID + "/files");
                assertThat(files.get(0).path("path").asText()).isEqualTo("src/App.java");
                assertThat(files.get(0).path("harness").asText()).isEqualTo("claude-code");

                String path = URLEncoder.encode("src/App.java", StandardCharsets.UTF_8);
                await(() -> get(url, token, "groups/" + key + "/repos/" + ID + "/history?path=" + path).size() == 2);
                JsonNode history = get(url, token, "groups/" + key + "/repos/" + ID + "/history?path=" + path);
                assertThat(history.get(0).path("kind").asText()).as("newest first").isEqualTo("edited");
                assertThat(history.get(1).path("kind").asText()).isEqualTo("source");

                JsonNode current = get(url, token, "groups/" + key + "/repos/" + ID + "/text?path=" + path);
                assertThat(current.path("text").asText()).isEqualTo(texts[1]);
                String first = history.get(1).path("version").asText();
                JsonNode old = get(url, token, "groups/" + key + "/repos/" + ID + "/text?path=" + path + "&version=" + first);
                assertThat(old.path("text").asText()).as("the first version reads back").isEqualTo(texts[0]);
            }
        } finally {
            pws.close();
        }
    }

    private static JsonNode get(String url, String token, String route) throws Exception {
        return JSON.readTree(HTTP.send(HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/" + route))
                .header("Authorization", "Bearer " + token).build(), HttpResponse.BodyHandlers.ofString()).body());
    }

    private static void await(Check check) throws Exception {
        long deadline = System.nanoTime() + Duration.ofSeconds(60).toNanos();
        while (true) {
            try {
                if (check.ok()) {
                    return;
                }
            } catch (RuntimeException | java.io.IOException notYet) {
                // the PWS answers an error while the tree is still loading
            }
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
