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

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.SecureRandom;
import java.time.Duration;
import java.time.Instant;
import java.time.InstantSource;
import java.util.ArrayList;
import java.util.Base64;
import java.util.List;
import java.util.Optional;

/**
 * Join requests (agentspaces-pws.md PWS-N-06 to PWS-N-08): a non-member asks to join an
 * {@code invite} group, the developer compares the verification code and approves or denies in the
 * UI, and an approval carries a founder-signed credential for that one peer. Kept in
 * {@code join-requests.json}, owner-only, so a restart for a group change keeps them; a request
 * expires after 24 hours, the PWS holds at most 100 pending, and one source address may ask 5 times
 * an hour.
 */
final class JoinRequests {

    static final String FILE = "join-requests.json";
    static final Duration EXPIRY = Duration.ofHours(24);
    static final int MAX_PENDING = 100;
    static final int PER_SOURCE_PER_HOUR = 5;
    static final int MAX_NOTE = 280;
    static final int MAX_NAME = 64;
    private static final ObjectMapper JSON = new ObjectMapper();
    private static final SecureRandom RANDOM = new SecureRandom();

    /**
     * One request.
     *
     * @param id         its id, random
     * @param groupId    the group's {@code aspace://} id
     * @param group      the group's name here
     * @param peer       the requester's PeerID
     * @param publicKey  its raw Ed25519 key, base64
     * @param code       the verification code from that key
     * @param name       the display name it gave
     * @param note       its note
     * @param source     the address it came from
     * @param created    when it arrived
     * @param status     {@code pending}, {@code approved}, {@code denied}, {@code revoked}, or {@code expired}
     * @param credential the credential, once approved
     * @param reason     why it was denied or revoked
     */
    record Request(String id, String groupId, String group, String peer, String publicKey, String code,
                   String name, String note, String source, Instant created, String status, String credential,
                   String reason) {

        Request with(String newStatus, String newCredential, String newReason) {
            return new Request(id, groupId, group, peer, publicKey, code, name, note, source, created, newStatus,
                    newCredential, newReason);
        }
    }

    private final Path file;
    private final InstantSource clock;

    JoinRequests(Path dir, InstantSource clock) {
        this.file = dir.resolve(FILE);
        this.clock = clock;
    }

    synchronized List<Request> all() {
        List<Request> all = read();
        Instant now = clock.instant();
        boolean changed = false;
        for (int i = 0; i < all.size(); i++) {
            Request r = all.get(i);
            if (r.status().equals("pending") && r.created().plus(EXPIRY).isBefore(now)) {
                all.set(i, r.with("expired", "", ""));
                changed = true;
            }
        }
        if (changed) {
            save(all);
        }
        return all;
    }

    synchronized Optional<Request> get(String id) {
        return all().stream().filter(r -> r.id().equals(id)).findFirst();
    }

    /** Files a request, or refuses it under the limits. */
    synchronized Request submit(String groupId, String group, String peer, String publicKey, String name,
                                String note, String source) {
        List<Request> all = all();
        Instant now = clock.instant();
        if (all.stream().filter(r -> r.status().equals("pending")).count() >= MAX_PENDING) {
            throw new IllegalStateException("the PWS holds " + MAX_PENDING + " pending requests; try again later");
        }
        if (all.stream().filter(r -> r.source().equals(source) && r.created().isAfter(now.minus(Duration.ofHours(1))))
                .count() >= PER_SOURCE_PER_HOUR) {
            throw new IllegalStateException("too many requests from " + source + " in the last hour");
        }
        String shortName = name == null ? "" : name.strip();
        String shortNote = note == null ? "" : note.strip();
        if (shortName.length() > MAX_NAME || shortNote.length() > MAX_NOTE) {
            throw new IllegalArgumentException("a name is at most " + MAX_NAME + " characters and a note " + MAX_NOTE);
        }
        byte[] id = new byte[12];
        RANDOM.nextBytes(id);
        Request request = new Request(Base64.getUrlEncoder().withoutPadding().encodeToString(id), groupId, group, peer,
                publicKey, InviteKeys.verificationCode(Base64.getDecoder().decode(publicKey)), shortName, shortNote,
                source, now, "pending", "", "");
        all.add(request);
        save(all);
        return request;
    }

    synchronized Request update(String id, String status, String credential, String reason) {
        List<Request> all = all();
        for (int i = 0; i < all.size(); i++) {
            if (all.get(i).id().equals(id)) {
                Request updated = all.get(i).with(status, credential, reason);
                all.set(i, updated);
                save(all);
                return updated;
            }
        }
        throw new IllegalArgumentException("no join request " + id);
    }

    private List<Request> read() {
        if (!Files.exists(file)) {
            return new ArrayList<>();
        }
        try {
            List<Request> out = new ArrayList<>();
            for (JsonNode n : JSON.readTree(file.toFile()).path("requests")) {
                out.add(new Request(n.path("id").asText(), n.path("groupId").asText(), n.path("group").asText(),
                        n.path("peer").asText(), n.path("publicKey").asText(), n.path("code").asText(),
                        n.path("name").asText(), n.path("note").asText(), n.path("source").asText(),
                        Instant.parse(n.path("created").asText()), n.path("status").asText(),
                        n.path("credential").asText(), n.path("reason").asText()));
            }
            return out;
        } catch (IOException e) {
            throw new UncheckedIOException("cannot read " + file, e);
        }
    }

    private void save(List<Request> all) {
        ObjectNode root = JSON.createObjectNode();
        ArrayNode list = root.putArray("requests");
        for (Request r : all) {
            list.addObject().put("id", r.id()).put("groupId", r.groupId()).put("group", r.group()).put("peer", r.peer())
                    .put("publicKey", r.publicKey()).put("code", r.code()).put("name", r.name()).put("note", r.note())
                    .put("source", r.source()).put("created", r.created().toString()).put("status", r.status())
                    .put("credential", r.credential()).put("reason", r.reason());
        }
        OwnerFiles.write(file, root.toPrettyString() + "\n");
    }
}
