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
import ai.badmonkey.agentspaces.harness.records.Note;
import ai.badmonkey.agentspaces.harness.records.Presence;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.time.Instant;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * The coding sessions in a group (agentspaces-pws.md PWS-V-06): each harness session's presence, its
 * live activity (plans, turn results, prompts, edit notes), and the notes sessions shared, read as the
 * harness records ({@code aspace:harness/Name@1}) from the harness spaces.
 */
final class SessionsView {

    static final String PRESENCE = "harness-presence";
    static final String LIVE = "harness-live";
    static final String NOTES = "harness-notes";
    static final int ACTIVITY_PER_SESSION = 20;
    static final int NOTES_SHOWN = 50;
    private static final int SCAN = 5_000;

    private static final ObjectMapper JSON = new ObjectMapper();

    private SessionsView() {
    }

    /**
     * The view, with this machine's resident when {@code residentFile} (the Rust harness's
     * {@code resident.json}) names a live one (PWS-V-06, phase 5).
     */
    static ObjectNode of(AgentSpaces.GroupContext context, java.nio.file.Path residentFile) {
        ObjectNode out = JSON.createObjectNode();
        ObjectNode resident = residentFile == null ? null : resident(residentFile, context.id().value());
        if (resident != null) {
            out.set("resident", resident);
        }
        ArrayNode sessions = out.putArray("sessions");
        ArrayNode notes = out.putArray("notes");
        if (!context.spaceNames().contains(PRESENCE)) {
            return out;
        }
        Map<String, List<Activity>> activity = new HashMap<>();
        if (context.spaceNames().contains(LIVE)) {
            for (Activity a : context.space(LIVE).readAll(Template.of(Activity.class), SCAN)) {
                activity.computeIfAbsent(a.session(), s -> new ArrayList<>()).add(a);
            }
        }
        List<Space.Entry<Presence>> present = new ArrayList<>(
                context.space(PRESENCE).readAllEntries(Template.of(Presence.class), SCAN));
        present.sort(Comparator.comparingLong((Space.Entry<Presence> e) -> e.value().since()).reversed());
        for (Space.Entry<Presence> entry : present) {
            Presence p = entry.value();
            ObjectNode row = sessions.addObject();
            row.put("session", p.session());
            row.put("harness", p.harness());
            row.put("agent", entry.issuer() == null ? "" : entry.issuer().toString());
            row.put("attestation", entry.attestation() == null ? "" : entry.attestation().name());
            row.put("host", p.host() == null ? "" : p.host());
            row.put("repo", p.repo() == null ? "" : p.repo());
            row.put("cwd", p.cwd() == null ? "" : p.cwd());
            row.put("since", Instant.ofEpochMilli(p.since()).toString());
            ArrayNode live = row.putArray("live");
            p.live().forEach(live::add);
            List<Activity> mine = new ArrayList<>(activity.getOrDefault(p.session(), List.of()));
            mine.sort(Comparator.comparingLong(Activity::at).reversed());
            if (!mine.isEmpty()) {
                row.put("lastActivity", Instant.ofEpochMilli(mine.get(0).at()).toString());
            }
            ArrayNode rows = row.putArray("activity");
            for (Activity a : mine.subList(0, Math.min(ACTIVITY_PER_SESSION, mine.size()))) {
                ObjectNode line = rows.addObject();
                line.put("kind", a.kind());
                line.put("at", Instant.ofEpochMilli(a.at()).toString());
                line.put("text", a.text() == null ? "" : a.text());
                ArrayNode steps = line.putArray("steps");
                a.steps().forEach(steps::add);
                ArrayNode paths = line.putArray("paths");
                a.paths().forEach(paths::add);
            }
        }
        if (context.spaceNames().contains(NOTES)) {
            List<Space.Entry<Note>> all = new ArrayList<>(context.space(NOTES).readAllEntries(Template.of(Note.class), SCAN));
            all.sort(Comparator.comparing((Space.Entry<Note> e) -> e.issued()).reversed());
            for (Space.Entry<Note> entry : all.subList(0, Math.min(NOTES_SHOWN, all.size()))) {
                Note n = entry.value();
                ObjectNode row = notes.addObject();
                row.put("title", n.title());
                row.put("text", n.text() == null ? "" : n.text());
                row.put("repo", n.repo() == null ? "" : n.repo());
                row.put("harness", n.harness() == null ? "" : n.harness());
                row.put("session", n.session() == null ? "" : n.session());
                row.put("writer", entry.issuer() == null ? "" : entry.issuer().toString());
                row.put("attestation", entry.attestation() == null ? "" : entry.attestation().name());
                ArrayNode tags = row.putArray("tags");
                n.tags().forEach(tags::add);
            }
        }
        return out;
    }

    /**
     * This machine's resident, from its address file: its process, group, peer, and how it joined, and
     * whether it is a member of the group {@code groupId}. Null when the file is absent, unreadable, or
     * names a process that is gone.
     */
    static ObjectNode resident(java.nio.file.Path file, String groupId) {
        try {
            if (!java.nio.file.Files.isRegularFile(file)) {
                return null;
            }
            com.fasterxml.jackson.databind.JsonNode node = JSON.readTree(file.toFile());
            long pid = node.path("pid").asLong(-1);
            if (node.path("version").asInt() != 1 || pid <= 0
                    || !ProcessHandle.of(pid).map(ProcessHandle::isAlive).orElse(false)) {
                return null;
            }
            ObjectNode out = JSON.createObjectNode();
            out.put("pid", pid);
            out.put("group", node.path("group").asText(""));
            out.put("groupId", node.path("groupId").asText(""));
            out.put("peer", node.path("peer").asText(""));
            out.put("through", node.path("through").asText(""));
            out.put("started", node.path("started").asText(""));
            out.put("inThisGroup", groupId != null && groupId.equals(node.path("groupId").asText()));
            return out;
        } catch (java.io.IOException | RuntimeException unreadable) {
            return null;
        }
    }
}
