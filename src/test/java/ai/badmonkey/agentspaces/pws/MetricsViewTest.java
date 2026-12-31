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
import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.harness.records.Metric;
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
import java.time.Instant;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * The metrics space on the PWS (srad/harness-task-bidding.md §3.5): any member posts {@code Metric} records there,
 * and the Activity page sums them by source and name, today and over seven days, from each day's newest count.
 */
class MetricsViewTest {

    private static final HttpClient HTTP = HttpClient.newHttpClient();
    private static final ObjectMapper JSON = new ObjectMapper();

    @TempDir
    Path dir;

    @Test
    void theActivityPageSumsEachSourcesNewestCountsTodayAndOverAWeek() throws Exception {
        String[] args = {"--pws.directory=" + dir.resolve("pws"), "--pws.http.port=0",
                "--pws.peer.port=" + ClientPeer.freePort(), "--pws.address-file=" + dir.resolve("pws.json"),
                "--pws.console.enabled=false"};
        Pws.Running pws = Pws.start(args);
        try {
            String url = pws.url();
            String token = Files.readString(dir.resolve("pws/token")).strip();
            JsonNode groups = get(url, token, "groups");
            String home = groups.get(0).path("id").asText();
            String key = groups.get(0).path("key").asText();
            String activity = "groups/" + key + "/activity";
            try (ConfigurableApplicationContext client = ClientPeer.join(dir.resolve("client-keys"),
                    url + "/.well-known/agentspaces/beacon.json", home, "dev-local")) {
                Space metrics = client.getBean(AgentSpaces.class).group("home").space(ActivityView.METRICS);
                Lease month = Lease.of(Duration.ofDays(31));
                long day = Math.floorDiv(System.currentTimeMillis(), 86_400_000L);
                String today = Instant.ofEpochMilli(day * 86_400_000L).toString().substring(0, 10);
                String yesterday = Instant.ofEpochMilli((day - 1) * 86_400_000L).toString().substring(0, 10);
                String lastMonth = Instant.ofEpochMilli((day - 20) * 86_400_000L).toString().substring(0, 10);

                // A resident posts a session's reads: today's count three times without cancelling the older ones
                // (the newest counts), yesterday's, and one from outside the week.
                metrics.write(new Metric("reads.task_list", "harness-codex-1", today, 3, "calls"), month);
                metrics.write(new Metric("reads.task_list", "harness-codex-1", today, 4, "calls"), month);
                metrics.write(new Metric("reads.task_list", "harness-codex-1", today, 5, "calls"), month);
                metrics.write(new Metric("reads.task_list", "harness-codex-1", yesterday, 7, "calls"), month);
                metrics.write(new Metric("reads.task_list", "harness-codex-1", lastMonth, 100, "calls"), month);
                // Another tool posts its own count.
                metrics.write(new Metric("notebooks.run", "groovy-console", today, 2, null), month);

                await(() -> get(url, token, activity).path("metrics").size() == 2
                        && get(url, token, activity).path("metrics").path(1).path("today").asLong() == 5);
                JsonNode rows = get(url, token, activity).path("metrics");
                assertThat(rows.get(0).path("source").asText()).as("sorted by source").isEqualTo("groovy-console");
                assertThat(rows.get(0).path("name").asText()).isEqualTo("notebooks.run");
                assertThat(rows.get(0).path("today").asLong()).isEqualTo(2);
                JsonNode reads = rows.get(1);
                assertThat(reads.path("source").asText()).isEqualTo("harness-codex-1");
                assertThat(reads.path("name").asText()).isEqualTo("reads.task_list");
                assertThat(reads.path("unit").asText()).isEqualTo("calls");
                assertThat(reads.path("today").asLong()).as("today's newest count").isEqualTo(5);
                assertThat(reads.path("week").asLong()).as("today's and yesterday's, not last month's").isEqualTo(12);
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
                // the space is still joining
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
