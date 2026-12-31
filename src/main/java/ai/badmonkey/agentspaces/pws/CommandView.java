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

import ai.badmonkey.agentspaces.agent.AgentSpaces;
import ai.badmonkey.agentspaces.api.space.Lease;
import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.api.space.Template;
import ai.badmonkey.agentspaces.harness.records.Order;
import ai.badmonkey.agentspaces.harness.records.Status;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The command center (srad/developer-tools/pws-sfs-planner.md §3.11): the pulse, the work in progress per member,
 * the locks held, the backlog and the spaces, each state worked out from records in more than one space (§3.11.1)
 * with its evidence beside it. It reads what {@link ActivityView} reads plus the {@code status} space, and adds no
 * record; the owner's actions are {@link Order}s the holder's resident carries out.
 */
final class CommandView {

    static final String STATUS = "status";
    private static final int ALL = 10_000;
    private static final int SCAN = 5_000;
    private static final Duration ORDER_TTL = Duration.ofDays(1);
    private static final ObjectMapper JSON = new ObjectMapper();

    /** The {@code pws.command.*} thresholds, in milliseconds. */
    record Thresholds(long moving, long quiet, long lock, long award, long idle, long review) {
        static Thresholds of(PwsProperties.Command c) {
            return new Thresholds(c.getMoving().toMillis(), c.getQuiet().toMillis(), c.getLock().toMillis(),
                    c.getAward().toMillis(), c.getIdle().toMillis(), c.getReview().toMillis());
        }

        static Thresholds defaults() {
            return of(new PwsProperties.Command());
        }
    }

    private CommandView() {
    }

    static ObjectNode of(AgentSpaces.GroupContext context, Thresholds limits) {
        ObjectNode activity = ActivityView.of(context, ALL, ALL);
        List<ObjectNode> statuses = new ArrayList<>();
        if (context.spaceNames().contains(STATUS)) {
            for (Space.Entry<Status> e : context.space(STATUS).readAllEntries(Template.of(Status.class), SCAN)) {
                Status s = e.value();
                ObjectNode row = JSON.createObjectNode();
                row.put("session", s.session());
                row.put("state", s.state());
                row.put("task", s.task() == null ? "" : s.task());
                row.put("note", s.note() == null ? "" : s.note());
                row.put("next", s.next() == null ? "" : s.next());
                row.put("at", e.issued() == null ? "" : Instant.ofEpochMilli(e.issued().physical()).toString());
                statuses.add(row);
            }
        }
        return from(activity, statuses, limits, System.currentTimeMillis());
    }

    /** The command center from an {@link ActivityView} and the {@code status} rows, at {@code now}. */
    static ObjectNode from(JsonNode activity, List<ObjectNode> statuses, Thresholds limits, long now) {
        ObjectNode out = JSON.createObjectNode();
        out.put("at", Instant.ofEpochMilli(now).toString());

        // Who is live, by the agent that writes for each session (a claim, a reservation and an award name the agent).
        Map<String, JsonNode> presence = new LinkedHashMap<>();
        Map<String, String> agentOf = new HashMap<>();
        for (JsonNode s : activity.path("sessions")) {
            presence.put(s.path("by").asText(), s);
            agentOf.put(s.path("session").asText(), s.path("by").asText());
        }
        Map<String, ObjectNode> statusOf = new HashMap<>();
        statuses.forEach(s -> statusOf.merge(s.path("session").asText(), s,
                (a, b) -> a.path("at").asText().compareTo(b.path("at").asText()) >= 0 ? a : b));

        // Each session's newest edit and turn, and when it last touched each path.
        Map<String, Long> lastEdit = new HashMap<>();
        Map<String, Long> lastTurn = new HashMap<>();
        Map<String, String> lastEditPath = new HashMap<>();
        Map<String, Map<String, Long>> pathEdited = new HashMap<>();
        for (JsonNode a : activity.path("live")) {
            String agent = agentOf.getOrDefault(a.path("session").asText(), a.path("session").asText());
            long at = millis(a.path("at").asText());
            switch (a.path("kind").asText()) {
                case "edit" -> {
                    if (at > lastEdit.getOrDefault(agent, 0L)) {
                        lastEdit.put(agent, at);
                        if (!a.path("paths").isEmpty()) {
                            lastEditPath.put(agent, a.path("paths").get(0).asText());
                        }
                    }
                    for (JsonNode p : a.path("paths")) {
                        pathEdited.computeIfAbsent(agent, k -> new HashMap<>()).merge(p.asText(), at, Math::max);
                    }
                }
                case "turn", "plan", "prompt" -> lastTurn.merge(agent, at, Math::max);
                default -> { }
            }
        }

        // The tasks: claims and open ones, in harness-tasks and team-* spaces; finished ones by id.
        List<JsonNode> claims = new ArrayList<>();
        List<JsonNode> open = new ArrayList<>();
        Map<String, JsonNode> finished = new HashMap<>();
        for (JsonNode t : activity.path("tasks")) {
            switch (t.path("status").asText()) {
                case "claimed", "progress" -> claims.add(t);
                case "open" -> open.add(t);
                default -> finished.put(t.path("id").asText(), t);
            }
        }
        List<JsonNode> reviewClaims = new ArrayList<>();
        List<JsonNode> openReviews = new ArrayList<>();
        for (JsonNode r : activity.path("reviews")) {
            switch (r.path("status").asText()) {
                case "claimed", "progress" -> reviewClaims.add(r);
                case "open" -> openReviews.add(r);
                default -> { }
            }
        }

        // Locks held.
        ArrayNode locks = JSON.createArrayNode();
        Map<String, Integer> locksBy = new HashMap<>();
        Map<String, Integer> staleLocks = new HashMap<>();
        for (JsonNode r : activity.path("reservations")) {
            String holder = r.path("by").asText();
            ObjectNode row = lock(locks, "file", r.path("id").asText(), shortResource(r.path("resource").asText()),
                    holder, presence, r.path("expires").asText(), now);
            row.put("auto", r.path("purpose").asText().isBlank() || r.path("purpose").asText().contains("auto"));
            Long edited = edited(pathEdited.getOrDefault(holder, Map.of()), shortResource(r.path("resource").asText()));
            long since = Math.max(millis(r.path("at").asText()), edited == null ? 0 : edited);
            if (edited != null) {
                row.put("evidence", "edited " + ago(edited, now));
            }
            if (!row.path("state").asText().equals("stale") && now - since > limits.lock()) {
                row.put("state", "stale");
                row.put("why", "no edit to the file in " + minutes(now - since));
            }
            count(locksBy, staleLocks, holder, row);
        }
        for (JsonNode c : claims) {
            String holder = c.path("claimedBy").asText();
            ObjectNode row = lock(locks, "task", c.path("id").asText(), c.path("title").asText(), holder, presence,
                    c.path("claimExpires").asText(), now);
            row.put("space", c.path("space").asText());
            if (c.has("progressAt")) {
                row.put("evidence", "progress " + ago(millis(c.path("progressAt").asText()), now));
            }
            count(locksBy, staleLocks, holder, row);
        }
        for (JsonNode c : reviewClaims) {
            String holder = c.path("claimedBy").asText();
            ObjectNode row = lock(locks, "review", c.path("id").asText(), c.path("title").asText(), holder, presence,
                    c.path("claimExpires").asText(), now);
            count(locksBy, staleLocks, holder, row);
        }
        List<JsonNode> requestsOpen = new ArrayList<>();
        for (JsonNode q : activity.path("bids")) {
            String state = q.path("state").asText();
            if (state.equals("awarded")) {
                String holder = q.path("winner").asText();
                ObjectNode row = lock(locks, "award", q.path("id").asText(), q.path("title").asText(), holder,
                        presence, "", now);
                long quiet = Math.max(Math.max(lastEdit.getOrDefault(holder, 0L), lastTurn.getOrDefault(holder, 0L)),
                        millis(q.path("closes").asText()));
                if (!row.path("state").asText().equals("stale") && now - quiet > limits.award()) {
                    row.put("state", "stale");
                    row.put("why", "nothing from the winner in " + minutes(now - quiet));
                }
                count(locksBy, staleLocks, holder, row);
            } else if (state.equals("bidding") || state.equals("awarding")) {
                requestsOpen.add(q);
            }
        }
        // Finished but held: a task with a result and a live claim by the same holder.
        for (JsonNode l : locks) {
            JsonNode done = finished.get(l.path("id").asText());
            if (done != null && (l.path("kind").asText().equals("task") || l.path("kind").asText().equals("award"))) {
                ((ObjectNode) l).put("state", "stale");
                ((ObjectNode) l).put("why", "finished (" + done.path("status").asText() + ") but still held");
            }
        }

        // The backlog, stuck items first.
        ArrayNode backlog = JSON.createArrayNode();
        List<ObjectNode> items = new ArrayList<>();
        for (JsonNode t : open) {
            items.add(item("task", t, t.path("space").asText(), now));
        }
        for (JsonNode r : openReviews) {
            ObjectNode row = item("review", r, "harness-reviews", now);
            boolean reviewerLive = presence.values().stream()
                    .anyMatch(p -> !p.path("harness").asText().equals(r.path("requestedBy").asText()));
            if (now - millis(r.path("at").asText()) > limits.review() && reviewerLive) {
                row.put("state", "stuck");
                row.put("why", "unclaimed " + minutes(now - millis(r.path("at").asText())) + " while a reviewer is live");
            }
            items.add(row);
        }
        for (JsonNode q : requestsOpen) {
            ObjectNode row = item("request", q, "inbox", now);
            row.put("bids", q.path("bids").size());
            if (q.path("state").asText().equals("awarding") && q.path("bids").isEmpty()) {
                row.put("state", "stuck");
                row.put("why", "bidding closed " + ago(millis(q.path("closes").asText()), now) + " with no bid");
            }
            items.add(row);
        }
        items.sort(Comparator.comparing((ObjectNode r) -> r.path("state").asText().equals("stuck") ? 0 : 1)
                .thenComparing(r -> r.path("at").asText(), Comparator.reverseOrder()));
        items.forEach(backlog::add);

        // Work in progress: one row per live member or holder of a claim.
        ArrayNode wip = JSON.createArrayNode();
        Map<String, List<JsonNode>> claimsBy = new LinkedHashMap<>();
        claims.forEach(c -> claimsBy.computeIfAbsent(c.path("claimedBy").asText(), k -> new ArrayList<>()).add(c));
        List<String> members = new ArrayList<>(presence.keySet());
        claimsBy.keySet().stream().filter(k -> !presence.containsKey(k)).forEach(members::add);
        Map<String, Integer> states = new LinkedHashMap<>();
        for (String agent : members) {
            JsonNode p = presence.get(agent);
            ObjectNode row = wip.addObject();
            row.put("agent", agent);
            row.put("live", p != null);
            if (p != null) {
                row.put("session", p.path("session").asText());
                row.put("harness", p.path("harness").asText());
                row.put("repo", p.path("repo").asText());
                row.put("since", p.path("since").asText());
            }
            ArrayNode held = row.putArray("tasks");
            claimsBy.getOrDefault(agent, List.of()).forEach(c -> {
                ObjectNode t = held.addObject();
                t.put("id", c.path("id").asText());
                t.put("title", c.path("title").asText());
                t.put("space", c.path("space").asText());
                t.put("claimExpires", c.path("claimExpires").asText());
                if (c.has("progressAt")) {
                    t.put("progressAt", c.path("progressAt").asText());
                    t.put("note", c.path("note").asText());
                    t.put("percent", c.path("percent").asInt(-1));
                }
            });
            long edit = lastEdit.getOrDefault(agent, 0L);
            long turn = lastTurn.getOrDefault(agent, 0L);
            if (edit > 0) {
                row.put("lastEdit", Instant.ofEpochMilli(edit).toString());
                row.put("editing", lastEditPath.getOrDefault(agent, ""));
            }
            if (turn > 0) {
                row.put("lastTurn", Instant.ofEpochMilli(turn).toString());
            }
            row.put("locks", locksBy.getOrDefault(agent, 0));
            row.put("staleLocks", staleLocks.getOrDefault(agent, 0));
            ObjectNode status = p == null ? null : statusOf.get(p.path("session").asText());
            if (status != null) {
                row.set("status", status);
            }
            String state;
            String evidence;
            long progress = claimsBy.getOrDefault(agent, List.of()).stream()
                    .mapToLong(c -> millis(c.path("progressAt").asText(""))).max().orElse(0);
            long newest = Math.max(Math.max(edit, turn), progress);
            if (p == null) {
                state = "gone";
                evidence = "holds a claim but its presence lapsed";
            } else if (!held.isEmpty()) {
                if (edit > 0 && now - edit <= limits.moving()) {
                    state = "moving";
                    evidence = "edited " + tail(lastEditPath.getOrDefault(agent, "")) + " " + ago(edit, now);
                } else if (turn > 0 && now - turn <= limits.moving()) {
                    state = "moving";
                    evidence = "turn ended " + ago(turn, now);
                } else if (newest == 0 || now - newest > limits.quiet()) {
                    state = "quiet";
                    evidence = newest == 0 ? "no progress, turn or edit seen" : "nothing for " + minutes(now - newest);
                } else {
                    state = "working";
                    evidence = "last sign " + ago(newest, now);
                }
            } else if (turn > 0 && now - turn <= limits.idle()) {
                state = "between tasks";
                evidence = "turn ended " + ago(turn, now) + ", no claim";
            } else {
                List<ObjectNode> fits = fits(items, p);
                state = fits.isEmpty() ? "idle" : "idle with work";
                evidence = fits.isEmpty() ? "no claim, nothing in the backlog fits"
                        : fits.size() + " open items fit (top: " + fits.get(0).path("title").asText() + ")";
                if (!fits.isEmpty()) {
                    row.put("offer", fits.get(0).path("id").asText());
                }
            }
            row.put("state", state);
            row.put("evidence", evidence);
            states.merge(state, 1, Integer::sum);
        }

        int stale = 0;
        for (JsonNode l : locks) {
            stale += l.path("state").asText().equals("stale") ? 1 : 0;
        }
        int stuck = 0;
        for (JsonNode b : backlog) {
            stuck += b.path("state").asText().equals("stuck") ? 1 : 0;
        }
        ObjectNode pulse = out.putObject("pulse");
        pulse.put("members", wip.size());
        ObjectNode byState = pulse.putObject("states");
        states.forEach(byState::put);
        pulse.put("locks", locks.size());
        pulse.put("staleLocks", stale);
        pulse.put("backlog", backlog.size());
        pulse.put("stuck", stuck);
        out.set("wip", wip);
        out.set("locks", locks);
        out.set("backlog", backlog);
        out.set("spaces", activity.path("spaces"));
        return out;
    }

    /**
     * Writes an owner's action from the command center as an {@link Order} in {@code inbox}
     * (srad/developer-tools/pws-sfs-planner.md §3.11, PSP-CC-06): nudge, offer and stop on a session; unlock on a
     * reservation; unclaim on a task or review claim. The resident hosting the session carries it out; the PWS writes
     * nothing as another member. Release on an award is the inbox's own order ({@link InboxView#order}).
     */
    static ObjectNode order(AgentSpaces.GroupContext context, JsonNode body) {
        if (!context.spaceNames().contains(ActivityView.INBOX)) {
            throw new IllegalArgumentException("this group has no inbox space");
        }
        String action = body.path("action").asText("");
        if (!Order.SESSION_ACTIONS.contains(action)) {
            throw new IllegalArgumentException("action is one of " + Order.SESSION_ACTIONS + ", not " + action);
        }
        String session = body.path("session").asText("").strip();
        if (session.isEmpty()) {
            throw new IllegalArgumentException("session is required");
        }
        String target = body.path("target").asText("").strip();
        if (action.equals(Order.NUDGE) || action.equals(Order.STOP)) {
            target = session;
        } else if (target.isEmpty()) {
            throw new IllegalArgumentException("a " + action + " order names its target");
        }
        String from = body.path("from").asText("").isBlank() ? "the PWS" : body.path("from").asText().strip();
        String reason = body.path("reason").asText("").isBlank() ? null : body.path("reason").asText().strip();
        Order order = new Order(target, action, from, reason, 0, session);
        var written = context.space(ActivityView.INBOX).write(order, Lease.of(ORDER_TTL), Map.of());
        ObjectNode out = JSON.createObjectNode();
        out.put("order", written.entryId().toString());
        out.put("action", action);
        out.put("session", session);
        out.put("target", target);
        return out;
    }

    private static ObjectNode lock(ArrayNode locks, String kind, String id, String what, String holder,
                                   Map<String, JsonNode> presence, String expires, long now) {
        ObjectNode row = locks.addObject();
        row.put("kind", kind);
        row.put("id", id);
        row.put("what", what);
        row.put("holder", holder);
        JsonNode p = presence.get(holder);
        if (p != null) {
            row.put("session", p.path("session").asText());
            row.put("harness", p.path("harness").asText());
        }
        if (!expires.isBlank()) {
            row.put("expires", expires);
            row.put("left", minutes(Math.max(0, millis(expires) - now)));
        }
        if (p == null) {
            row.put("state", "stale");
            row.put("why", "the holder's presence lapsed");
        } else {
            row.put("state", "ok");
        }
        return row;
    }

    private static void count(Map<String, Integer> locksBy, Map<String, Integer> staleLocks, String holder, JsonNode row) {
        locksBy.merge(holder, 1, Integer::sum);
        if (row.path("state").asText().equals("stale")) {
            staleLocks.merge(holder, 1, Integer::sum);
        }
    }

    private static ObjectNode item(String kind, JsonNode source, String space, long now) {
        ObjectNode row = JSON.createObjectNode();
        row.put("kind", kind);
        row.put("id", source.path("id").asText());
        row.put("title", source.path("title").asText());
        row.put("space", space);
        row.put("repo", source.path("repo").asText());
        row.put("by", source.path("by").asText());
        row.put("at", source.path("at").asText());
        row.put("age", minutes(Math.max(0, now - millis(source.path("at").asText()))));
        if (source.has("requestedBy")) {
            row.put("requestedBy", source.path("requestedBy").asText());
        }
        row.put("state", "open");
        return row;
    }

    /** The backlog items a live member could take: in its repo or in none, and never a review it asked for. */
    private static List<ObjectNode> fits(List<ObjectNode> items, JsonNode member) {
        String repo = member.path("repo").asText();
        String harness = member.path("harness").asText();
        List<ObjectNode> out = new ArrayList<>();
        for (ObjectNode i : items) {
            if (i.path("kind").asText().equals("review") && i.path("requestedBy").asText().equals(harness)) {
                continue;
            }
            String r = i.path("repo").asText();
            if (r.isBlank() || r.equals(repo) || repo.startsWith(r) || r.startsWith(repo)) {
                out.add(i);
            }
        }
        return out;
    }

    /** The newest edit to {@code file} (absolute) among {@code paths} (absolute, or relative to a repository). */
    private static Long edited(Map<String, Long> paths, String file) {
        Long newest = null;
        for (Map.Entry<String, Long> p : paths.entrySet()) {
            String path = p.getKey();
            if (path.equals(file) || (!path.startsWith("/") && file.endsWith("/" + path))) {
                newest = newest == null ? p.getValue() : Math.max(newest, p.getValue());
            }
        }
        return newest;
    }

    private static long millis(String instant) {
        if (instant == null || instant.isBlank()) {
            return 0;
        }
        try {
            return Instant.parse(instant).toEpochMilli();
        } catch (RuntimeException e) {
            return 0;
        }
    }

    private static String tail(String path) {
        String p = path.startsWith("file:") ? path.substring(5) : path;
        int slash = p.lastIndexOf('/');
        return slash < 0 ? p : p.substring(slash + 1);
    }

    private static String shortResource(String resource) {
        return resource.startsWith("file:") ? resource.substring(5) : resource;
    }

    static String minutes(long millis) {
        long m = millis / 60_000;
        if (m < 1) {
            return "under a minute";
        }
        if (m < 120) {
            return m + "m";
        }
        long h = m / 60;
        return h < 48 ? h + "h" : (h / 24) + "d";
    }

    private static String ago(long at, long now) {
        return minutes(Math.max(0, now - at)) + " ago";
    }
}
