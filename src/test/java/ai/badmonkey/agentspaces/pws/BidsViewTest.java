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
import ai.badmonkey.agentspaces.api.space.TakenEntry;
import ai.badmonkey.agentspaces.api.space.Template;
import ai.badmonkey.agentspaces.harness.records.Bid;
import ai.badmonkey.agentspaces.harness.records.Result;
import ai.badmonkey.agentspaces.harness.records.Task;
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
import java.util.Map;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * The biddable tasks on the PWS's Activity page (srad/developer-tools/harness-task-bidding.md §3.6), through a
 * whole round as the residents play it: open for bids, awarding once the window closes, awarded while the winner's
 * claim stands, back to awarding when that winner never starts and its claim lapses (TB-07), awarded again to the
 * next bid, then completed and verified by another harness's review.
 */
class BidsViewTest {

    private static final HttpClient HTTP = HttpClient.newHttpClient();
    private static final ObjectMapper JSON = new ObjectMapper();
    /** The winner's claim, as the resident's bid_claim_lease would be set in a controlled run. */
    private static final Duration CLAIM = Duration.ofSeconds(30);

    @TempDir
    Path dir;

    @Test
    void aBiddableTaskGoesFromBiddingToVerifiedAndBackToAwardingWhenItsWinnerNeverStarts() throws Exception {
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
                AgentSpaces.GroupContext group = client.getBean(AgentSpaces.class).group("home");
                Space bids = group.space(ActivityView.INBOX);
                Lease hour = Lease.of(Duration.ofHours(1));

                // Published with bidding: the window closes in a few seconds; two harnesses bid.
                long closes = System.currentTimeMillis() + 4_000;
                bids.write(new Task("Fix the upload retry", "Retries stop after one.", List.of(), null, "app", null,
                        "UploadTest passes", List.of(), null), hour,
                        Map.of("task.key", "k-bid", "bids.closes", Long.toString(closes), "bids.round", "1"));
                bids.write(new Bid("k-bid", 30, 90, "retry with backoff", "codex", "s-codex"), hour);
                bids.write(new Bid("k-bid", 20, 50, "loop until it works", "grok", "s-grok"), hour);
                await(() -> row(get(url, token, activity)).path("bids").size() == 2);
                JsonNode open = row(get(url, token, activity));
                assertThat(open.path("state").asText()).isEqualTo("bidding");
                assertThat(open.path("round").asText()).isEqualTo("1");
                assertThat(open.path("bids").toString()).contains("codex", "grok", "retry with backoff");

                await(() -> "awarding".equals(row(get(url, token, activity)).path("state").asText()));

                // The best bid's resident takes the task and then never starts: no renewal, no completion.
                TakenEntry<Task> first = bids.take(Template.of(Task.class), Lease.of(CLAIM), Duration.ofSeconds(10))
                        .orElseThrow();
                long awardedAt = System.nanoTime();
                await(() -> "awarded".equals(row(get(url, token, activity)).path("state").asText()));
                assertThat(row(get(url, token, activity)).path("winner").asText()).isNotBlank();

                // Its claim lapses, and the page shows the task up for award again.
                await(() -> "awarding".equals(row(get(url, token, activity)).path("state").asText()));
                long lapsed = Duration.ofNanos(System.nanoTime() - awardedAt).toSeconds();
                System.out.println("measured: the task went back to awarding " + lapsed + " s after the award");
                assertThat(lapsed).as("the claim stood for its lease").isGreaterThanOrEqualTo(CLAIM.toSeconds() - 5);

                // The next bid takes it and finishes; the result carries the task's key and title.
                TakenEntry<Task> second = bids.take(Template.of(Task.class), Lease.of(Duration.ofMinutes(5)),
                        Duration.ofSeconds(10)).orElseThrow();
                assertThat(second.entryId()).isEqualTo(first.entryId());
                String taskId = second.entryId().toString();
                await(() -> "awarded".equals(row(get(url, token, activity)).path("state").asText()));
                bids.complete(second, new Result(taskId, Result.COMPLETED, "Retry with backoff", List.of(), List.of(),
                        "UploadTest 3/3", null), hour, Map.of("task.key", "k-bid", "task.title", "Fix the upload retry"));
                await(() -> "completed, unverified".equals(row(get(url, token, activity)).path("state").asText()));
                JsonNode done = row(get(url, token, activity));
                assertThat(done.path("id").asText()).isEqualTo(taskId);
                assertThat(done.path("bids").size()).isEqualTo(2);

                // A reviewer of another harness approves it.
                group.space(ActivityView.REVIEWS).write(new Result("review-1", Result.COMPLETED, "Checked the backoff",
                        List.of(), List.of(), "", "approve"), hour, Map.of("review.task", taskId));
                await(() -> "verified".equals(row(get(url, token, activity)).path("state").asText()));
            }
        } finally {
            pws.close();
        }
    }

    /** The one biddable task's row, or a missing node while the page has none. */
    private static JsonNode row(JsonNode activity) {
        return activity.path("bids").path(0);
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
