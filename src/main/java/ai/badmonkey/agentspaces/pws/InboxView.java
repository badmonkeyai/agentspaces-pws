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
import ai.badmonkey.agentspaces.api.space.EntryHandle;
import ai.badmonkey.agentspaces.api.space.Lease;
import ai.badmonkey.agentspaces.harness.records.Order;
import ai.badmonkey.agentspaces.harness.records.Task;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.time.Duration;
import java.time.Instant;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/**
 * The group's inbox on the PWS (srad/developer-tools/pws-inbox.md §3.2, §3.7): the requests with their bids, winner
 * and answer, and issuing a request from the Inbox page. The PWS writes a request as itself, as the resident's
 * {@code task_publish} with bidding does, so the harnesses' residents bid on it and award it the same way.
 */
final class InboxView {

    private static final ObjectMapper JSON = new ObjectMapper();
    /** The tags a request carries (the resident's bids.rs and coord.rs name them the same). */
    static final String KEY = "task.key";
    static final String CLOSES = "bids.closes";
    static final String ROUND = "bids.round";
    static final String KIND = "request.kind";
    static final String FROM = "request.from";
    static final String ORIGIN = "request.origin";
    static final Set<String> KINDS = Set.of("answer", "change");
    static final Duration DEFAULT_WINDOW = Duration.ofMinutes(10);
    static final Duration MIN_WINDOW = Duration.ofMinutes(1);
    static final Duration MAX_WINDOW = Duration.ofMinutes(60);
    /** How long a request waits in the inbox, as a published task does. */
    static final Duration TTL = Duration.ofDays(7);

    private InboxView() {
    }

    /** The requests, newest first, each with its bids, winner and answer. */
    static ObjectNode of(AgentSpaces.GroupContext context) {
        ObjectNode out = JSON.createObjectNode();
        out.set("requests", ActivityView.requests(context, System.currentTimeMillis()));
        return out;
    }

    /**
     * Issues a request: a {@code Task} in the inbox with acceptance criteria, open to bids for its window.
     *
     * @param body   {@code title}, {@code brief}, {@code acceptance}, and optionally {@code kind}, {@code repo},
     *               {@code from}, {@code windowMinutes}, {@code inputs}
     * @param origin this PWS's peer id, which workers check (D5)
     */
    static ObjectNode issue(AgentSpaces.GroupContext context, JsonNode body, String origin) {
        if (!context.spaceNames().contains(ActivityView.INBOX)) {
            throw new IllegalArgumentException("this group has no inbox space");
        }
        String title = required(body, "title");
        String acceptance = required(body, "acceptance");
        String brief = body.path("brief").asText("").isBlank() ? title : body.path("brief").asText();
        String repo = blankToNull(body.path("repo").asText(""));
        String kind = body.path("kind").asText("").isBlank() ? (repo == null ? "answer" : "change") : body.path("kind").asText();
        if (!KINDS.contains(kind)) {
            throw new IllegalArgumentException("kind is answer or change, not " + kind);
        }
        String from = body.path("from").asText("").isBlank() ? "the PWS" : body.path("from").asText().strip();
        if (from.length() > 200 || from.chars().anyMatch(Character::isISOControl)) {
            throw new IllegalArgumentException("from is one line of at most 200 characters");
        }
        Duration window = body.has("windowMinutes") ? Duration.ofMinutes(body.path("windowMinutes").asLong()) : DEFAULT_WINDOW;
        if (window.compareTo(MIN_WINDOW) < 0 || window.compareTo(MAX_WINDOW) > 0) {
            throw new IllegalArgumentException("the bidding window is 1 to 60 minutes");
        }
        List<String> inputs = new java.util.ArrayList<>();
        body.path("inputs").forEach(i -> inputs.add(i.asText()));
        long closes = System.currentTimeMillis() + window.toMillis();
        String key = UUID.randomUUID().toString();
        Task task = new Task(title, brief, List.of("implement"), null, repo, null, acceptance, inputs, null);
        EntryHandle written = context.space(ActivityView.INBOX).write(task, Lease.of(TTL), Map.of(KEY, key,
                CLOSES, Long.toString(closes), ROUND, "1", KIND, kind, FROM, from, ORIGIN, origin));
        ObjectNode out = JSON.createObjectNode();
        out.put("id", written.entryId().toString());
        out.put("key", key);
        out.put("title", title);
        out.put("kind", kind);
        out.put("from", from);
        out.put("closes", Instant.ofEpochMilli(closes).toString());
        return out;
    }

    /** How long an order waits for a resident to carry it out. */
    static final Duration ORDER_TTL = Duration.ofDays(1);

    /**
     * Writes an owner's {@link Order} on request {@code id} (srad/developer-tools/pws-inbox.md §3.8), which a resident
     * carries out. Refuses an action the request's state does not allow, and a second order while one waits.
     *
     * @param body optionally {@code reason}, {@code minutes} (extend and reopen, 1 to 60) and {@code from}
     * @throws IllegalArgumentException for an unknown request or a bad field (400)
     * @throws IllegalStateException    for an action the state does not allow, or an order that already waits (409)
     */
    static ObjectNode order(AgentSpaces.GroupContext context, String id, String action, JsonNode body) {
        if (!context.spaceNames().contains(ActivityView.INBOX)) {
            throw new IllegalArgumentException("this group has no inbox space");
        }
        if (!Order.REQUEST_ACTIONS.contains(action)) {
            throw new IllegalArgumentException("action is cancel, extend, release, reopen, accept or reject, not " + action);
        }
        ObjectNode row = null;
        for (JsonNode r : ActivityView.requests(context, System.currentTimeMillis())) {
            if (r.path("id").asText().equals(id)) {
                row = (ObjectNode) r;
                break;
            }
        }
        if (row == null) {
            throw new IllegalArgumentException("no request " + id + " in the inbox");
        }
        if (!row.path("orders").isEmpty()) {
            throw new IllegalStateException("an order on request " + id + " already waits for a resident");
        }
        String state = row.path("state").asText();
        List<String> allowed = ActivityView.actions(state);
        if (!allowed.contains(action)) {
            throw new IllegalStateException("a request that is " + state + " allows "
                    + (allowed.isEmpty() ? "no action" : String.join(", ", allowed)) + ", not " + action);
        }
        String from = body.path("from").asText("").isBlank() ? "the PWS" : body.path("from").asText().strip();
        if (from.length() > 200 || from.chars().anyMatch(Character::isISOControl)) {
            throw new IllegalArgumentException("from is one line of at most 200 characters");
        }
        int minutes = body.path("minutes").asInt(0);
        Order order = new Order(id, action, from, blankToNull(body.path("reason").asText("")), minutes);
        EntryHandle written = context.space(ActivityView.INBOX).write(order, Lease.of(ORDER_TTL), Map.of());
        ObjectNode out = JSON.createObjectNode();
        out.put("order", written.entryId().toString());
        out.put("request", id);
        out.put("action", action);
        out.put("state", state);
        return out;
    }

    private static String required(JsonNode body, String field) {
        String v = body.path(field).asText("");
        if (v.isBlank()) {
            throw new IllegalArgumentException(field + " is required");
        }
        return v.strip();
    }

    private static String blankToNull(String v) {
        return v == null || v.isBlank() ? null : v.strip();
    }
}
