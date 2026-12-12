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
import ai.badmonkey.agentspaces.bootstrap.BeaconDocument;
import ai.badmonkey.agentspaces.common.codec.CborCodec;
import ai.badmonkey.agentspaces.content.Content;
import ai.badmonkey.agentspaces.content.tree.TreeFetch;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.pdt.Pdt;
import ai.badmonkey.agentspaces.pdt.blob.FileEntry;
import ai.badmonkey.agentspaces.pdt.blob.PBlob;
import ai.badmonkey.agentspaces.peering.node.GroupFounding;
import ai.badmonkey.agentspaces.peering.node.SignedGroupAdvertisement;

import java.io.IOException;
import java.io.InputStream;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Base64;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Optional;
import java.util.Set;
import java.util.function.Function;

/**
 * What the developer changes from the UI (agentspaces-pws.md phase 2, PWS-G-01 to PWS-G-03,
 * PWS-V-04, PWS-V-05): found, join, and leave groups, which the PWS applies by restarting its Spring
 * context, and share and fetch files under the file-share convention, which it applies in place.
 * Every refusal is an {@link IllegalArgumentException} the API answers with 400, or an
 * {@link IllegalStateException} it answers with 409.
 */
final class PwsActions {

    /** The convention's bound on one file. */
    static final long MAX_FILE_BYTES = 64L * 1024 * 1024;
    static final Duration NOTICE_LEASE = Duration.ofMinutes(30);
    static final Duration FETCH_TIMEOUT = Duration.ofSeconds(30);
    private static final int MAX_DOCUMENT_BYTES = 64 * 1024;
    private static final CborCodec CODEC = CborCodec.defaultCodec();

    private final AgentSpaces fleet;
    private final PeerIdentity identity;
    private final FoundingStore foundings;
    private final JoinStore joins;
    private final PwsControl control;
    private final PwsLog log;
    private final Function<String, Optional<Pdt>> pdts;
    private final HttpClient http = HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(3))
            .followRedirects(HttpClient.Redirect.NEVER).build();

    PwsActions(AgentSpaces fleet, PeerIdentity identity, FoundingStore foundings, JoinStore joins,
               PwsControl control, PwsLog log, Function<String, Optional<Pdt>> pdts) {
        this.fleet = fleet;
        this.identity = identity;
        this.foundings = foundings;
        this.joins = joins;
        this.control = control;
        this.log = log;
        this.pdts = pdts;
    }

    /** A group the PWS will hold after the restart. */
    record Changed(String name, String id) {
    }

    Changed found(String name, String admissionWord) {
        requireIdle();
        Admission admission = Admission.parse(admissionWord);
        requireFreeName(name);
        FoundingStore.Founded founded = foundings.found(identity, name, admission, Instant.now());
        log.write("group.founded", founded.id(), identity.peerId().value(),
                "founded " + name + " (" + admission.word() + ")", java.util.Map.of());
        control.restart("found " + name, () -> foundings.archive(name));
        return new Changed(name, founded.id());
    }

    /**
     * Joins the group a beacon document names, with the founding the document carries, verified
     * against the group's id before anything is stored.
     *
     * @param beaconUrl the document's URL, or a base URL the well-known path is added to
     * @param group     the group's {@code aspace://} id or name; optional when the document lists one
     * @param name      the PWS's name for it; the founding's name when blank
     */
    Changed joinByBeacon(String beaconUrl, String group, String name) {
        requireIdle();
        URI uri = documentUri(beaconUrl);
        BeaconDocument document = fetch(uri);
        if (!document.verifies()) {
            throw new IllegalArgumentException("the beacon document at " + uri + " is not signed by its issuer");
        }
        BeaconDocument.Group entry = pick(document, group);
        if (entry.founding() == null || entry.founding().isBlank()) {
            throw new IllegalArgumentException("the beacon lists " + entry.name() + " without a signed founding;"
                    + " a group founded from a text cannot be joined by id");
        }
        SignedGroupAdvertisement founding = decode(entry.founding());
        if (!founding.advertisement().id().equals(normalize(entry.id()))) {
            throw new IllegalArgumentException("the founding the beacon carries is not the founding of " + entry.id());
        }
        List<String> seeds = seedsOf(entry);
        return join(founding, seeds, uri.toString(), name);
    }

    /**
     * Joins the group an invite key admits to (PWS-G-02): the key names the beacon, whose signed document must
     * list a group carrying the key's delegation; the PWS signs a credential for itself under that delegation
     * with the key's invite signing key, and keeps it with the join, so it rejoins after a restart.
     *
     * @param key  the key, compact or as a {@code /j/} link
     * @param name the PWS's name for the group; the founding's name when blank
     */
    Changed joinByInvite(String key, String name) {
        requireIdle();
        InviteKeys.Parsed parsed = InviteKeys.parse(key);
        if (parsed.delegation() == null) {
            throw new IllegalArgumentException("the invite key carries no delegation; ask for a key from the PWS's Access page");
        }
        if (parsed.beacon() == null) {
            throw new IllegalArgumentException("the invite key names no beacon; paste the key with its @host, or the /j/ link");
        }
        // The invite's own document (/j/<code>) lists the group with its delegation; the well-known one does
        // not. The join keeps the well-known URL, so a rejoin does not depend on the invite staying live.
        URI uri = documentUri(parsed.beacon());
        URI inviteUri = uri.resolve("/j/" + parsed.secret().code());
        BeaconDocument document = fetch(inviteUri);
        if (!document.verifies()) {
            throw new IllegalArgumentException("the beacon document at " + uri + " is not signed by its issuer");
        }
        BeaconDocument.Group entry = document.groups().stream()
                .filter(g -> parsed.delegation().equals(g.invite())).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("the beacon at " + uri
                        + " lists no group this invite key admits to"));
        if (entry.founding() == null || entry.founding().isBlank()) {
            throw new IllegalArgumentException("the beacon lists " + entry.name() + " without a signed founding");
        }
        SignedGroupAdvertisement founding = decode(entry.founding());
        if (!founding.advertisement().id().equals(normalize(entry.id()))) {
            throw new IllegalArgumentException("the founding the beacon carries is not the founding of " + entry.id());
        }
        String credential = ai.badmonkey.agentspaces.peering.node.JoinCredentials.issueDelegated(parsed.delegation(),
                parsed.secret().inviteKey().getPrivate(), identity.peerId());
        if (!credential.matches("[a-z0-9]{1,4}:[A-Za-z0-9+/=_-]+")) { // quoted into the generated YAML
            throw new IllegalStateException("an unexpected credential form");
        }
        return join(founding, seedsOf(entry), uri.toString(), name, credential);
    }

    private static List<String> seedsOf(BeaconDocument.Group entry) {
        List<String> seeds = new ArrayList<>();
        for (BeaconDocument.Seed seed : entry.seeds()) {
            String transport = seed.transport() == null || seed.transport().isBlank() ? "tcp" : seed.transport();
            String address = seed.address() == null ? "" : seed.address();
            if (!transport.matches("[a-z]{1,8}") || !address.matches("[A-Za-z0-9.\\-\\[\\]:]+:[0-9]{1,5}")) {
                throw new IllegalArgumentException("the beacon lists a seed that is not host:port: '" + transport + "://"
                        + address + "'");
            }
            seeds.add(transport + "://" + address);
        }
        return seeds;
    }

    /** Joins with a founding document handed over out of band, and the seeds to dial. */
    Changed joinByFounding(String base64, List<String> seeds, String name) {
        requireIdle();
        if (seeds == null || seeds.isEmpty()) {
            throw new IllegalArgumentException("give at least one seed, host:port, to dial");
        }
        for (String seed : seeds) {
            if (!seed.matches("([a-z]+://)?[A-Za-z0-9.\\-\\[\\]:]+:[0-9]{1,5}")) {
                throw new IllegalArgumentException("a seed is host:port or scheme://host:port, not '" + seed + "'");
            }
        }
        return join(decode(base64), seeds, "", name);
    }

    private Changed join(SignedGroupAdvertisement founding, List<String> seeds, String beacon, String name) {
        return join(founding, seeds, beacon, name, "");
    }

    private Changed join(SignedGroupAdvertisement founding, List<String> seeds, String beacon, String name,
                         String credential) {
        String id = founding.advertisement().id();
        if (heldIds().contains(id)) {
            throw new IllegalStateException("the PWS is already in " + id);
        }
        String chosen = name == null || name.isBlank() ? freeName(slug(founding.advertisement().name())) : name;
        requireFreeName(chosen);
        joins.write(chosen, founding, seeds, beacon, credential);
        log.write("group.joined", id, founding.advertisement().issuer().value(),
                "joined " + chosen + (beacon.isEmpty() ? "" : " through " + beacon), java.util.Map.of());
        control.restart("join " + chosen, () -> joins.archive(chosen));
        return new Changed(chosen, id);
    }

    Changed leave(String key) {
        requireIdle();
        String id = "aspace://" + key;
        for (FoundingStore.Founded founded : foundings.all()) {
            if (founded.id().equals(id)) {
                if (founded.name().equals(FoundingStore.HOME)) {
                    throw new IllegalArgumentException("the PWS never leaves its home group");
                }
                Runnable undo = foundings.archive(founded.name());
                log.write("group.left", id, identity.peerId().value(), "left " + founded.name(), java.util.Map.of());
                control.restart("leave " + founded.name(), undo);
                return new Changed(founded.name(), id);
            }
        }
        for (JoinStore.Joined joined : joins.all()) {
            if (joined.id().equals(id)) {
                Runnable undo = joins.archive(joined.name());
                log.write("group.left", id, identity.peerId().value(), "left " + joined.name(), java.util.Map.of());
                control.restart("leave " + joined.name(), undo);
                return new Changed(joined.name(), id);
            }
        }
        throw new IllegalArgumentException("the PWS holds no group " + id);
    }

    /**
     * Shares a file into a group under the file-share convention: the bytes as a held blob, the
     * group's {@code file-share} map swapped under {@code files/<name>}, and a notice in {@code files}.
     */
    FileShare.Shared share(AgentSpaces.GroupContext group, String name, String mediaType, InputStream body)
            throws IOException {
        String file = checkName(name);
        byte[] bytes = body.readNBytes((int) MAX_FILE_BYTES + 1);
        if (bytes.length > MAX_FILE_BYTES) {
            throw new IllegalArgumentException("a shared file is at most 64 MiB");
        }
        Pdt pdt = pdts.apply(group.name()).orElseThrow(() ->
                new IllegalStateException("the group " + group.name() + " has no persistent trees"));
        Content content = content(group);
        String type = mediaType == null || mediaType.isBlank() ? "application/octet-stream"
                : mediaType.split(";")[0].strip().toLowerCase(Locale.ROOT);
        PBlob blob = PBlob.of(bytes, pdt.store());
        content.holdTree(blob.root());
        String key = FileShare.NOTICE_SPACE + "/" + file;
        FileEntry entry = new FileEntry(blob.root(), blob.size(), FileEntry.REGULAR, type);
        pdt.treeRef(FileShare.REF).swap(map -> map.assoc(key, entry));
        group.space(FileShare.NOTICE_SPACE).write(new SharedFile("file-share", key, file, blob.root(), blob.size(),
                type, System.currentTimeMillis()), Lease.of(NOTICE_LEASE));
        return new FileShare.Shared(key, FileShare.NOTICE_SPACE, file, blob.root(), blob.size(), type,
                FileEntry.REGULAR);
    }

    /** A shared file's bytes, fetched from the members that hold it when this PWS does not; it holds them after. */
    byte[] fetch(AgentSpaces.GroupContext group, String key) {
        Pdt pdt = pdts.apply(group.name()).orElseThrow(() ->
                new IllegalStateException("the group " + group.name() + " has no persistent trees"));
        FileShare.Shared file = FileShare.list(pdt).stream().filter(f -> f.key().equals(key)).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("the file-share map has no " + key));
        Content content = content(group);
        try {
            return PBlob.load(pdt.store(), file.root()).bytes();
        } catch (RuntimeException notHere) {
            TreeFetch fetch = content.fetchTree(file.root());
            boolean done;
            try {
                done = fetch.await(FETCH_TIMEOUT);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                throw new IllegalStateException("interrupted while fetching " + key, e);
            }
            if (!done || !fetch.complete()) {
                throw new IllegalStateException("no member served " + key + " within "
                        + FETCH_TIMEOUT.toSeconds() + " s: " + fetch.failure().map(String::valueOf).orElse("no answer"));
            }
            content.holdTree(file.root());
            return PBlob.load(pdt.store(), file.root()).bytes();
        }
    }

    private static Content content(AgentSpaces.GroupContext group) {
        return group.provider(Content.TYPE).filter(Content.class::isInstance).map(Content.class::cast)
                .orElseThrow(() -> new IllegalStateException("the group " + group.name() + " has no content swarm"));
    }

    private void requireIdle() {
        if (control.restarting()) {
            throw new IllegalStateException("the PWS is restarting for another change; try again in a moment");
        }
    }

    private void requireFreeName(String name) {
        if (name == null || !FoundingStore.NAME.matcher(name).matches()) {
            throw new IllegalArgumentException("a group name is 1 to 64 lowercase letters, digits, and dashes,"
                    + " starting with a letter: '" + name + "'");
        }
        if (fleet.groupNames().contains(name) || foundings.read(name).isPresent() || joins.read(name).isPresent()) {
            throw new IllegalStateException("the PWS already holds a group named " + name);
        }
    }

    private String freeName(String base) {
        String name = base;
        for (int i = 2; fleet.groupNames().contains(name) || foundings.read(name).isPresent()
                || joins.read(name).isPresent(); i++) {
            name = base + "-" + i;
        }
        return name;
    }

    private Set<String> heldIds() {
        Set<String> ids = new HashSet<>();
        for (String name : fleet.groupNames()) {
            ids.add("aspace://" + fleet.group(name).id().value());
        }
        foundings.all().forEach(f -> ids.add(f.id()));
        joins.all().forEach(j -> ids.add(j.id()));
        return ids;
    }

    private BeaconDocument fetch(URI uri) {
        try {
            HttpResponse<InputStream> response = http.send(HttpRequest.newBuilder(uri).timeout(Duration.ofSeconds(5))
                    .header("Accept", "application/json").build(), HttpResponse.BodyHandlers.ofInputStream());
            try (InputStream in = response.body()) {
                if (response.statusCode() != 200) {
                    throw new IllegalArgumentException("the beacon at " + uri + " answered " + response.statusCode());
                }
                byte[] bytes = in.readNBytes(MAX_DOCUMENT_BYTES + 1);
                if (bytes.length > MAX_DOCUMENT_BYTES) {
                    throw new IllegalArgumentException("the beacon document at " + uri + " is over 64 KiB");
                }
                return BeaconDocument.parse(bytes);
            }
        } catch (IOException e) {
            throw new IllegalArgumentException("cannot read a beacon document at " + uri + ": " + e.getMessage(), e);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("interrupted", e);
        }
    }

    private static URI documentUri(String url) {
        if (url == null || url.isBlank()) {
            throw new IllegalArgumentException("give the beacon's URL");
        }
        URI uri;
        try {
            uri = URI.create(url.strip());
        } catch (IllegalArgumentException e) {
            throw new IllegalArgumentException("not a URL: " + url);
        }
        if (!"http".equals(uri.getScheme()) && !"https".equals(uri.getScheme()) || uri.getHost() == null) {
            throw new IllegalArgumentException("a beacon URL is http:// or https://, not " + url);
        }
        String path = uri.getPath() == null ? "" : uri.getPath();
        return path.isEmpty() || path.equals("/") ? uri.resolve(BeaconDocument.WELL_KNOWN) : uri;
    }

    private static BeaconDocument.Group pick(BeaconDocument document, String group) {
        List<BeaconDocument.Group> groups = document.groups();
        if (group == null || group.isBlank()) {
            if (groups.size() == 1) {
                return groups.get(0);
            }
            List<String> names = groups.stream().map(BeaconDocument.Group::name).toList();
            throw new IllegalArgumentException("the beacon lists " + names.size() + " groups " + names
                    + "; name the one to join");
        }
        return document.groupById(normalize(group)).or(() -> document.groupByName(group))
                .or(() -> document.groupById(group))
                .orElseThrow(() -> new IllegalArgumentException("the beacon lists no group " + group));
    }

    private static String normalize(String id) {
        return id.startsWith("aspace://") ? id : "aspace://" + id;
    }

    private static SignedGroupAdvertisement decode(String base64) {
        SignedGroupAdvertisement founding;
        try {
            founding = CODEC.fromWire(Base64.getDecoder().decode(base64.strip()), SignedGroupAdvertisement.class);
        } catch (RuntimeException e) {
            throw new IllegalArgumentException("not the base64 CBOR of a signed founding", e);
        }
        if (!GroupFounding.verify(founding)) {
            throw new IllegalArgumentException("the founding does not verify against its group id");
        }
        return founding;
    }

    private static String slug(String name) {
        String slug = name == null ? "" : name.toLowerCase(Locale.ROOT).replaceAll("[^a-z0-9-]+", "-")
                .replaceAll("^[^a-z]+|-+$", "");
        slug = slug.length() > 56 ? slug.substring(0, 56) : slug;
        return slug.isEmpty() ? "group" : slug;
    }

    /**
     * A shared file's name: a relative path, as the file-share convention and Desktop take it
     * ({@code notes/a.bin}): {@code /}-separated parts, none empty, {@code .}, or {@code ..}, each at most
     * 200 characters, with no backslash or control character, at most 950 in all.
     */
    static String checkName(String name) {
        String file = name == null ? "" : name.strip();
        boolean bad = file.isEmpty() || file.length() > 950 || file.chars().anyMatch(c -> c < 0x20 || c == 0x7f || c == '\\');
        for (String part : file.split("/", -1)) {
            bad |= part.isEmpty() || part.equals(".") || part.equals("..") || part.length() > 200;
        }
        if (bad) {
            throw new IllegalArgumentException("a file name is a relative path: '/'-separated parts, none empty, '.' or"
                    + " '..', each at most 200 characters, with no backslash or control character: '" + name + "'");
        }
        return file;
    }
}
