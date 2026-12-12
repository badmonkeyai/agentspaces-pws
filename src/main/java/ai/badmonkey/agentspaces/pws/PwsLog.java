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
import ai.badmonkey.agentspaces.agent.content.Manifest;
import ai.badmonkey.agentspaces.api.ad.AgentCard;
import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.api.space.Template;
import ai.badmonkey.agentspaces.content.Content;
import ai.badmonkey.agentspaces.harness.records.Redaction;
import ai.badmonkey.agentspaces.peering.membership.GroupMembership;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import org.springframework.context.SmartLifecycle;

import java.io.BufferedWriter;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.time.Duration;
import java.time.Instant;
import java.time.InstantSource;
import java.time.LocalDate;
import java.time.ZoneOffset;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.stream.Stream;

/**
 * The PWS's log (agentspaces-pws.md section 3.4, PWS-L-01 to PWS-L-04): one JSON object per line in
 * {@code log/YYYY-MM-DD.jsonl} (UTC days). {@link #capture()} compares what the PWS sees with what it
 * saw last time (members, agent cards, entries, files) and writes one line per change. A line names
 * types, spaces, peers, and agents, and never an entry's value, a file's content, a key, or a token.
 */
final class PwsLog implements SmartLifecycle {

    private static final Redaction REDACTION = new Redaction(java.util.List.of());

    private static final System.Logger LOG = System.getLogger(PwsLog.class.getName());
    private static final ObjectMapper JSON = new ObjectMapper();
    private static final int ENTRY_SCAN = 10_000;

    private final Path dir;
    private final AgentSpaces fleet;
    private final InstantSource clock;
    private final Duration retention;
    private final Duration every;

    private final Map<String, Set<String>> members = new HashMap<>();
    private final Map<String, Set<String>> cards = new HashMap<>();
    private final Map<String, Set<String>> entries = new HashMap<>();
    private final Map<String, Set<String>> files = new HashMap<>();
    private final Map<String, Set<String>> shared = new HashMap<>();
    private final java.util.function.Function<String, java.util.Optional<ai.badmonkey.agentspaces.pdt.Pdt>> pdts;
    private boolean primed;
    private LocalDate pruned;
    private volatile ScheduledExecutorService ticker;
    private final PwsEvents events;

    PwsLog(Path dir, AgentSpaces fleet, InstantSource clock, Duration retention, Duration every,
           java.util.function.Function<String, java.util.Optional<ai.badmonkey.agentspaces.pdt.Pdt>> pdts,
           PwsEvents events) {
        this.pdts = pdts;
        this.events = events;
        this.dir = dir;
        this.fleet = fleet;
        this.clock = clock;
        this.retention = retention;
        this.every = every;
    }

    @Override
    public void start() {
        OwnerFiles.directory(dir);
        prune();
        write("pws.started", null, null, "the PWS started (" + Version.current() + ")", Map.of());
        capture();
        if (!every.isZero()) {
            ticker = Executors.newSingleThreadScheduledExecutor(Thread.ofPlatform().daemon().name("pws-log")
                    .factory());
            ticker.scheduleWithFixedDelay(this::captureQuietly, every.toMillis(), every.toMillis(),
                    TimeUnit.MILLISECONDS);
        }
    }

    @Override
    public void stop() {
        if (ticker != null) {
            ticker.shutdownNow();
            ticker = null;
        }
        write("pws.stopped", null, null, "the PWS stopped", Map.of());
    }

    @Override
    public boolean isRunning() {
        return ticker != null || every.isZero() && primed;
    }

    @Override
    public int getPhase() {
        return Integer.MAX_VALUE - 1024;
    }

    private void captureQuietly() {
        try {
            capture();
        } catch (RuntimeException e) {
            LOG.log(System.Logger.Level.WARNING, "log capture failed", e);
        }
    }

    /** Writes one line per change since the last capture; the first capture only records the baseline. */
    synchronized void capture() {
        if (!clock.instant().atZone(ZoneOffset.UTC).toLocalDate().equals(pruned)) {
            prune();
        }
        for (String group : fleet.groupNames()) {
            var context = fleet.group(group);
            String id = "aspace://" + context.id().value();
            diff(members, id, memberIds(context), "member.joined", "member.left", id, "member");
            diff(cards, id, cardIds(context), "card.appeared", "card.lapsed", id, "agent card");
            for (String space : context.spaceNames()) {
                diff(entries, id + "/" + space, entryKeys(context.space(space)), "entry.written", "entry.gone",
                        id, "entry in " + space);
            }
            diff(files, id, fileKeys(context), "file.published", "file.gone", id, "file");
            sharedKeys(group).ifPresent(keys -> diff(shared, id, keys, "file.shared", "file.unshared", id,
                    "shared file"));
        }
        primed = true;
    }

    private void diff(Map<String, Set<String>> seen, String key, Set<String> now, String added, String removed,
                      String group, String what) {
        Set<String> before = seen.put(key, now);
        if (!primed || before == null) {
            return;
        }
        for (String item : now) {
            if (!before.contains(item)) {
                write(added, group, actorOf(item), what + " " + labelOf(item), detailOf(item));
            }
        }
        for (String item : before) {
            if (!now.contains(item)) {
                write(removed, group, actorOf(item), what + " " + labelOf(item), detailOf(item));
            }
        }
    }

    // Items are "label|actor|k=v;k=v" so a diff of strings carries what the line needs.
    private static String item(String label, String actor, Map<String, String> detail) {
        StringBuilder out = new StringBuilder(label).append('|').append(actor == null ? "" : actor).append('|');
        detail.forEach((k, v) -> out.append(k).append('=').append(v).append(';'));
        return out.toString();
    }

    private static String labelOf(String item) {
        return item.substring(0, item.indexOf('|'));
    }

    private static String actorOf(String item) {
        String rest = item.substring(item.indexOf('|') + 1);
        String actor = rest.substring(0, rest.indexOf('|'));
        return actor.isEmpty() ? null : actor;
    }

    private static Map<String, String> detailOf(String item) {
        String rest = item.substring(item.indexOf('|') + 1);
        rest = rest.substring(rest.indexOf('|') + 1);
        Map<String, String> detail = new java.util.LinkedHashMap<>();
        for (String pair : rest.split(";")) {
            int eq = pair.indexOf('=');
            if (eq > 0) {
                detail.put(pair.substring(0, eq), pair.substring(eq + 1));
            }
        }
        return detail;
    }

    private static Set<String> memberIds(AgentSpaces.GroupContext context) {
        Set<String> ids = new HashSet<>();
        for (GroupMembership.Member member : context.runtime().membership().allMembers()) {
            ids.add(item(member.id().value(), member.id().value(), Map.of()));
        }
        return ids;
    }

    private static Set<String> cardIds(AgentSpaces.GroupContext context) {
        Set<String> ids = new HashSet<>();
        for (AgentCard card : context.discovery().find(AgentCard.class, c -> true)) {
            String agent = card.agent() == null ? card.id() : card.agent().toString();
            ids.add(item(agent, card.issuer() == null ? null : card.issuer().value(), Map.of()));
        }
        return ids;
    }

    private static Set<String> entryKeys(Space space) {
        Set<String> keys = new HashSet<>();
        for (Space.Entry<Object> entry : space.readAllEntries(Template.of(Object.class), ENTRY_SCAN)) {
            keys.add(item(entry.entryId().toString(), entry.issuer() == null ? null : entry.issuer().toString(),
                    Map.of("type", entry.type())));
        }
        return keys;
    }

    private static Set<String> fileKeys(AgentSpaces.GroupContext context) {
        Set<String> keys = new HashSet<>();
        context.provider(Content.TYPE).filter(Content.class::isInstance).map(Content.class::cast)
                .ifPresent(content -> {
                    for (Manifest manifest : content.list(1_000)) {
                        keys.add(item(manifest.name() == null ? manifest.root() : manifest.name(),
                                manifest.origin() == null ? null : manifest.origin().value(),
                                Map.of("root", manifest.root(), "bytes", String.valueOf(manifest.size()))));
                    }
                });
        return keys;
    }

    /** The file-share map's keys, or empty while the map cannot load (the last view stays). */
    private java.util.Optional<Set<String>> sharedKeys(String group) {
        return pdts.apply(group).flatMap(pdt -> {
            try {
                Set<String> keys = new HashSet<>();
                for (FileShare.Shared file : FileShare.list(pdt)) {
                    keys.add(item(file.key(), null, Map.of("root", file.root(), "bytes", String.valueOf(file.size()))));
                }
                return java.util.Optional.of(keys);
            } catch (RuntimeException e) {
                return java.util.Optional.empty();
            }
        });
    }

    /** Appends one line. */
    synchronized void write(String kind, String group, String actor, String summary, Map<String, String> detail) {
        Instant now = clock.instant();
        ObjectNode line = JSON.createObjectNode();
        line.put("t", now.toString());
        line.put("kind", kind);
        if (group != null) {
            line.put("group", group);
        }
        if (actor != null) {
            line.put("actor", actor);
        }
        // Text from peers and requests reaches the log (names, labels, keys, errors): secrets are redacted
        // first, by the same rules the harness applies before anything is shared (PWS-L-02).
        line.put("summary", REDACTION.redact(summary).text());
        detail.forEach((k, v) -> line.put(k, REDACTION.redact(v).text()));
        Path file = dir.resolve(now.atZone(ZoneOffset.UTC).toLocalDate() + ".jsonl");
        try (BufferedWriter out = Files.newBufferedWriter(file, StandardCharsets.UTF_8, StandardOpenOption.CREATE,
                StandardOpenOption.APPEND)) {
            out.write(JSON.writeValueAsString(line));
            out.write('\n');
        } catch (IOException e) {
            throw new UncheckedIOException("cannot append to " + file, e);
        }
        if (events != null) {
            events.publish(kind);
        }
    }

    /**
     * The lines of one UTC day, newest first, filtered.
     *
     * @param day   the day, or null for today
     * @param kind  a kind prefix, or null
     * @param group a group id, or null
     * @param text  text the line must contain (case-insensitive), or null
     * @param limit the most lines
     */
    List<JsonNode> query(LocalDate day, String kind, String group, String text, int limit) {
        return query(day, kind, group, null, text, limit);
    }

    /**
     * The lines of one UTC day, newest first, filtered, with an actor filter (PWS-L-03): a peer id
     * matches its own lines and its agents' ({@code <peer>/<agent>}).
     */
    List<JsonNode> query(LocalDate day, String kind, String group, String actor, String text, int limit) {
        LocalDate date = day == null ? clock.instant().atZone(ZoneOffset.UTC).toLocalDate() : day;
        Path file = dir.resolve(date + ".jsonl");
        if (!Files.exists(file)) {
            return List.of();
        }
        List<String> lines;
        try {
            lines = Files.readAllLines(file, StandardCharsets.UTF_8);
        } catch (IOException e) {
            throw new UncheckedIOException("cannot read " + file, e);
        }
        String needle = text == null || text.isBlank() ? null : text.toLowerCase(Locale.ROOT);
        List<JsonNode> out = new ArrayList<>();
        for (int i = lines.size() - 1; i >= 0 && out.size() < limit; i--) {
            String raw = lines.get(i);
            if (needle != null && !raw.toLowerCase(Locale.ROOT).contains(needle)) {
                continue;
            }
            JsonNode node;
            try {
                node = JSON.readTree(raw);
            } catch (IOException e) {
                continue; // a line a crash cut short (PWS-Q-REL-03)
            }
            if (kind != null && !kind.isBlank() && !node.path("kind").asText().startsWith(kind)) {
                continue;
            }
            if (group != null && !group.isBlank() && !node.path("group").asText().equals(group)) {
                continue;
            }
            if (actor != null && !actor.isBlank() && !actorMatches(node.path("actor").asText(), actor.strip())) {
                continue;
            }
            out.add(node);
        }
        return out;
    }

    private static boolean actorMatches(String lineActor, String wanted) {
        return lineActor.equals(wanted) || lineActor.startsWith(wanted + "/");
    }

    /** The days that have a log file, newest first. */
    List<String> days() {
        if (!Files.isDirectory(dir)) {
            return List.of();
        }
        try (Stream<Path> files = Files.list(dir)) {
            return files.map(f -> f.getFileName().toString()).filter(f -> f.endsWith(".jsonl"))
                    .map(f -> f.substring(0, f.length() - 6)).sorted(java.util.Comparator.reverseOrder()).toList();
        } catch (IOException e) {
            throw new UncheckedIOException("cannot list " + dir, e);
        }
    }

    /** Deletes the days older than the retention (PWS-L-04). */
    synchronized void prune() {
        LocalDate today = clock.instant().atZone(ZoneOffset.UTC).toLocalDate();
        LocalDate oldest = clock.instant().minus(retention).atZone(ZoneOffset.UTC).toLocalDate();
        for (String day : days()) {
            try {
                if (LocalDate.parse(day).isBefore(oldest)) {
                    Files.deleteIfExists(dir.resolve(day + ".jsonl"));
                }
            } catch (java.time.format.DateTimeParseException | IOException e) {
                // not a log file of ours
            }
        }
        pruned = today;
    }
}
