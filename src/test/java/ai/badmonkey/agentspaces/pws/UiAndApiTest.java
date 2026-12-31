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
import ai.badmonkey.agentspaces.api.space.Template;
import ai.badmonkey.agentspaces.content.Content;
import ai.badmonkey.agentspaces.harness.records.Activity;
import ai.badmonkey.agentspaces.harness.records.Note;
import ai.badmonkey.agentspaces.harness.records.Order;
import ai.badmonkey.agentspaces.harness.records.Presence;
import ai.badmonkey.agentspaces.harness.records.Reservation;
import ai.badmonkey.agentspaces.harness.records.Result;
import ai.badmonkey.agentspaces.harness.records.Task;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.pdt.Pdt;
import ai.badmonkey.agentspaces.pdt.blob.FileEntry;
import ai.badmonkey.agentspaces.pdt.blob.PBlob;
import ai.badmonkey.agentspaces.spring.Pdts;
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
import java.util.List;
import java.util.Map;
import java.util.function.BooleanSupplier;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * Phase 1 (agentspaces-pws.md): the read-only API over a group with a second member, an entry, and a
 * file; the UI's files and their headers; sign-in by link and by token; and the log's capture.
 */
class UiAndApiTest {

    /** The entry the client writes. */
    public record Ping(String text, int n) {
    }

    private static final HttpClient HTTP = HttpClient.newHttpClient();
    private static final ObjectMapper JSON = new ObjectMapper();

    @TempDir
    Path dir;

    private String token;
    private String url;

    @Test
    void theApiShowsGroupsSpacesEntriesMembersFilesAndTheLogOfAGroupWithAClient() throws Exception {
        try (Pws.Running pws = Pws.start(PwsStartTest.args(dir, ClientPeer.freePort())[0], "--pws.http.port=0",
                "--pws.peer.port=" + ClientPeer.freePort(), "--pws.address-file=" + dir.resolve("pws.json"),
                "--pws.log.every=0s", "--pws.console.port=" + ClientPeer.freePort())) {
            url = pws.url();
            token = Files.readString(dir.resolve("pws/token")).strip();
            AgentSpaces fleet = pws.context().getBean(AgentSpaces.class);
            String key = fleet.group("home").id().value();
            PwsLog log = pws.context().getBean(PwsLog.class);

            try (ConfigurableApplicationContext client = ClientPeer.join(dir.resolve("client-keys"), url,
                    "aspace://" + key)) {
                String clientPeer = client.getBean(PeerIdentity.class).peerId().value();
                // fm: (a) hang guard, 20 s for a loopback join (policy)
                await(() -> get("groups/" + key + "/members").toString().contains(clientPeer));
                client.getBean(AgentSpaces.class).group("home").space("harness-notes")
                        .write(new Ping("hello", 7), Lease.of(Duration.ofMinutes(5)));
                await(() -> get("groups/" + key + "/spaces/harness-notes/entries").path("total").asInt() == 1);
                Content content = fleet.group("home").provider(Content.TYPE).map(Content.class::cast).orElseThrow();
                content.publish("a shared file".getBytes(), content.publishOptions().withName("notes.txt")
                        .withMediaType("text/plain"));
                // A harness cache copy: the API names its kind and the file it copies, for the Files page to group.
                content.publish("a cached copy".getBytes(), content.publishOptions().withName("App.java")
                        .withAttrs(java.util.Map.of("harness.kind", "data", "harness.path", "src/App.java",
                                "harness.session", "s-1")));

                JsonNode groups = get("groups");
                assertThat(groups).singleElement().satisfies(g -> {
                    assertThat(g.path("name").asText()).isEqualTo("home");
                    assertThat(g.path("admission").asText()).isEqualTo("open");
                    assertThat(g.path("founded").asBoolean()).isTrue();
                    assertThat(g.path("members").asInt()).isEqualTo(2);
                    assertThat(g.path("spaces").toString()).contains("harness-notes");
                });
                JsonNode founding = get("groups/" + key + "/founding");
                assertThat(founding.path("yaml").asText()).contains("founding-document: \"" + founding.path("base64").asText());

                // The replica's count, and the console's (PWS-V-01): the client's write is counted, queued, not taken.
                await(() -> {
                    for (JsonNode space : get("groups/" + key + "/spaces")) {
                        if (space.path("name").asText().equals("harness-notes")) {
                            return space.path("present").asInt() == 1 && space.path("written").asInt() == 1
                                    && space.path("queued").asInt() == 1 && space.path("inProgress").asInt() == 0;
                        }
                    }
                    return false;
                });
                JsonNode entry = get("groups/" + key + "/spaces/harness-notes/entries").path("entries").get(0);
                assertThat(entry.path("type").asText()).endsWith("UiAndApiTest$Ping#v1");
                assertThat(entry.path("value").path("text").asText()).isEqualTo("hello");
                assertThat(entry.path("value").path("n").asInt()).isEqualTo(7);
                assertThat(entry.path("writer").asText()).startsWith(clientPeer);
                assertThat(entry.path("bytes").asInt()).isPositive();

                // The core fix of phase 1: the generic read above does not hide the entry from a typed reader.
                Space notes = fleet.group("home").space("harness-notes");
                assertThat(notes.read(Template.of(Ping.class), Duration.ofSeconds(2))).contains(new Ping("hello", 7));

                assertThat(get("groups/" + key + "/members").toString()).contains("\"self\":true").contains(clientPeer);
                assertThat(get("groups/" + key + "/files").path("swarm").toString()).contains("\"name\":\"notes.txt\"")
                        .contains("\"bytes\":13");
                await(() -> get("groups/" + key + "/files").path("swarm").toString().contains("App.java"));
                JsonNode copy = null;
                for (JsonNode row : get("groups/" + key + "/files").path("swarm")) {
                    if ("App.java".equals(row.path("name").asText())) {
                        copy = row;
                    }
                }
                assertThat(copy).isNotNull();
                assertThat(copy.path("kind").asText()).isEqualTo("data");
                assertThat(copy.path("path").asText()).isEqualTo("src/App.java");
                assertThat(copy.path("session").asText()).isEqualTo("s-1");

                // A file shared under the file-share convention, as Desktop and the Groovy console share one.
                Pdt clientPdt = client.getBean(Pdts.class).find("home").orElseThrow();
                Content clientContent = client.getBean(AgentSpaces.class).group("home").provider(Content.TYPE)
                        .map(Content.class::cast).orElseThrow();
                PBlob blob = PBlob.of("# plan\nship phase 1\n".getBytes(), clientPdt.store());
                clientContent.holdTree(blob.root());
                clientPdt.treeRef("file-share").swap(map -> map.assoc("files/plan.md",
                        new FileEntry(blob.root(), blob.size(), FileEntry.REGULAR, "text/markdown")));
                await(() -> get("groups/" + key + "/files").path("shared").size() == 1);
                JsonNode shared = get("groups/" + key + "/files").path("shared").get(0);
                assertThat(shared.path("key").asText()).isEqualTo("files/plan.md");
                assertThat(shared.path("name").asText()).isEqualTo("plan.md");
                assertThat(shared.path("space").asText()).isEqualTo("files");
                assertThat(shared.path("bytes").asLong()).isEqualTo(blob.size());
                assertThat(shared.path("mediaType").asText()).isEqualTo("text/markdown");

                // A coding session, as the harness writes it: presence, live activity, and a note.
                AgentSpaces.GroupContext clientHome = client.getBean(AgentSpaces.class).group("home");
                long now = System.currentTimeMillis();
                clientHome.space("harness-presence").write(new Presence("claude-code", "s-1", "laptop", "/src/app",
                        "app", List.of("edit"), now - 60_000, "main", List.of("plan", "edit")), Lease.of(Duration.ofMinutes(5)));
                clientHome.space("harness-live").write(new Activity("s-1", "claude-code", "app", Activity.PLAN,
                        "", List.of("write the test", "ship it"), List.of(), "", now - 30_000), Lease.of(Duration.ofMinutes(5)));
                clientHome.space("harness-live").write(new Activity("s-1", "claude-code", "app", Activity.EDIT,
                        "edit +2/-1", List.of(), List.of("src/Main.java"), "", now - 10_000), Lease.of(Duration.ofMinutes(5)));
                clientHome.space("harness-notes").write(new Note("k-1", "Upload test is flaky", "Retry once on 503.",
                        List.of("ci"), List.of(), "app", "", "s-1", "claude-code"), Lease.of(Duration.ofMinutes(5)));
                await(() -> get("groups/" + key + "/sessions").path("sessions").path(0).path("activity").size() == 2
                        && get("groups/" + key + "/sessions").path("notes").size() == 1);
                JsonNode session = get("groups/" + key + "/sessions").path("sessions").get(0);
                assertThat(session.path("harness").asText()).isEqualTo("claude-code");
                assertThat(session.path("repo").asText()).isEqualTo("app");
                assertThat(session.path("activity").get(0).path("kind").asText()).as("newest first").isEqualTo("edit");
                assertThat(session.path("activity").get(0).path("paths").toString()).contains("src/Main.java");
                assertThat(session.path("activity").get(1).path("steps").toString()).contains("ship it");
                assertThat(get("groups/" + key + "/sessions").path("notes").get(0).path("title").asText())
                        .isEqualTo("Upload test is flaky");

                // What the spaces are doing (the Activity page): an open task, a finished one, a review request
                // from another harness, and a reservation, beside the session and the note above.
                Lease minutes = Lease.of(Duration.ofMinutes(5));
                clientHome.space("harness-tasks").write(new Task("Fix the upload retry", "Retries stop after one.",
                        List.of(), null, "app", null, "UploadTest passes", List.of(), null), minutes);
                clientHome.space("harness-tasks").write(new Result("t-done", "completed", "Renamed the logger",
                        List.of(), List.of(), "4/4", null), minutes);
                clientHome.space("harness-reviews").write(new Task("Review the retry fix", "Commit abc123.", List.of("review"),
                        null, "app", null, "three attempts", List.of(), null), minutes,
                        Map.of("task.key", "k-review", "review.harness", "codex"));
                clientHome.space("harness-reservations").write(new Reservation("file:/src/app/Upload.java", "fixing the retry",
                        "s-1"), minutes);
                await(() -> {
                    JsonNode a = get("groups/" + key + "/activity");
                    return a.path("tasks").size() == 2 && a.path("reviews").size() == 1 && a.path("reservations").size() == 1;
                });
                JsonNode activity = get("groups/" + key + "/activity");
                assertThat(activity.path("counts").path("sessions").asInt()).isEqualTo(1);
                assertThat(activity.path("counts").path("openTasks").asInt()).isEqualTo(1);
                assertThat(activity.path("counts").path("openReviews").asInt()).isEqualTo(1);
                assertThat(activity.path("tasks").get(0).path("title").asText()).as("open work first").isEqualTo("Fix the upload retry");
                assertThat(activity.path("tasks").get(1).path("status").asText()).isEqualTo("completed");
                assertThat(activity.path("reviews").get(0).path("requestedBy").asText()).isEqualTo("codex");
                assertThat(activity.path("reservations").get(0).path("purpose").asText()).isEqualTo("fixing the retry");
                assertThat(activity.path("notes").get(0).path("title").asText()).isEqualTo("Upload test is flaky");
                assertThat(activity.path("live").size()).isEqualTo(2);
                JsonNode taskSpace = null;
                for (JsonNode s : activity.path("spaces")) {
                    if (s.path("name").asText().equals("harness-tasks")) {
                        taskSpace = s;
                    }
                }
                assertThat(taskSpace).isNotNull();
                assertThat(taskSpace.path("entries").asInt()).isEqualTo(2);
                assertThat(taskSpace.path("recent").toString()).contains("Fix the upload retry").contains("Renamed the logger");
                // Another member claims the open task: the PWS shows who holds it, instead of dropping it from its
                // pages until the claim ends (the claimed entries readAll leaves out).
                clientHome.space("harness-tasks").take(Template.of(Task.class), Lease.of(Duration.ofMinutes(5)),
                        Duration.ofSeconds(5)).orElseThrow();
                await(() -> get("groups/" + key + "/activity").path("counts").path("claimedTasks").asInt() == 1);
                JsonNode claimed = null;
                for (JsonNode t : get("groups/" + key + "/activity").path("tasks")) {
                    if (t.path("title").asText().equals("Fix the upload retry")) {
                        claimed = t;
                    }
                }
                assertThat(claimed).as("the claimed task is still listed").isNotNull();
                assertThat(claimed.path("status").asText()).isEqualTo("claimed");
                assertThat(claimed.path("claimedBy").asText()).as("the holder, by its agent").isNotBlank();
                assertThat(Instant.parse(claimed.path("claimExpires").asText())).isAfter(Instant.now());
                int inProgress = -1;
                for (JsonNode s : get("groups/" + key + "/spaces")) {
                    if (s.path("name").asText().equals("harness-tasks")) {
                        inProgress = s.path("inProgress").asInt();
                    }
                }
                assertThat(inProgress).as("the Spaces page counts it in progress").isEqualTo(1);
                assertThat(get("groups/" + key + "/spaces/harness-tasks/entries").path("entries").toString())
                        .as("the entries page lists it, claimed").contains("\"state\":\"claimed\"")
                        .contains("Fix the upload retry");
                // The Spaces page's entries carry their one line and when they were written.
                JsonNode note = get("groups/" + key + "/spaces/harness-notes/entries").path("entries").get(0);
                assertThat(note.path("summary").asText()).isEqualTo("Upload test is flaky");
                assertThat(Instant.parse(note.path("at").asText())).isAfter(Instant.now().minusSeconds(600));
                assertThat(activity.path("spaces").get(0).path("latest").asText())
                        .as("the most recently written space first")
                        .isGreaterThanOrEqualTo(activity.path("spaces").get(1).path("latest").asText(""));
                // The command center (pws-sfs-planner.md §3.11): the claim is a lock and the session's work, the
                // reservation a lock, the review request in the backlog; Nudge writes a session order in the inbox.
                JsonNode command = get("groups/" + key + "/command");
                assertThat(command.path("pulse").path("locks").asInt()).isEqualTo(2);
                assertThat(command.path("locks").toString()).contains("\"kind\":\"task\"").contains("\"kind\":\"file\"")
                        .contains("Fix the upload retry");
                assertThat(command.path("backlog").toString()).contains("Review the retry fix");
                assertThat(command.path("wip").toString()).contains("\"session\":\"s-1\"");
                HttpResponse<String> nudged = HTTP.send(HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/groups/" + key
                        + "/command/order")).header("Authorization", "Bearer " + token).header("Content-Type", "application/json")
                        .POST(HttpRequest.BodyPublishers.ofString("{\"action\":\"nudge\",\"session\":\"s-1\"}")).build(),
                        HttpResponse.BodyHandlers.ofString());
                assertThat(nudged.statusCode()).as(nudged.body()).isEqualTo(202);
                await(() -> clientHome.space("inbox").readAll(Template.of(Order.class), 10).stream()
                        .anyMatch(o -> o.action().equals(Order.NUDGE) && "s-1".equals(o.session())));
                HttpResponse<String> bad = HTTP.send(HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/groups/" + key
                        + "/command/order")).header("Authorization", "Bearer " + token).header("Content-Type", "application/json")
                        .POST(HttpRequest.BodyPublishers.ofString("{\"action\":\"cancel\",\"session\":\"s-1\"}")).build(),
                        HttpResponse.BodyHandlers.ofString());
                assertThat(bad.statusCode()).as("a request action is the inbox's, not the command center's").isEqualTo(400);
                log.capture();
                assertThat(get("groups/" + key + "/cards").isArray()).isTrue();
                assertThat(get("groups/nope/spaces").path("error").asText()).contains("no group");

                JsonNode lines = get("log").path("lines");
                assertThat(lines.toString()).contains("member.joined").contains("entry.written")
                        .contains("file.published").contains("file.shared").contains("pws.started")
                        .doesNotContain("hello").doesNotContain("ship phase 1");
            }
            // A member leaves the view when its leave arrives or the failure detector gives up on it.
            long started = System.nanoTime();
            await(() -> {
                log.capture();
                return get("log?kind=member").path("lines").toString().contains("member.left");
            });
            System.out.println("[measure] member.left logged " + Duration.ofNanos(System.nanoTime() - started).toMillis()
                    + " ms after the client closed");
        }
    }

    @Test
    void theUiServesItsFilesAndABrowserSignsInByLinkOnceOrByToken() throws Exception {
        try (Pws.Running pws = Pws.start(PwsStartTest.args(dir, ClientPeer.freePort()))) {
            url = pws.url();
            token = Files.readString(dir.resolve("pws/token")).strip();

            HttpResponse<String> index = HTTP.send(HttpRequest.newBuilder(URI.create(url + "/")).build(),
                    HttpResponse.BodyHandlers.ofString());
            assertThat(index.statusCode()).isEqualTo(200);
            assertThat(index.body()).contains("AgentSpaces").contains("/ui/app.js").doesNotContain("bad-monkey");
            assertThat(index.headers().firstValue("Content-Security-Policy").orElse("")).contains("default-src 'self'")
                    .contains("frame-ancestors 'none'");
            assertThat(status("/ui/app.js", null)).isEqualTo(200);
            assertThat(status("/ui/agentspaces-mark.svg", null)).isEqualTo(200);
            assertThat(status("/ui/missing.js", null)).isEqualTo(404);
            assertThat(status("/ui/..%2Fapplication.yml", null)).isEqualTo(404);
            assertThat(status("/pws/api/v1/groups", null)).isEqualTo(401);

            String link = PwsAuth.link(token, Instant.now());
            HttpResponse<Void> signIn = HTTP.send(HttpRequest.newBuilder(URI.create(url + link)).build(),
                    HttpResponse.BodyHandlers.discarding());
            assertThat(signIn.statusCode()).isEqualTo(303);
            String cookie = signIn.headers().firstValue("Set-Cookie").orElseThrow();
            assertThat(cookie).contains("HttpOnly").contains("SameSite=Strict");
            assertThat(status("/pws/api/v1/groups", cookie.substring(0, cookie.indexOf(';')))).isEqualTo(200);
            HttpResponse<Void> again = HTTP.send(HttpRequest.newBuilder(URI.create(url + link)).build(),
                    HttpResponse.BodyHandlers.discarding());
            assertThat(again.headers().firstValue("Location").orElse("")).contains("expired");
            assertThat(again.headers().firstValue("Set-Cookie")).isEmpty();
            String stale = PwsAuth.link(token, Instant.now().minusSeconds(120));
            assertThat(HTTP.send(HttpRequest.newBuilder(URI.create(url + stale)).build(),
                    HttpResponse.BodyHandlers.discarding()).headers().firstValue("Set-Cookie")).isEmpty();

            assertThat(post("{\"token\":\"wrong\"}", null).statusCode()).isEqualTo(401);
            assertThat(post("{\"token\":\"" + token + "\"}", "http://evil.example").statusCode()).isEqualTo(403);
            HttpResponse<String> pasted = post("{\"token\":\"" + token + "\"}", url);
            assertThat(pasted.statusCode()).isEqualTo(200);
            String session = pasted.headers().firstValue("Set-Cookie").orElseThrow();
            assertThat(status("/pws/api/v1/status", session.substring(0, session.indexOf(';')))).isEqualTo(200);
        }
    }

    @Test
    void aSignedInPageGetsAChangeEventForEachLogLine() throws Exception {
        try (Pws.Running pws = Pws.start(PwsStartTest.args(dir, ClientPeer.freePort()))) {
            url = pws.url();
            token = Files.readString(dir.resolve("pws/token")).strip();
            assertThat(status("/pws/api/v1/events", null)).isEqualTo(401);

            java.util.concurrent.BlockingQueue<String> lines = new java.util.concurrent.LinkedBlockingQueue<>();
            var stream = HTTP.sendAsync(HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/events"))
                    .header("Authorization", "Bearer " + token).build(), HttpResponse.BodyHandlers.ofLines())
                    // Async: a response already in when the callback is attached would otherwise run it on this
                    // thread, which then reads the endless stream and never reaches the timeouts below.
                    .thenAcceptAsync(r -> {
                        assertThat(r.headers().firstValue("Content-Type").orElse("")).startsWith("text/event-stream");
                        r.body().forEach(lines::add);
                    });
            // fm: (a) hang guard, 10 s for a loopback stream (policy)
            assertThat(lines.poll(10, java.util.concurrent.TimeUnit.SECONDS)).isEqualTo("retry: 5000");
            assertThat(lines.poll(10, java.util.concurrent.TimeUnit.SECONDS)).isEqualTo(": connected");
            await(() -> pws.context().getBean(PwsEvents.class).open() == 1);

            pws.context().getBean(PwsLog.class).write("member.joined", "aspace://g", "peer", "member peer",
                    java.util.Map.of());
            String line;
            do {
                line = lines.poll(10, java.util.concurrent.TimeUnit.SECONDS);
            } while (line != null && line.isEmpty());
            assertThat(line).isEqualTo("event: change");
            assertThat(lines.poll(10, java.util.concurrent.TimeUnit.SECONDS)).isEqualTo("data: member.joined");
            stream.cancel(true);
        }
    }

    private HttpResponse<String> post(String body, String origin) throws Exception {
        HttpRequest.Builder request = HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/session"))
                .header("Content-Type", "application/json").POST(HttpRequest.BodyPublishers.ofString(body));
        if (origin != null) {
            request.header("Origin", origin);
        }
        return HTTP.send(request.build(), HttpResponse.BodyHandlers.ofString());
    }

    private int status(String path, String cookie) throws Exception {
        HttpRequest.Builder request = HttpRequest.newBuilder(URI.create(url + path));
        if (cookie != null) {
            request.header("Cookie", cookie);
        }
        return HTTP.send(request.build(), HttpResponse.BodyHandlers.discarding()).statusCode();
    }

    private JsonNode get(String route) throws Exception {
        HttpResponse<String> response = HTTP.send(HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/" + route))
                .header("Authorization", "Bearer " + token).build(), HttpResponse.BodyHandlers.ofString());
        return JSON.readTree(response.body());
    }

    private static void await(Check check) throws Exception {
        long deadline = System.nanoTime() + Duration.ofSeconds(20).toNanos();
        while (!check.ok()) {
            if (System.nanoTime() > deadline) {
                throw new AssertionError("timed out after 20 s");
            }
            Thread.sleep(50);
        }
    }

    @FunctionalInterface
    private interface Check {
        boolean ok() throws Exception;
    }
}
