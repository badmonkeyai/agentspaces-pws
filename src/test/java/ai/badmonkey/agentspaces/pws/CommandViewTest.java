/*
 * Copyright 2026 Bad Monkey AI
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package ai.badmonkey.agentspaces.pws;

import static org.assertj.core.api.Assertions.assertThat;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.time.Instant;
import java.util.List;
import org.junit.jupiter.api.Test;

/** The command center's cross-checks (srad/developer-tools/pws-sfs-planner.md §3.11.1), one per test. */
class CommandViewTest {

    private static final ObjectMapper JSON = new ObjectMapper();
    private static final long NOW = Instant.parse("2026-12-31T12:00:00Z").toEpochMilli();
    private static final CommandView.Thresholds LIMITS = CommandView.Thresholds.defaults();

    private final ObjectNode activity = JSON.createObjectNode();

    CommandViewTest() {
        for (String k : List.of("sessions", "tasks", "reviews", "bids", "reservations", "live", "spaces")) {
            activity.putArray(k);
        }
    }

    private static String ago(int minutes) {
        return Instant.ofEpochMilli(NOW - minutes * 60_000L).toString();
    }

    private void session(String session, String agent, String harness) {
        ((ArrayNode) activity.get("sessions")).addObject().put("session", session).put("by", agent)
                .put("harness", harness).put("repo", "/src/app").put("since", ago(120));
    }

    private void live(String session, String kind, int minutesAgo, String... paths) {
        ObjectNode a = ((ArrayNode) activity.get("live")).addObject().put("session", session).put("kind", kind)
                .put("at", ago(minutesAgo));
        ArrayNode p = a.putArray("paths");
        for (String path : paths) {
            p.add(path);
        }
    }

    private ObjectNode claim(String id, String holder, Integer progressMinutesAgo) {
        ObjectNode t = ((ArrayNode) activity.get("tasks")).addObject().put("space", "harness-tasks").put("id", id)
                .put("title", "Task " + id).put("repo", "/src/app").put("by", holder).put("at", ago(90))
                .put("status", progressMinutesAgo == null ? "claimed" : "progress").put("claimedBy", holder)
                .put("claimExpires", ago(-10));
        if (progressMinutesAgo != null) {
            t.put("progressAt", ago(progressMinutesAgo)).put("note", "half way").put("percent", 50);
        }
        return t;
    }

    private void open(String id, String repo, int minutesAgo) {
        ((ArrayNode) activity.get("tasks")).addObject().put("space", "harness-tasks").put("id", id)
                .put("title", "Open " + id).put("repo", repo).put("by", "someone").put("at", ago(minutesAgo))
                .put("status", "open");
    }

    private JsonNode command() {
        return CommandView.from(activity, List.of(), LIMITS, NOW);
    }

    private static JsonNode member(JsonNode command, String agent) {
        for (JsonNode m : command.path("wip")) {
            if (m.path("agent").asText().equals(agent)) {
                return m;
            }
        }
        throw new AssertionError("no member " + agent + " in " + command.path("wip"));
    }

    private static JsonNode lock(JsonNode command, String kind) {
        for (JsonNode l : command.path("locks")) {
            if (l.path("kind").asText().equals(kind)) {
                return l;
            }
        }
        throw new AssertionError("no " + kind + " lock in " + command.path("locks"));
    }

    @Test
    void aClaimBackedByAnEditIsMovingWithTheFileAsEvidence() {
        session("s-1", "agent-1", "codex");
        claim("t1", "agent-1", 20);
        live("s-1", "edit", 2, "src/Views.java");
        JsonNode m = member(command(), "agent-1");
        assertThat(m.path("state").asText()).isEqualTo("moving");
        assertThat(m.path("evidence").asText()).contains("Views.java").contains("2m ago");
    }

    @Test
    void aClaimBackedByATurnIsMovingWithoutAnEdit() {
        session("s-1", "agent-1", "codex");
        claim("t1", "agent-1", null);
        live("s-1", "turn", 4);
        assertThat(member(command(), "agent-1").path("evidence").asText()).contains("turn ended 4m ago");
    }

    @Test
    void aClaimWithNothingForHalfAnHourIsQuiet() {
        session("s-1", "agent-1", "antigravity");
        claim("t1", "agent-1", 52);
        live("s-1", "edit", 40, "src/A.java");
        JsonNode m = member(command(), "agent-1");
        assertThat(m.path("state").asText()).isEqualTo("quiet");
        assertThat(m.path("evidence").asText()).contains("40m");
    }

    @Test
    void aHolderWhosePresenceLapsedIsGoneAndItsLocksStale() {
        claim("t1", "agent-9", 5);
        JsonNode c = command();
        assertThat(member(c, "agent-9").path("state").asText()).isEqualTo("gone");
        assertThat(lock(c, "task").path("state").asText()).isEqualTo("stale");
        assertThat(lock(c, "task").path("why").asText()).contains("presence lapsed");
    }

    @Test
    void aReservationWithoutAnEditToItsFileGoesStale() {
        session("s-1", "agent-1", "antigravity");
        ((ArrayNode) activity.get("reservations")).addObject().put("id", "r1")
                .put("resource", "file:/src/app/docs/EVOLUTION-SPACES.md").put("purpose", "").put("by", "agent-1")
                .put("at", ago(45)).put("expires", ago(-14));
        live("s-1", "edit", 31, "docs/EVOLUTION-SPACES.md");
        JsonNode l = lock(command(), "file");
        assertThat(l.path("state").asText()).isEqualTo("stale");
        assertThat(l.path("why").asText()).contains("no edit to the file in 31m");
        assertThat(l.path("evidence").asText()).contains("edited 31m ago");
        assertThat(l.path("session").asText()).as("Release needs the holder's session").isEqualTo("s-1");
    }

    @Test
    void aReservationInUseIsOk() {
        session("s-1", "agent-1", "codex");
        ((ArrayNode) activity.get("reservations")).addObject().put("id", "r1").put("resource", "file:/src/app/A.java")
                .put("purpose", "fixing").put("by", "agent-1").put("at", ago(45)).put("expires", ago(-14));
        live("s-1", "edit", 3, "A.java");
        assertThat(lock(command(), "file").path("state").asText()).isEqualTo("ok");
    }

    @Test
    void aFinishedTaskStillHeldIsStale() {
        session("s-1", "agent-1", "codex");
        claim("t1", "agent-1", 1);
        ((ArrayNode) activity.get("tasks")).addObject().put("space", "harness-tasks").put("id", "t1")
                .put("title", "done").put("status", "completed").put("at", ago(1));
        JsonNode l = lock(command(), "task");
        assertThat(l.path("state").asText()).isEqualTo("stale");
        assertThat(l.path("why").asText()).contains("finished (completed)");
    }

    @Test
    void anIdleMemberWithFittingWorkIsOfferedTheNewestItem() {
        session("s-1", "agent-1", "claude-code");
        open("o1", "/src/app", 180);
        open("o2", "", 30);
        open("o3", "/elsewhere", 10);
        JsonNode m = member(command(), "agent-1");
        assertThat(m.path("state").asText()).isEqualTo("idle with work");
        assertThat(m.path("evidence").asText()).contains("2 open items fit").contains("Open o2");
        assertThat(m.path("offer").asText()).isEqualTo("o2");
    }

    @Test
    void aMemberWhoseTurnJustEndedIsBetweenTasks() {
        session("s-1", "agent-1", "claude-code");
        open("o1", "/src/app", 180);
        live("s-1", "turn", 1);
        assertThat(member(command(), "agent-1").path("state").asText()).isEqualTo("between tasks");
    }

    @Test
    void aRequestWhoseWindowClosedWithNoBidIsStuckAndSortsFirst() {
        open("o1", "", 5);
        ObjectNode q = ((ArrayNode) activity.get("bids")).addObject().put("id", "q1").put("title", "OMS hook 2")
                .put("repo", "").put("by", "owner").put("at", ago(70)).put("closes", ago(60)).put("state", "awarding");
        q.putArray("bids");
        JsonNode c = command();
        JsonNode first = c.path("backlog").get(0);
        assertThat(first.path("id").asText()).isEqualTo("q1");
        assertThat(first.path("state").asText()).isEqualTo("stuck");
        assertThat(first.path("why").asText()).contains("no bid");
        assertThat(c.path("pulse").path("stuck").asInt()).isEqualTo(1);
    }

    @Test
    void anAwardWithNothingFromItsWinnerGoesStale() {
        session("s-2", "agent-2", "codex");
        ObjectNode q = ((ArrayNode) activity.get("bids")).addObject().put("id", "q1").put("title", "OMS wave 3")
                .put("at", ago(120)).put("closes", ago(100)).put("state", "awarded").put("winner", "agent-2");
        q.putArray("bids").addObject();
        JsonNode l = lock(command(), "award");
        assertThat(l.path("state").asText()).isEqualTo("stale");
        assertThat(l.path("why").asText()).contains("nothing from the winner");
    }

    @Test
    void aReviewUnclaimedForAnHourWhileAReviewerIsLiveIsStuck() {
        session("s-1", "agent-1", "claude-code");
        ((ArrayNode) activity.get("reviews")).addObject().put("id", "rv1").put("title", "Review the fix")
                .put("repo", "").put("by", "x").put("at", ago(75)).put("requestedBy", "codex").put("status", "open");
        JsonNode item = command().path("backlog").get(0);
        assertThat(item.path("state").asText()).isEqualTo("stuck");
        assertThat(item.path("why").asText()).contains("while a reviewer is live");
    }

    @Test
    void aMembersOwnReviewRequestDoesNotFitIt() {
        session("s-1", "agent-1", "codex");
        ((ArrayNode) activity.get("reviews")).addObject().put("id", "rv1").put("title", "Review mine")
                .put("repo", "").put("by", "x").put("at", ago(5)).put("requestedBy", "codex").put("status", "open");
        assertThat(member(command(), "agent-1").path("state").asText()).isEqualTo("idle");
    }

    @Test
    void thePulseCountsStatesLocksAndBacklog() {
        session("s-1", "agent-1", "codex");
        claim("t1", "agent-1", 2);
        live("s-1", "edit", 1, "A.java");
        session("s-2", "agent-2", "claude-code");
        open("o1", "", 5);
        JsonNode pulse = command().path("pulse");
        assertThat(pulse.path("members").asInt()).isEqualTo(2);
        assertThat(pulse.path("states").path("moving").asInt()).isEqualTo(1);
        assertThat(pulse.path("states").path("idle with work").asInt()).isEqualTo(1);
        assertThat(pulse.path("locks").asInt()).isEqualTo(1);
        assertThat(pulse.path("backlog").asInt()).isEqualTo(1);
    }
}
