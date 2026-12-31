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
import ai.badmonkey.agentspaces.api.ad.PeerAdvertisement;
import ai.badmonkey.agentspaces.api.entry.EntryRecord;
import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.api.space.Template;
import ai.badmonkey.agentspaces.content.Content;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.peering.membership.GroupMembership;
import ai.badmonkey.agentspaces.peering.node.GroupRuntime;
import ai.badmonkey.agentspaces.space.replicated.ReplicatedSpace;
import ai.badmonkey.agentspaces.space.replicated.TakeClaim;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.databind.json.JsonMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.time.Instant;
import java.time.LocalDate;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * The read-only API the web UI draws from (agentspaces-pws.md section 6.3, PWS-G-04, PWS-V-01 to
 * PWS-V-04, PWS-L-03). Groups are addressed by the base58 part of their {@code aspace://} id.
 */
final class PwsApi {

    static final int PAGE = 100;
    private static final int ENTRY_SCAN = 10_000;

    private static final ObjectMapper JSON = new ObjectMapper();
    /** Entry values as JSON: records, maps, and the java.time types the registry decodes. */
    private static final ObjectMapper VALUES = JsonMapper.builder().findAndAddModules()
            .disable(SerializationFeature.FAIL_ON_EMPTY_BEANS)
            .disable(SerializationFeature.WRITE_DATES_AS_TIMESTAMPS).build();

    private final AgentSpaces fleet;
    private final PeerIdentity identity;
    private final FoundingStore foundings;
    private final PwsLog log;
    private final java.util.function.Function<String, Optional<ai.badmonkey.agentspaces.pdt.Pdt>> pdts;
    private final Live live;

    /** What the PWS reads live beyond the fleet (PWS-V-03): the channel and transport scheme toward each connected peer. */
    record Live(java.util.function.Supplier<java.util.Map<ai.badmonkey.agentspaces.common.id.PeerId, String>> channels,
                java.util.function.Supplier<java.util.Map<ai.badmonkey.agentspaces.common.id.PeerId, String>> schemes) {

        static final Live NONE = new Live(java.util.Map::of, java.util.Map::of);
    }

    PwsApi(AgentSpaces fleet, PeerIdentity identity, FoundingStore foundings, PwsLog log,
           java.util.function.Function<String, Optional<ai.badmonkey.agentspaces.pdt.Pdt>> pdts) {
        this(fleet, identity, foundings, log, pdts, Live.NONE);
    }

    PwsApi(AgentSpaces fleet, PeerIdentity identity, FoundingStore foundings, PwsLog log,
           java.util.function.Function<String, Optional<ai.badmonkey.agentspaces.pdt.Pdt>> pdts, Live live) {
        this.fleet = fleet;
        this.identity = identity;
        this.foundings = foundings;
        this.log = log;
        this.pdts = pdts;
        this.live = live;
    }

    /** The group whose id ends in {@code key}, by name. */
    /** This PWS's peer id: a request it issues names it as its origin (srad/developer-tools/pws-inbox.md D5). */
    String peerId() {
        return identity.peerId().value();
    }

    Optional<AgentSpaces.GroupContext> group(String key) {
        for (String name : fleet.groupNames()) {
            AgentSpaces.GroupContext context = fleet.group(name);
            if (context.id().value().equals(key)) {
                return Optional.of(context);
            }
        }
        return Optional.empty();
    }

    /** The group names, the home group first, then by name. */
    List<String> groupNames() {
        List<String> names = new ArrayList<>(fleet.groupNames());
        names.sort(Comparator.comparing((String n) -> !n.equals(FoundingStore.HOME)).thenComparing(n -> n));
        return names;
    }

    ArrayNode groups() {
        ArrayNode out = JSON.createArrayNode();
        for (String name : groupNames()) {
            AgentSpaces.GroupContext context = fleet.group(name);
            GroupRuntime runtime = context.runtime();
            ObjectNode group = out.addObject();
            group.put("name", name);
            group.put("key", context.id().value());
            group.put("id", "aspace://" + context.id().value());
            group.put("founded", foundings.read(name).filter(f -> f.id().equals("aspace://" + context.id().value()))
                    .isPresent());
            runtime.founding().ifPresent(f -> {
                group.put("admission", Admission.of(f.advertisement().membershipPolicy()).word());
                group.put("founder", f.advertisement().issuer().value());
                group.put("foundedAt", f.advertisement().issued().toString());
            });
            group.put("holdsFounding", runtime.founding().isPresent());
            group.put("members", runtime.membership().allMembers().size() + 1);
            ArrayNode spaces = group.putArray("spaces");
            context.spaceNames().forEach(spaces::add);
        }
        return out;
    }

    /** The founding of a group this peer holds one for: base64 CBOR and the starter snippet. */
    Optional<ObjectNode> founding(AgentSpaces.GroupContext context) {
        return context.runtime().founding().map(f -> {
            String encoded = new FoundingStore.Founded(f.advertisement().name(), f).encoded();
            ObjectNode out = JSON.createObjectNode();
            out.put("name", f.advertisement().name());
            out.put("id", f.advertisement().id());
            out.put("base64", encoded);
            out.put("yaml", """
                    agentspaces:
                      groups:
                        - name: %s
                          founding-document: "%s"
                    """.formatted(f.advertisement().name(), encoded));
            return out;
        });
    }

    ArrayNode spaces(AgentSpaces.GroupContext context) {
        ArrayNode out = JSON.createArrayNode();
        // What each created space is for, and who created it (agentspaces-harness.md D13).
        java.util.Map<String, Space.Entry<ai.badmonkey.agentspaces.harness.records.SpaceInfo>> infos = new java.util.HashMap<>();
        if (context.spaceNames().contains(SpaceRegistrar.SPACES)) {
            try {
                for (var info : context.space(SpaceRegistrar.SPACES).readAllEntries(
                        Template.of(ai.badmonkey.agentspaces.harness.records.SpaceInfo.class), ENTRY_SCAN)) {
                    infos.putIfAbsent(info.value().name(), info);
                }
            } catch (RuntimeException e) {
                // a group still settling: the spaces are listed without their purposes
            }
        }
        for (String name : context.spaceNames()) {
            ObjectNode space = out.addObject();
            space.put("name", name);
            var info = infos.get(name);
            if (info != null) {
                space.put("purpose", info.value().purpose());
                space.put("createdBy", info.issuer() == null ? "" : info.issuer().toString());
            }
            // Whether this copy has caught up with the group (srad/replica-caught-up.md): the hot deploy waits for it
            // on every space before it restarts the next holder (pws-sfs-planner.md §3.12, PSP-HD-07).
            space.put("replica", context.space(name).replicaState().name());
            if (context.space(name) instanceof ReplicatedSpace replicated) {
                ReplicatedSpace.Stats stats = replicated.stats();
                // The console's four numbers (PWS-V-01), from the replica: the console's own view decodes only the
                // types it registered, so it never counts another peer's application entries. Written is every
                // entry the replica knows (until a tombstone is collected), in progress a present entry a taker
                // holds a live claim on, queued the other present ones.
                int inProgress = replicated.claimedEntries(Template.of(Object.class), ENTRY_SCAN).size();
                space.put("written", stats.known());
                space.put("completed", stats.completed());
                space.put("queued", Math.max(0, stats.present() - inProgress));
                space.put("inProgress", inProgress);
                space.put("present", stats.present());
                space.put("tombstones", stats.tombstones());
                space.put("known", stats.known());
                space.put("claims", stats.claims());
            }
        }
        return out;
    }

    /** One page of a space's entries, the available ones and the ones a live claim holds, newest first. */
    ObjectNode entries(AgentSpaces.GroupContext context, String spaceName, int page) {
        Space space = context.space(spaceName);
        List<Space.Entry<Object>> all = new ArrayList<>(space.readAllEntries(Template.of(Object.class), ENTRY_SCAN));
        // readAll leaves out what a taker holds; list those too, each with its claim.
        Map<String, TakeClaim> claims = new HashMap<>();
        if (space instanceof ReplicatedSpace replicated) {
            for (ReplicatedSpace.ClaimedEntry<Object> c : replicated.claimedEntries(Template.of(Object.class), ENTRY_SCAN)) {
                all.add(c.entry());
                claims.put(c.entry().entryId().toString(), c.claim());
            }
        }
        all.sort(Comparator.comparing((Space.Entry<Object> e) -> e.issued()).reversed());
        ObjectNode out = JSON.createObjectNode();
        out.put("space", spaceName);
        out.put("total", all.size());
        out.put("page", page);
        out.put("pageSize", PAGE);
        ArrayNode rows = out.putArray("entries");
        int from = Math.max(0, page) * PAGE;
        for (int i = from; i < Math.min(all.size(), from + PAGE); i++) {
            Space.Entry<Object> entry = all.get(i);
            ObjectNode row = rows.addObject();
            row.put("id", entry.entryId().toString());
            row.put("type", entry.type());
            row.put("writer", entry.issuer() == null ? "" : entry.issuer().toString());
            row.put("attestation", entry.attestation() == null ? "" : entry.attestation().name());
            row.put("issued", entry.issued() == null ? "" : entry.issued().toString());
            // When it was written, as a time, and its one line (a note's title, a task's title, a result's
            // summary): what a person reads before opening the value.
            if (entry.issued() != null) {
                row.put("at", Instant.ofEpochMilli(entry.issued().physical()).toString());
            }
            if (entry.lease() != null) {
                row.put("leaseExpires", Instant.ofEpochMilli(entry.lease().expiresAtMillis()).toString());
            }
            row.put("state", "available");
            if (space instanceof ReplicatedSpace replicated) {
                replicated.recordOf(entry.entryId()).ifPresent(r -> row.put("bytes", bytesOf(r)));
                // An entry a taker holds a live claim on is in progress until the take lands or the claim expires.
                TakeClaim c = claims.get(entry.entryId().toString());
                if (c != null) {
                    row.put("state", "claimed");
                    row.put("claimedBy", String.valueOf(c.holder()));
                    row.put("claimExpires", Instant.ofEpochMilli(c.expiresAtMillis()).toString());
                }
            }
            ObjectNode tags = row.putObject("tags");
            if (entry.tags() != null) {
                entry.tags().forEach(tags::put);
            }
            JsonNode value = valueOf(entry.value());
            row.put("summary", ActivityView.summary(value, entry.type()));
            row.set("value", value);
        }
        return out;
    }

    ArrayNode members(AgentSpaces.GroupContext context) {
        ArrayNode out = JSON.createArrayNode();
        ObjectNode self = out.addObject();
        self.put("peer", identity.peerId().value());
        self.put("self", true);
        self.putArray("roles").add("rendezvous").add("relay");
        var channels = live.channels().get();
        var schemes = live.schemes().get();
        for (GroupMembership.Member member : context.runtime().membership().allMembers()) {
            ObjectNode row = out.addObject();
            row.put("peer", member.id().value());
            row.put("self", false);
            row.put("suspect", member.suspect());
            // No connection to this member right now: it is reached through others, or not at all.
            row.put("channel", channels.getOrDefault(member.id(), "not connected"));
            String scheme = schemes.get(member.id());
            if (scheme != null) {
                row.put("transport", scheme);
            }
            ArrayNode roles = row.putArray("roles");
            member.roles().forEach(r -> roles.add(r.name().toLowerCase(java.util.Locale.ROOT)));
            ArrayNode endpoints = row.putArray("endpoints");
            for (PeerAdvertisement.Endpoint endpoint : member.endpoints()) {
                endpoints.add(endpoint.transport() + "://" + endpoint.address());
            }
        }
        return out;
    }

    ArrayNode cards(AgentSpaces.GroupContext context) {
        ArrayNode out = JSON.createArrayNode();
        List<AgentCard> cards = new ArrayList<>(context.discovery().find(AgentCard.class, c -> true));
        cards.sort(Comparator.comparing(c -> String.valueOf(c.agent())));
        for (AgentCard card : cards) {
            ObjectNode row = out.addObject();
            row.put("agent", String.valueOf(card.agent()));
            row.put("issuer", card.issuer() == null ? "" : card.issuer().value());
            row.put("description", card.description() == null ? "" : card.description());
            if (card.issued() != null && card.ttl() != null) {
                row.put("expires", card.issued().plus(card.ttl()).toString());
            }
            ArrayNode goals = row.putArray("goals");
            if (card.goals() != null) {
                card.goals().forEach(goals::add);
            }
            ArrayNode consumes = row.putArray("consumes");
            if (card.consumes() != null) {
                card.consumes().forEach(consumes::add);
            }
            ArrayNode produces = row.putArray("produces");
            if (card.produces() != null) {
                card.produces().forEach(produces::add);
            }
        }
        return out;
    }

    /** The files shared under the file-share convention, and every file the content swarm lists. */
    ObjectNode files(AgentSpaces.GroupContext context) {
        ObjectNode result = JSON.createObjectNode();
        ArrayNode shared = result.putArray("shared");
        Optional<Content> content = context.provider(Content.TYPE).filter(Content.class::isInstance)
                .map(Content.class::cast);
        pdts.apply(context.name()).ifPresent(pdt -> {
            try {
                // A file shared under the convention is a tree this peer holds; a whole-file publish is a held root.
                java.util.Set<String> held = new java.util.HashSet<>();
                content.ifPresent(c -> {
                    held.addAll(c.heldRoots());
                    held.addAll(c.treeRoots());
                });
                for (FileShare.Shared file : FileShare.list(pdt)) {
                    ObjectNode row = shared.addObject();
                    row.put("key", file.key());
                    row.put("space", file.space());
                    row.put("name", file.name());
                    row.put("root", file.root());
                    row.put("bytes", file.size());
                    row.put("mediaType", file.mediaType());
                    row.put("mode", file.mode());
                    row.put("heldHere", held.contains(file.root()));
                    // Holders and publisher come from the swarm's manifest when the blob is published there.
                    content.flatMap(c -> c.describe(file.root())).ifPresent(d -> {
                        row.put("completeHolders", d.completeHolders());
                        row.put("partialHolders", d.partialHolders());
                        if (d.manifest() != null && d.manifest().origin() != null) {
                            row.put("publisher", d.manifest().origin().value());
                        }
                    });
                }
            } catch (RuntimeException e) {
                result.put("sharedError", "the file-share map is not loaded yet: " + e.getMessage());
            }
        });
        ArrayNode out = result.putArray("swarm");
        if (content.isEmpty()) {
            return result;
        }
        List<Manifest> manifests = new ArrayList<>(content.get().list(1_000));
        manifests.sort(Comparator.comparingLong(Manifest::created).reversed());
        for (Manifest manifest : manifests) {
            ObjectNode row = out.addObject();
            row.put("root", manifest.root());
            row.put("name", manifest.name() == null ? "" : manifest.name());
            row.put("bytes", manifest.size());
            row.put("mediaType", manifest.mediaType() == null ? "" : manifest.mediaType());
            row.put("publisher", manifest.origin() == null ? "" : manifest.origin().value());
            row.put("created", Instant.ofEpochMilli(manifest.created()).toString());
            // What the harness says about it: a cache copy (harness.kind data) and the file it copies, the session
            // and repository it came from, so the page can tell copies from shared files and group versions.
            java.util.Map<String, String> attrs = manifest.attrs() == null ? java.util.Map.of() : manifest.attrs();
            for (String key : List.of("kind", "path", "session", "repo")) {
                String value = attrs.get("harness." + key);
                if (value != null) {
                    row.put(key, value);
                }
            }
            content.get().describe(manifest.root()).ifPresent(d -> {
                row.put("completeHolders", d.completeHolders());
                row.put("partialHolders", d.partialHolders());
            });
        }
        return result;
    }

    /** The harness file history (harness-file-history): repositories, current files, a file's versions, a text. */
    com.fasterxml.jackson.databind.JsonNode repos(AgentSpaces.GroupContext context, String id, String view, String path,
                                                  String version, int limit) {
        ai.badmonkey.agentspaces.pdt.Pdt pdt = pdts.apply(context.name()).orElseThrow(() ->
                new IllegalStateException("the group " + context.name() + " has no persistent trees"));
        if (id == null) {
            return FileHistory.repos(pdt);
        }
        return switch (view == null ? "files" : view) {
            case "files" -> FileHistory.files(pdt, id);
            case "history" -> FileHistory.history(pdt, id, required(path, "path"), Math.max(1, Math.min(limit, 500)));
            case "text" -> FileHistory.text(pdt, context.provider(Content.TYPE).filter(Content.class::isInstance)
                    .map(Content.class::cast).orElseThrow(() -> new IllegalStateException("no content swarm")),
                    id, required(path, "path"), version);
            default -> throw new IllegalArgumentException("no such view: " + view);
        };
    }

    private static String required(String value, String name) {
        if (value == null || value.isBlank()) {
            throw new IllegalArgumentException(name + " is required");
        }
        return value;
    }

    ObjectNode log(String day, String kind, String group, String actor, String text) {
        LocalDate date = day == null || day.isBlank() ? null : LocalDate.parse(day);
        ObjectNode out = JSON.createObjectNode();
        ArrayNode days = out.putArray("days");
        log.days().forEach(days::add);
        ArrayNode lines = out.putArray("lines");
        log.query(date, kind, group, actor, text, 1_000).forEach(lines::add);
        return out;
    }

    private static int bytesOf(EntryRecord record) {
        return record.payload() == null ? 0 : record.payload().length;
    }

    static JsonNode valueOf(Object value) {
        try {
            return VALUES.valueToTree(value);
        } catch (IllegalArgumentException e) {
            return JSON.getNodeFactory().textNode(String.valueOf(value));
        }
    }
}
