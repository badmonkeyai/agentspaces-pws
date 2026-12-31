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
import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.api.space.Template;
import ai.badmonkey.agentspaces.harness.records.Activity;
import ai.badmonkey.agentspaces.harness.records.Bid;
import ai.badmonkey.agentspaces.harness.records.Checkpoint;
import ai.badmonkey.agentspaces.harness.records.Metric;
import ai.badmonkey.agentspaces.harness.records.Note;
import ai.badmonkey.agentspaces.harness.records.Order;
import ai.badmonkey.agentspaces.harness.records.Presence;
import ai.badmonkey.agentspaces.harness.records.Progress;
import ai.badmonkey.agentspaces.harness.records.Reservation;
import ai.badmonkey.agentspaces.harness.records.Response;
import ai.badmonkey.agentspaces.harness.records.Result;
import ai.badmonkey.agentspaces.harness.records.SpaceInfo;
import ai.badmonkey.agentspaces.harness.records.Task;
import ai.badmonkey.agentspaces.space.replicated.ReplicatedSpace;
import ai.badmonkey.agentspaces.space.replicated.TakeClaim;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.time.Instant;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * What every space of a group is doing (the Activity page, the PWS's counterpart of the dev dashboard's
 * Personal Workspaces view): each space with its newest entries, whoever wrote them and whatever their type,
 * and, from the harness's records, the coding sessions, the tasks with their progress and results, the review
 * requests with their verdicts, the reservations, the newest notes, and the live work.
 */
final class ActivityView {

    static final String TASKS = "harness-tasks";
    static final String REVIEWS = "harness-reviews";
    /**
     * The group's inbox: requests to the group, which the harnesses bid on, and their bids
     * (srad/developer-tools/pws-inbox.md; {@code harness-bids} before 2026-12-30).
     */
    static final String INBOX = "inbox";
    /** One answer per request, which the residents write at completion and at the verdict. */
    static final String OUTBOX = "outbox";
    /** The counts every tool posts as {@link Metric} records (srad/harness-task-bidding.md §3.5). */
    static final String METRICS = "metrics";
    static final String RESERVATIONS = "harness-reservations";
    static final String CHECKPOINTS = "harness-checkpoints";
    static final String TEAM = "team-";
    /** The newest entries shown for each space. */
    static final int RECENT = 5;
    static final int TASKS_SHOWN = 60;
    static final int NOTES_SHOWN = 12;
    static final int LIVE_SHOWN = 25;
    private static final int SCAN = 5_000;
    /** The most metrics one read of the metrics space takes in: a month of every agent's counts. */
    private static final int METRICS_SCAN = 50_000;
    /** The fields a value's one-line summary is taken from, in order: the harness's records and most others carry one. */
    private static final List<String> SUMMARY_FIELDS = List.of("title", "name", "summary", "resource", "text", "status",
            "kind", "key");

    private static final ObjectMapper JSON = new ObjectMapper();

    private ActivityView() {
    }

    static ObjectNode of(AgentSpaces.GroupContext context) {
        return of(context, TASKS_SHOWN, LIVE_SHOWN);
    }

    /** The view with up to {@code shown} tasks and requests and {@code liveShown} activity rows (the command center reads all). */
    static ObjectNode of(AgentSpaces.GroupContext context, int shown, int liveShown) {
        long now = System.currentTimeMillis();
        ObjectNode out = JSON.createObjectNode();
        out.put("at", Instant.ofEpochMilli(now).toString());
        Map<String, SpaceInfo> purposes = new HashMap<>();
        if (context.spaceNames().contains(SpaceRegistrar.SPACES)) {
            for (SpaceInfo info : context.space(SpaceRegistrar.SPACES).readAll(Template.of(SpaceInfo.class), SCAN)) {
                purposes.put(info.name(), info);
            }
        }
        out.set("spaces", spaces(context, purposes, now));
        out.set("sessions", sessions(context));
        ArrayNode tasks = out.putArray("tasks");
        for (String name : context.spaceNames()) {
            if (name.equals(TASKS) || name.startsWith(TEAM)) {
                tasks.addAll(tasks(context, name, now));
            }
        }
        List<JsonNode> sorted = new ArrayList<>();
        tasks.forEach(sorted::add);
        sorted.sort(Comparator.comparing((JsonNode t) -> rank(t.path("status").asText()))
                .thenComparing(t -> t.path("at").asText(), Comparator.reverseOrder()));
        tasks.removeAll();
        sorted.stream().limit(shown).forEach(tasks::add);
        out.set("reviews", context.spaceNames().contains(REVIEWS) ? tasks(context, REVIEWS, now) : JSON.createArrayNode());
        out.set("bids", requests(context, now, shown));
        out.set("metrics", context.spaceNames().contains(METRICS) ? metrics(context, now) : JSON.createArrayNode());
        out.set("reservations", reservations(context));
        out.set("notes", notes(context));
        out.set("live", live(context, liveShown));
        ObjectNode counts = out.putObject("counts");
        counts.put("sessions", out.path("sessions").size());
        counts.put("openTasks", count(tasks, "open"));
        counts.put("claimedTasks", count(tasks, "claimed") + count(tasks, "progress"));
        counts.put("openReviews", count(out.path("reviews"), "open") + count(out.path("reviews"), "claimed"));
        counts.put("reservations", out.path("reservations").size());
        return out;
    }

    /** Each space, most recently written first, with its count, its live claims, and its newest entries. */
    private static ArrayNode spaces(AgentSpaces.GroupContext context, Map<String, SpaceInfo> purposes, long now) {
        List<ObjectNode> rows = new ArrayList<>();
        for (String name : context.spaceNames()) {
            Space space = context.space(name);
            List<Space.Entry<Object>> all = new ArrayList<>(space.readAllEntries(Template.of(Object.class), SCAN));
            all.sort(Comparator.comparing((Space.Entry<Object> e) -> e.issued()).reversed());
            ObjectNode row = JSON.createObjectNode();
            row.put("name", name);
            row.put("kind", name.startsWith("harness-") ? "harness" : name.startsWith(TEAM) ? "team" : "shared");
            SpaceInfo info = purposes.get(name);
            if (info != null) {
                row.put("purpose", info.purpose());
            }
            row.put("entries", all.size());
            // What a live claim holds, which readAll leaves out.
            row.put("claimed", space instanceof ReplicatedSpace replicated
                    ? replicated.claimedEntries(Template.of(Object.class), SCAN).size() : 0);
            if (!all.isEmpty()) {
                row.put("latest", at(all.get(0)));
            }
            ArrayNode recent = row.putArray("recent");
            for (Space.Entry<Object> e : all.subList(0, Math.min(RECENT, all.size()))) {
                ObjectNode line = recent.addObject();
                line.put("id", e.entryId().toString());
                line.put("type", e.type());
                JsonNode value = PwsApi.valueOf(e.value());
                line.put("summary", summary(value, e.type()));
                // Live work says what kind it is: a prompt, a turn, a plan, an edit.
                if (value != null && value.path("kind").isTextual() && e.value() instanceof Activity) {
                    line.put("kind", value.path("kind").asText());
                }
                line.put("by", by(e));
                line.put("at", at(e));
            }
            rows.add(row);
        }
        rows.sort(Comparator.comparing((ObjectNode r) -> r.path("latest").asText(""), Comparator.reverseOrder())
                .thenComparing(r -> r.path("name").asText()));
        ArrayNode out = JSON.createArrayNode();
        rows.forEach(out::add);
        return out;
    }

    /** The coding sessions, newest first, each with its latest checkpoint. */
    private static ArrayNode sessions(AgentSpaces.GroupContext context) {
        ArrayNode out = JSON.createArrayNode();
        if (!context.spaceNames().contains(SessionsView.PRESENCE)) {
            return out;
        }
        Map<String, Space.Entry<Checkpoint>> checkpoints = new HashMap<>();
        if (context.spaceNames().contains(CHECKPOINTS)) {
            for (Space.Entry<Checkpoint> e : context.space(CHECKPOINTS).readAllEntries(Template.of(Checkpoint.class), SCAN)) {
                checkpoints.merge(e.value().session(), e, (a, b) -> a.issued().compareTo(b.issued()) >= 0 ? a : b);
            }
        }
        List<Space.Entry<Presence>> present = new ArrayList<>(
                context.space(SessionsView.PRESENCE).readAllEntries(Template.of(Presence.class), SCAN));
        present.sort(Comparator.comparingLong((Space.Entry<Presence> e) -> e.value().since()).reversed());
        for (Space.Entry<Presence> e : present) {
            Presence p = e.value();
            ObjectNode row = out.addObject();
            row.put("session", p.session());
            row.put("harness", p.harness());
            row.put("by", by(e));
            row.put("host", text(p.host()));
            row.put("repo", text(p.repo()).isEmpty() ? text(p.cwd()) : p.repo());
            row.put("since", Instant.ofEpochMilli(p.since()).toString());
            Space.Entry<Checkpoint> checkpoint = checkpoints.get(p.session());
            if (checkpoint != null) {
                row.put("checkpoint", text(checkpoint.value().summary()));
                row.put("checkpointAt", at(checkpoint));
            }
        }
        return out;
    }

    /**
     * The tasks of {@code name}, with their state: open, claimed (a live take), progress (claimed, with a progress
     * report), or the result's status (completed, failed; a review's verdict for a review request).
     */
    private static ArrayNode tasks(AgentSpaces.GroupContext context, String name, long now) {
        Space space = context.space(name);
        ArrayNode out = JSON.createArrayNode();
        Map<String, Space.Entry<Progress>> progress = new HashMap<>();
        for (Space.Entry<Progress> e : space.readAllEntries(Template.of(Progress.class), SCAN)) {
            progress.merge(e.value().task(), e, (a, b) -> a.issued().compareTo(b.issued()) >= 0 ? a : b);
        }
        // The open tasks, then the ones a live claim holds, which readAll leaves out: each with its claim.
        List<Map.Entry<Space.Entry<Task>, Optional<TakeClaim>>> all = new ArrayList<>();
        for (Space.Entry<Task> e : space.readAllEntries(Template.of(Task.class), SCAN)) {
            all.add(Map.entry(e, Optional.empty()));
        }
        if (space instanceof ReplicatedSpace replicated) {
            for (ReplicatedSpace.ClaimedEntry<Task> c : replicated.claimedEntries(Template.of(Task.class), SCAN)) {
                all.add(Map.entry(c.entry(), Optional.of(c.claim())));
            }
        }
        for (Map.Entry<Space.Entry<Task>, Optional<TakeClaim>> held : all) {
            Space.Entry<Task> e = held.getKey();
            Task t = e.value();
            ObjectNode row = out.addObject();
            row.put("space", name);
            row.put("id", e.entryId().toString());
            row.put("title", t.title());
            row.put("repo", text(t.repo()));
            row.put("by", by(e));
            row.put("at", at(e));
            String asked = e.tags() == null ? null : e.tags().get("review.harness");
            if (asked != null) {
                row.put("requestedBy", asked);
            }
            Optional<String> holder = held.getValue().map(c -> String.valueOf(c.holder()));
            row.put("status", holder.isPresent() ? "claimed" : "open");
            holder.ifPresent(h -> row.put("claimedBy", local(h)));
            held.getValue().ifPresent(c -> row.put("claimExpires", Instant.ofEpochMilli(c.expiresAtMillis()).toString()));
            Space.Entry<Progress> p = progress.get(e.entryId().toString());
            if (p != null && holder.isPresent()) {
                row.put("status", "progress");
                row.put("percent", p.value().percent());
                row.put("note", text(p.value().note()));
                row.put("progressAt", at(p));
            }
        }
        for (Space.Entry<Result> e : space.readAllEntries(Template.of(Result.class), SCAN)) {
            Result r = e.value();
            ObjectNode row = out.addObject();
            row.put("space", name);
            row.put("id", r.task());
            row.put("title", text(r.summary()));
            row.put("by", by(e));
            row.put("at", at(e));
            row.put("status", r.review() != null && !r.review().isBlank() ? r.review() : text(r.status()));
        }
        return out;
    }

    /**
     * The biddable tasks (srad/harness-task-bidding.md §3.6), newest first: each with its window, its bids, the
     * winner once a bid holds it, and its state: bidding, awarding, awarded, completed unverified, verified, changes
     * asked, rejected, or failed. A verdict names the task its review was for in its {@code review.task} tag.
     */
    static ArrayNode requests(AgentSpaces.GroupContext context, long now) {
        return requests(context, now, TASKS_SHOWN);
    }

    static ArrayNode requests(AgentSpaces.GroupContext context, long now, int shown) {
        if (!context.spaceNames().contains(INBOX)) {
            return JSON.createArrayNode();
        }
        Space space = context.space(INBOX);
        Map<String, Space.Entry<Response>> answers = new HashMap<>();
        if (context.spaceNames().contains(OUTBOX)) {
            for (Space.Entry<Response> e : context.space(OUTBOX).readAllEntries(Template.of(Response.class), SCAN)) {
                answers.merge(e.value().request(), e, (a, b) -> b.issued().compareTo(a.issued()) > 0 ? b : a);
            }
        }
        Map<String, List<Bid>> byKey = new HashMap<>();
        for (Space.Entry<Bid> e : space.readAllEntries(Template.of(Bid.class), SCAN)) {
            byKey.computeIfAbsent(e.value().task(), k -> new ArrayList<>()).add(e.value());
        }
        Map<String, String> verdicts = new HashMap<>();
        Map<String, ai.badmonkey.agentspaces.common.hlc.HlcTimestamp> verdictAt = new HashMap<>();
        if (context.spaceNames().contains(REVIEWS)) {
            for (Space.Entry<Result> e : context.space(REVIEWS).readAllEntries(Template.of(Result.class), SCAN)) {
                String task = e.tags() == null ? null : e.tags().get("review.task");
                if (task != null && e.value().review() != null
                        && (verdictAt.get(task) == null || e.issued().compareTo(verdictAt.get(task)) > 0)) {
                    verdicts.put(task, e.value().review());
                    verdictAt.put(task, e.issued());
                }
            }
        }
        List<ObjectNode> rows = new ArrayList<>();
        List<Map.Entry<Space.Entry<Task>, Optional<TakeClaim>>> all = new ArrayList<>();
        for (Space.Entry<Task> e : space.readAllEntries(Template.of(Task.class), SCAN)) {
            all.add(Map.entry(e, Optional.empty()));
        }
        if (space instanceof ReplicatedSpace replicated) {
            for (ReplicatedSpace.ClaimedEntry<Task> c : replicated.claimedEntries(Template.of(Task.class), SCAN)) {
                all.add(Map.entry(c.entry(), Optional.of(c.claim())));
            }
        }
        for (Map.Entry<Space.Entry<Task>, Optional<TakeClaim>> held : all) {
            Space.Entry<Task> e = held.getKey();
            Map<String, String> tags = e.tags() == null ? Map.of() : e.tags();
            long closes = parse(tags.get("bids.closes"));
            ObjectNode row = JSON.createObjectNode();
            row.put("id", e.entryId().toString());
            row.put("title", e.value().title());
            row.put("repo", text(e.value().repo()));
            row.put("by", by(e));
            row.put("at", at(e));
            row.put("closes", Instant.ofEpochMilli(closes).toString());
            row.put("round", tags.getOrDefault("bids.round", "1"));
            row.put("kind", tags.getOrDefault("request.kind", ""));
            row.put("from", tags.getOrDefault("request.from", ""));
            row.put("brief", text(e.value().brief()));
            row.put("acceptance", text(e.value().acceptance()));
            row.put("reopens", tags.getOrDefault("request.reopens", ""));
            held.getValue().ifPresentOrElse(c -> {
                row.put("state", "awarded");
                row.put("winner", local(String.valueOf(c.holder())));
                row.put("winningBid", c.bid());
            }, () -> row.put("state", now < closes ? "bidding" : "awarding"));
            ArrayNode bids = row.putArray("bids");
            for (Bid b : byKey.getOrDefault(tags.getOrDefault("task.key", ""), List.of())) {
                ObjectNode line = bids.addObject();
                line.put("harness", text(b.harness()));
                line.put("estimate", b.estimate());
                line.put("confidence", b.confidence());
                line.put("approach", text(b.approach()));
                line.put("score", b.score());
            }
            rows.add(row);
        }
        for (Space.Entry<Result> e : space.readAllEntries(Template.of(Result.class), SCAN)) {
            Result r = e.value();
            Map<String, String> tags = e.tags() == null ? Map.of() : e.tags();
            ObjectNode row = JSON.createObjectNode();
            row.put("id", r.task());
            row.put("title", tags.getOrDefault("task.title", text(r.summary())));
            row.put("summary", text(r.summary()));
            row.put("kind", tags.getOrDefault("request.kind", ""));
            row.put("from", tags.getOrDefault("request.from", ""));
            row.put("by", by(e));
            row.put("at", at(e));
            String verdict = verdicts.get(r.task());
            row.put("state", Result.FAILED.equals(r.status()) ? "failed"
                    : "approve".equals(verdict) ? "verified"
                    : "changes".equals(verdict) ? "changes asked"
                    : "reject".equals(verdict) ? "rejected"
                    : "completed, unverified");
            row.put("winner", by(e));
            Space.Entry<Response> answer = answers.remove(r.task());
            if (answer != null) {
                answered(row, answer);
            }
            ArrayNode bids = row.putArray("bids");
            for (Bid b : byKey.getOrDefault(tags.getOrDefault("task.key", ""), List.of())) {
                ObjectNode line = bids.addObject();
                line.put("harness", text(b.harness()));
                line.put("estimate", b.estimate());
                line.put("confidence", b.confidence());
                line.put("approach", text(b.approach()));
                line.put("score", b.score());
            }
            rows.add(row);
        }
        // An answer outlives its request's result in the inbox (30 days to 3): it stands alone.
        for (Space.Entry<Response> answer : answers.values()) {
            ObjectNode row = JSON.createObjectNode();
            row.put("id", answer.value().request());
            row.put("title", answer.value().title());
            row.put("at", at(answer));
            row.putArray("bids");
            answered(row, answer);
            rows.add(row);
        }
        // The owner's orders no resident has finished carrying out (srad/developer-tools/pws-inbox.md §3.8): a row
        // with one waiting offers no other action.
        Map<String, List<Space.Entry<Order>>> orders = new HashMap<>();
        for (Space.Entry<Order> o : space.readAllEntries(Template.of(Order.class), SCAN)) {
            orders.computeIfAbsent(o.value().request(), k -> new ArrayList<>()).add(o);
        }
        if (space instanceof ReplicatedSpace replicated) {
            for (ReplicatedSpace.ClaimedEntry<Order> c : replicated.claimedEntries(Template.of(Order.class), SCAN)) {
                orders.computeIfAbsent(c.entry().value().request(), k -> new ArrayList<>()).add(c.entry());
            }
        }
        for (ObjectNode row : rows) {
            ArrayNode waiting = row.putArray("orders");
            for (Space.Entry<Order> o : orders.getOrDefault(row.path("id").asText(), List.of())) {
                ObjectNode line = waiting.addObject();
                line.put("id", o.entryId().toString());
                line.put("action", o.value().action());
                line.put("from", o.value().from());
                line.put("reason", text(o.value().reason()));
                line.put("minutes", o.value().minutes());
                line.put("at", at(o));
            }
            ArrayNode actions = row.putArray("actions");
            if (waiting.isEmpty()) {
                actions(row.path("state").asText()).forEach(actions::add);
            }
        }
        rows.sort(Comparator.comparing((ObjectNode r) -> r.path("at").asText()).reversed());
        ArrayNode out = JSON.createArrayNode();
        rows.stream().limit(shown).forEach(out::add);
        return out;
    }

    /** The owner's actions a request in {@code state} allows (srad/developer-tools/pws-inbox.md §3.8). */
    static List<String> actions(String state) {
        return switch (state) {
            case "bidding", "awarding" -> List.of(Order.EXTEND, Order.CANCEL);
            case "awarded" -> List.of(Order.RELEASE, Order.CANCEL);
            case "completed, unverified" -> List.of(Order.ACCEPT, Order.REJECT);
            case "changes asked" -> List.of(Order.ACCEPT, Order.REJECT, Order.REOPEN);
            case "rejected" -> List.of(Order.ACCEPT, Order.REOPEN);
            case "verified" -> List.of(Order.REJECT, Order.REOPEN);
            case "failed", "cancelled" -> List.of(Order.REOPEN);
            default -> List.of();
        };
    }

    /** A request's row with its answer from the outbox, whose state the answer's resident set last. */
    private static void answered(ObjectNode row, Space.Entry<Response> e) {
        Response a = e.value();
        row.put("state", switch (a.state()) {
            case Response.VERIFIED -> "verified";
            case Response.CHANGES -> "changes asked";
            case Response.REJECTED -> "rejected";
            case Response.FAILED -> "failed";
            case Response.CANCELLED -> "cancelled";
            default -> "completed, unverified";
        });
        row.put("winner", a.by());
        row.put("summary", text(a.answer()));
        ObjectNode answer = row.putObject("answer");
        answer.put("text", text(a.answer()));
        a.artifacts().forEach(answer.putArray("artifacts")::add);
        a.commits().forEach(answer.putArray("commits")::add);
        answer.put("by", a.by());
        answer.put("harness", text(a.harness()));
        answer.put("reviewer", text(a.reviewer()));
        answer.put("verdict", text(a.verdict()));
        answer.put("order", text(a.order()));
        if (a.order() != null) {
            answer.put("decidedBy", text(a.reviewer()));
        }
        answer.put("at", at(e));
    }

    /**
     * The metrics space's counts (srad/harness-task-bidding.md §3.5), one row per source and name, sorted by both:
     * today's count and the last seven days', each day's newest entry. Days are UTC, as the posters write them.
     */
    static ArrayNode metrics(AgentSpaces.GroupContext context, long now) {
        long day = Math.floorDiv(now, 86_400_000L);
        String today = Instant.ofEpochMilli(day * 86_400_000L).toString().substring(0, 10);
        String weekStart = Instant.ofEpochMilli((day - 6) * 86_400_000L).toString().substring(0, 10);
        Map<List<String>, Space.Entry<Metric>> newest = new HashMap<>();
        for (Space.Entry<Metric> e : context.space(METRICS).readAllEntries(Template.of(Metric.class), METRICS_SCAN)) {
            Metric m = e.value();
            if (m.day().compareTo(weekStart) < 0) {
                continue;
            }
            newest.merge(List.of(m.source(), m.name(), m.day()), e,
                    (a, b) -> b.issued().compareTo(a.issued()) > 0 ? b : a);
        }
        Map<List<String>, ObjectNode> rows = new java.util.TreeMap<>(
                Comparator.comparing((List<String> k) -> k.get(0)).thenComparing(k -> k.get(1)));
        for (Space.Entry<Metric> e : newest.values()) {
            Metric m = e.value();
            ObjectNode row = rows.computeIfAbsent(List.of(m.source(), m.name()), k -> {
                ObjectNode r = JSON.createObjectNode();
                r.put("source", m.source());
                r.put("name", m.name());
                r.put("today", 0L);
                r.put("week", 0L);
                r.put("at", "");
                return r;
            });
            row.put("unit", text(m.unit()));
            if (m.day().equals(today)) {
                row.put("today", row.path("today").asLong() + m.value());
            }
            row.put("week", row.path("week").asLong() + m.value());
            if (at(e).compareTo(row.path("at").asText()) > 0) {
                row.put("at", at(e));
            }
        }
        ArrayNode out = JSON.createArrayNode();
        rows.values().forEach(out::add);
        return out;
    }

    private static long parse(String millis) {
        try {
            return millis == null ? 0 : Long.parseLong(millis);
        } catch (NumberFormatException e) {
            return 0;
        }
    }

    private static ArrayNode reservations(AgentSpaces.GroupContext context) {
        ArrayNode out = JSON.createArrayNode();
        if (!context.spaceNames().contains(RESERVATIONS)) {
            return out;
        }
        for (Space.Entry<Reservation> e : context.space(RESERVATIONS).readAllEntries(Template.of(Reservation.class), SCAN)) {
            ObjectNode row = out.addObject();
            row.put("id", e.entryId().toString());
            row.put("resource", e.value().resource());
            row.put("purpose", text(e.value().purpose()));
            row.put("by", by(e));
            row.put("at", at(e));
            if (e.lease() != null) {
                row.put("expires", Instant.ofEpochMilli(e.lease().expiresAtMillis()).toString());
            }
        }
        return out;
    }

    private static ArrayNode notes(AgentSpaces.GroupContext context) {
        ArrayNode out = JSON.createArrayNode();
        if (!context.spaceNames().contains(SessionsView.NOTES)) {
            return out;
        }
        List<Space.Entry<Note>> all = new ArrayList<>(
                context.space(SessionsView.NOTES).readAllEntries(Template.of(Note.class), SCAN));
        all.sort(Comparator.comparing((Space.Entry<Note> e) -> e.issued()).reversed());
        for (Space.Entry<Note> e : all.subList(0, Math.min(NOTES_SHOWN, all.size()))) {
            ObjectNode row = out.addObject();
            row.put("title", e.value().title());
            row.put("text", text(e.value().text()));
            row.put("repo", text(e.value().repo()));
            row.put("by", by(e));
            row.put("at", at(e));
            ArrayNode tags = row.putArray("tags");
            e.value().tags().forEach(tags::add);
        }
        return out;
    }

    private static ArrayNode live(AgentSpaces.GroupContext context, int shown) {
        ArrayNode out = JSON.createArrayNode();
        if (!context.spaceNames().contains(SessionsView.LIVE)) {
            return out;
        }
        List<Space.Entry<Activity>> all = new ArrayList<>(
                context.space(SessionsView.LIVE).readAllEntries(Template.of(Activity.class), SCAN));
        all.sort(Comparator.comparingLong((Space.Entry<Activity> e) -> e.value().at()).reversed());
        for (Space.Entry<Activity> e : all.subList(0, Math.min(shown, all.size()))) {
            Activity a = e.value();
            ObjectNode row = out.addObject();
            row.put("session", a.session());
            row.put("harness", a.harness());
            row.put("kind", a.kind());
            row.put("text", text(a.text()));
            ArrayNode steps = row.putArray("steps");
            a.steps().forEach(steps::add);
            ArrayNode paths = row.putArray("paths");
            a.paths().forEach(paths::add);
            row.put("at", Instant.ofEpochMilli(a.at()).toString());
        }
        return out;
    }

    /** A value's one line: the first of its title, name, summary, resource, text, status, kind, key; else its type. */
    static String summary(JsonNode value, String type) {
        if (value != null && value.isObject()) {
            for (String field : SUMMARY_FIELDS) {
                JsonNode v = value.get(field);
                if (v != null && v.isTextual() && !v.asText().isBlank()) {
                    String line = v.asText().strip().replaceAll("\\s+", " ");
                    return line.length() > 160 ? line.substring(0, 157) + "..." : line;
                }
            }
        } else if (value != null && value.isTextual() && !value.asText().isBlank()) {
            String line = value.asText().strip();
            return line.length() > 160 ? line.substring(0, 157) + "..." : line;
        }
        return type == null ? "" : type;
    }

    private static int count(JsonNode rows, String status) {
        int n = 0;
        for (JsonNode row : rows) {
            if (status.equals(row.path("status").asText())) {
                n++;
            }
        }
        return n;
    }

    /** Open and claimed work first, then the finished. */
    private static int rank(String status) {
        return switch (status) {
            case "progress", "claimed" -> 0;
            case "open" -> 1;
            default -> 2;
        };
    }

    /** The writer's agent, by its local name (the part after the peer id), or the peer when it wrote itself. */
    private static String by(Space.Entry<?> e) {
        return e.issuer() == null ? "" : local(e.issuer().toString());
    }

    private static String local(String agentId) {
        int slash = agentId.indexOf('/');
        return slash < 0 ? agentId : agentId.substring(slash + 1);
    }

    private static String at(Space.Entry<?> e) {
        return e.issued() == null ? "" : Instant.ofEpochMilli(e.issued().physical()).toString();
    }

    private static String text(String value) {
        return value == null ? "" : value;
    }
}
