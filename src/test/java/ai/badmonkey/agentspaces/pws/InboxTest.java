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
import ai.badmonkey.agentspaces.harness.records.Order;
import ai.badmonkey.agentspaces.harness.records.Response;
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
 * The Inbox page's API (srad/developer-tools/pws-inbox.md IO-02, IO-14): a person issues a request from the PWS, which
 * writes it into the inbox as itself with the request tags; a harness takes it and finishes it; its resident writes
 * the answer to the outbox, and the Inbox shows the request with its answer, first unverified and then verified. An
 * answer whose request left the inbox still shows.
 */
class InboxTest {

    private static final HttpClient HTTP = HttpClient.newHttpClient();
    private static final ObjectMapper JSON = new ObjectMapper();

    @TempDir
    Path dir;

    @Test
    void aRequestIssuedFromThePwsShowsItsBidsWinnerAndAnswer() throws Exception {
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
            String inbox = "groups/" + key + "/inbox";
            String peer = get(url, token, "status").path("peer").asText();

            assertThat(post(url, token, inbox, "{\"title\":\"x\"}").statusCode()).as("acceptance is required").isEqualTo(400);
            assertThat(post(url, token, inbox, "{\"title\":\"x\",\"acceptance\":\"y\",\"kind\":\"poem\"}").statusCode())
                    .isEqualTo(400);
            HttpResponse<String> issued = post(url, token, inbox, JSON.writeValueAsString(Map.of("title", "Why does the upload stall",
                    "brief", "Uploads over 1 GB stop at 99%.", "acceptance", "names the cause", "windowMinutes", 1)));
            assertThat(issued.statusCode()).as(issued.body()).isEqualTo(201);
            JsonNode made = JSON.readTree(issued.body());
            assertThat(made.path("kind").asText()).as("no repository: an answer").isEqualTo("answer");
            String id = made.path("id").asText();

            JsonNode row = get(url, token, inbox).path("requests").path(0);
            assertThat(row.path("id").asText()).isEqualTo(id);
            assertThat(row.path("state").asText()).isEqualTo("bidding");
            assertThat(row.path("kind").asText()).isEqualTo("answer");
            assertThat(row.path("from").asText()).isEqualTo("the PWS");
            assertThat(row.path("acceptance").asText()).isEqualTo("names the cause");

            // The owner's actions (pws-inbox.md §3.8, IO-18, IO-21): a bidding request offers extend and cancel, and the
            // PWS refuses an action its state does not allow, an unknown action, and a window past an hour.
            assertThat(row.path("actions").toString()).isEqualTo("[\"extend\",\"cancel\"]");
            HttpResponse<String> refused = post(url, token, inbox + "/" + id + "/accept", "{}");
            assertThat(refused.statusCode()).as(refused.body()).isEqualTo(409);
            assertThat(refused.body()).contains("bidding allows extend, cancel");
            assertThat(post(url, token, inbox + "/" + id + "/delete", "{}").statusCode()).isEqualTo(400);
            assertThat(post(url, token, inbox + "/" + id + "/extend", "{\"minutes\":61}").statusCode()).isEqualTo(400);
            assertThat(post(url, token, inbox + "/no-such/cancel", "{}").statusCode()).isEqualTo(400);

            try (ConfigurableApplicationContext client = ClientPeer.join(dir.resolve("client-keys"),
                    url + "/.well-known/agentspaces/beacon.json", home, "dev-local")) {
                AgentSpaces.GroupContext group = client.getBean(AgentSpaces.class).group("home");
                Space requests = group.space(ActivityView.INBOX);
                Space outbox = group.space(ActivityView.OUTBOX);
                Lease month = Lease.of(Duration.ofDays(30));

                // A member sees the request with every tag a resident reads: its key, window, round, kind, who and where from.
                await(() -> !requests.readAllEntries(Template.of(Task.class), 10).isEmpty());
                Space.Entry<Task> seen = requests.readAllEntries(Template.of(Task.class), 10).get(0);
                assertThat(seen.tags()).containsKeys(InboxView.KEY, InboxView.CLOSES).containsEntry(InboxView.ROUND, "1")
                        .containsEntry(InboxView.KIND, "answer").containsEntry(InboxView.FROM, "the PWS")
                        .containsEntry(InboxView.ORIGIN, peer);

                // The winner's resident takes it, finishes it, and writes its answer.
                TakenEntry<Task> taken = requests.take(Template.of(Task.class), Lease.of(Duration.ofMinutes(5)),
                        Duration.ofSeconds(10)).orElseThrow();
                await(() -> "awarded".equals(get(url, token, inbox).path("requests").path(0).path("state").asText()));
                requests.complete(taken, new Result(id, Result.COMPLETED, "A closed socket.", List.of(), List.of(), null, null),
                        month, Map.of(InboxView.KEY, seen.tags().get(InboxView.KEY), "task.title", "Why does the upload stall",
                                InboxView.KIND, "answer", InboxView.FROM, "the PWS"));
                outbox.write(new Response(id, "Why does the upload stall", Response.UNVERIFIED,
                        "The retry loop waits on a closed socket.", List.of("bafkreireport"), List.of(), "harness-codex-1",
                        "codex", null, null, null), month);
                await(() -> get(url, token, inbox).path("requests").path(0).path("answer").has("text"));
                JsonNode done = get(url, token, inbox).path("requests").path(0);
                assertThat(done.path("state").asText()).isEqualTo("completed, unverified");
                assertThat(done.path("answer").path("text").asText()).isEqualTo("The retry loop waits on a closed socket.");
                assertThat(done.path("answer").path("artifacts").toString()).contains("bafkreireport");
                assertThat(done.path("winner").asText()).isEqualTo("harness-codex-1");
                assertThat(done.path("from").asText()).as("a finished request still says who asked").isEqualTo("the PWS");
                assertThat(done.path("kind").asText()).isEqualTo("answer");

                // The verdict's answer replaces it: the newest answer wins.
                outbox.write(new Response(id, "Why does the upload stall", Response.VERIFIED,
                        "The retry loop waits on a closed socket.", List.of("bafkreireport"), List.of(), "harness-codex-1",
                        "codex", "harness-claude-code-2", "The cause is right.", null), month);
                await(() -> "verified".equals(get(url, token, inbox).path("requests").path(0).path("state").asText()));
                assertThat(get(url, token, inbox).path("requests").path(0).path("answer").path("reviewer").asText())
                        .isEqualTo("harness-claude-code-2");

                // A verified answer may be reopened: the order waits for a resident, the row shows it and offers nothing
                // else, and a second order is refused while it waits. A member reads the order as a resident would.
                assertThat(get(url, token, inbox).path("requests").path(0).path("actions").toString())
                        .isEqualTo("[\"reject\",\"reopen\"]");
                HttpResponse<String> ordered = post(url, token, inbox + "/" + id + "/reopen",
                        "{\"minutes\":15,\"reason\":\"Show the trace.\",\"from\":\"al\"}");
                assertThat(ordered.statusCode()).as(ordered.body()).isEqualTo(202);
                assertThat(JSON.readTree(ordered.body()).path("state").asText()).isEqualTo("verified");
                JsonNode waiting = get(url, token, inbox).path("requests").path(0);
                assertThat(waiting.path("orders").path(0).path("action").asText()).isEqualTo("reopen");
                assertThat(waiting.path("orders").path(0).path("from").asText()).isEqualTo("al");
                assertThat(waiting.path("actions").isEmpty()).isTrue();
                assertThat(post(url, token, inbox + "/" + id + "/reject", "{}").statusCode()).isEqualTo(409);
                await(() -> !requests.readAllEntries(Template.of(Order.class), 10).isEmpty());
                Order order = requests.readAllEntries(Template.of(Order.class), 10).get(0).value();
                assertThat(order).isEqualTo(new Order(id, Order.REOPEN, "al", "Show the trace.", 15));

                // An owner's cancel reads cancelled, and says who decided it.
                outbox.write(new Response(id, "Why does the upload stall", Response.CANCELLED, "Cancelled by al.", List.of(),
                        List.of(), "harness-codex-1", "codex", "al", null, "order-1"), month);
                await(() -> "cancelled".equals(get(url, token, inbox).path("requests").path(0).path("state").asText()));
                assertThat(get(url, token, inbox).path("requests").path(0).path("answer").path("decidedBy").asText())
                        .isEqualTo("al");

                // An answer whose request already left the inbox stands alone.
                outbox.write(new Response("gone-1", "An older request", Response.FAILED, "The grammar file is missing.",
                        List.of(), List.of(), "harness-grok-1", "grok", null, null, null), month);
                await(() -> get(url, token, inbox).path("requests").size() == 2);
                JsonNode alone = get(url, token, inbox).path("requests").path(0);
                assertThat(alone.path("id").asText()).isEqualTo("gone-1");
                assertThat(alone.path("state").asText()).isEqualTo("failed");
            }
        } finally {
            pws.close();
        }
    }

    private static HttpResponse<String> post(String url, String token, String route, String body) throws Exception {
        return HTTP.send(HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/" + route))
                .header("Authorization", "Bearer " + token).header("Content-Type", "application/json")
                .POST(HttpRequest.BodyPublishers.ofString(body)).build(), HttpResponse.BodyHandlers.ofString());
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
