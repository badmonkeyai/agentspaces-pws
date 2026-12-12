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
import ai.badmonkey.agentspaces.api.ad.CredentialRevocation;
import ai.badmonkey.agentspaces.beacon.BeaconDocumentSource;
import ai.badmonkey.agentspaces.bootstrap.BeaconDocument;
import ai.badmonkey.agentspaces.common.crypto.Ed25519;
import ai.badmonkey.agentspaces.common.id.GroupId;
import ai.badmonkey.agentspaces.common.id.PeerId;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.peering.node.JoinCredentials;

import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.time.InstantSource;
import java.util.ArrayList;
import java.util.Base64;
import java.util.HexFormat;
import java.util.List;
import java.util.Optional;
import java.util.function.Predicate;

/**
 * Who may join the PWS's groups, and from where (agentspaces-pws.md section 3.5, PWS-N-01 to
 * PWS-N-10): invite keys and join requests for the {@code invite} groups the PWS founded, the local
 * invites its own clients use, the beacon documents a network peer and an invitee read, and the
 * exposure the developer sets.
 */
final class PwsAccess {

    static final Duration DEFAULT_EXPIRY = Duration.ofDays(7);
    static final Duration MAX_EXPIRY = Duration.ofDays(90);
    static final Duration LOCAL_EXPIRY = Duration.ofDays(3650);
    private static final System.Logger LOG = System.getLogger(PwsAccess.class.getName());

    private final AgentSpaces fleet;
    private final PeerIdentity identity;
    private final FoundingStore foundings;
    private final Invites invites;
    private final JoinRequests requests;
    private final BeaconDocumentSource beacon;
    private final PwsLog log;
    private final PwsDirectory directory;
    private final NetworkPlan plan;
    private final InstantSource clock;
    private final Duration ttl;

    PwsAccess(AgentSpaces fleet, PeerIdentity identity, FoundingStore foundings, Invites invites, JoinRequests requests,
              BeaconDocumentSource beacon, PwsLog log, PwsDirectory directory, NetworkPlan plan, InstantSource clock,
              Duration ttl) {
        this.fleet = fleet;
        this.identity = identity;
        this.foundings = foundings;
        this.invites = invites;
        this.requests = requests;
        this.beacon = beacon;
        this.log = log;
        this.directory = directory;
        this.plan = plan;
        this.clock = clock;
        this.ttl = ttl;
    }

    NetworkPlan plan() {
        return plan;
    }

    /** An {@code invite} group this PWS founded, by its key. */
    FoundingStore.Founded inviteGroup(String key) {
        String id = key.startsWith("aspace://") ? key : "aspace://" + key;
        return foundings.all().stream().filter(f -> f.id().equals(id)).findFirst()
                .filter(f -> f.admission() == Admission.INVITE)
                .orElseThrow(() -> new IllegalArgumentException("the PWS founded no invite group " + id));
    }

    /** The host an invitee's client reaches this PWS's HTTP server at. */
    String inviteHost(int loopbackHttpPort) {
        return plan.network() ? plan.bound().getHostAddress() + ":" + plan.exposure().httpPort()
                : "127.0.0.1:" + loopbackHttpPort;
    }

    /** A new invite key for an invite group, with a label and an expiry (PWS-N-04). */
    Minted mint(String key, String label, Duration expiry, int loopbackHttpPort) {
        FoundingStore.Founded group = inviteGroup(key);
        Duration valid = expiry == null ? DEFAULT_EXPIRY : expiry;
        if (valid.isNegative() || valid.isZero() || valid.compareTo(MAX_EXPIRY) > 0) {
            throw new IllegalArgumentException("an invite lasts from a day to 90 days");
        }
        String text = label == null || label.isBlank() ? "invite" : label.strip();
        if (text.length() > 64) {
            throw new IllegalArgumentException("a label is at most 64 characters");
        }
        Invites.Invite invite = create(group, text, valid, false);
        log.write("invite.minted", group.id(), identity.peerId().value(), "invite \"" + text + "\" for " + group.name(),
                java.util.Map.of("code", invite.code()));
        return minted(invite, loopbackHttpPort);
    }

    /** The key and the link of an invite. */
    record Minted(Invites.Invite invite, String key, String url) {
    }

    Minted minted(Invites.Invite invite, int loopbackHttpPort) {
        InviteKeys.Secret secret = invite.secret();
        String host = inviteHost(loopbackHttpPort);
        return new Minted(invite, InviteKeys.compact(secret, invite.delegation(), host),
                InviteKeys.url(secret, invite.delegation(), "http", host));
    }

    private Invites.Invite create(FoundingStore.Founded group, String label, Duration valid, boolean local) {
        InviteKeys.Secret secret = InviteKeys.random();
        Instant now = clock.instant();
        String delegation = JoinCredentials.delegate(identity, groupId(group.id()), secret.invitePublic(),
                now.plus(valid), label);
        Invites.Invite invite = new Invites.Invite(secret.code(), group.name(), group.id(), label, now, now.plus(valid),
                HexFormat.of().formatHex(secret.secret()), delegation, false, local);
        invites.add(invite);
        return invite;
    }

    List<Invites.Invite> invitesOf(String key) {
        FoundingStore.Founded group = inviteGroup(key);
        return invites.all().stream().filter(i -> i.groupId().equals(group.id())).toList();
    }

    /**
     * Issues again every revocation the PWS recorded (PWS-N-05, PWS-N-10): the core keeps revocations for
     * the life of a process, and the PWS restarts its context on every group or exposure change, so a
     * revoked invite key or approval would admit again after a restart without this.
     */
    void reapplyRevocations() {
        for (Invites.Invite invite : invites.all()) {
            if (invite.revoked()) {
                try {
                    fleet.group(invite.group()).runtime().revokeDelegation(invite.delegation(),
                            CredentialRevocation.PRIVILEGE_WITHDRAWN);
                } catch (RuntimeException gone) {
                    LOG.log(System.Logger.Level.DEBUG, "the group of revoked invite {0} is gone", invite.code());
                }
            }
        }
        for (JoinRequests.Request request : requests.all()) {
            if (request.status().equals("revoked") && !request.credential().isEmpty()) {
                try {
                    fleet.group(request.group()).runtime().revokeJoinCredential(request.credential(),
                            CredentialRevocation.PRIVILEGE_WITHDRAWN);
                } catch (RuntimeException gone) {
                    LOG.log(System.Logger.Level.DEBUG, "the group of revoked approval {0} is gone", request.id());
                }
            }
        }
    }

    /** Revokes a key: its delegation admits nobody from now on, and its document is gone (PWS-N-05). */
    Invites.Invite revokeInvite(String code) {
        Invites.Invite invite = invites.revoke(code)
                .orElseThrow(() -> new IllegalArgumentException("no live invite " + code));
        fleet.group(invite.group()).runtime().revokeDelegation(invite.delegation(), CredentialRevocation.PRIVILEGE_WITHDRAWN);
        log.write("invite.revoked", invite.groupId(), identity.peerId().value(),
                "invite \"" + invite.label() + "\" revoked", java.util.Map.of("code", invite.code()));
        return invite;
    }

    /**
     * Writes {@code local/<group>.invite} for every invite group, minting the local invite once
     * (PWS-N-09): the developer's own clients join with it, and no other user can read it.
     */
    void writeLocalInvites(int loopbackHttpPort) {
        Path local = OwnerFiles.directory(directory.root().resolve("local"));
        for (FoundingStore.Founded group : foundings.all()) {
            if (group.admission() != Admission.INVITE) {
                continue;
            }
            Invites.Invite invite = invites.all().stream()
                    .filter(i -> i.local() && i.groupId().equals(group.id()) && i.live(clock.instant())).findFirst()
                    .orElseGet(() -> create(group, Invites.LOCAL_LABEL, LOCAL_EXPIRY, true));
            InviteKeys.Secret secret = invite.secret();
            OwnerFiles.write(local.resolve(group.name() + ".invite"),
                    InviteKeys.compact(secret, invite.delegation(), "127.0.0.1:" + loopbackHttpPort) + "\n");
        }
    }

    /** A request to join an invite group (PWS-N-06), checked before it is filed. */
    JoinRequests.Request request(String groupKey, String peer, String publicKey, String name, String note,
                                 String source) {
        FoundingStore.Founded group = inviteGroup(groupKey);
        byte[] raw;
        try {
            raw = Base64.getDecoder().decode(publicKey == null ? "" : publicKey.strip());
        } catch (IllegalArgumentException e) {
            throw new IllegalArgumentException("publicKey is the raw 32-byte Ed25519 key in base64");
        }
        if (raw.length != Ed25519.RAW_PUBLIC_KEY_LENGTH) {
            throw new IllegalArgumentException("publicKey is the raw 32-byte Ed25519 key in base64");
        }
        if (peer == null || !PeerId.fromPublicKey(raw).value().equals(peer.strip())) {
            throw new IllegalArgumentException("the PeerID is not the one the public key names");
        }
        JoinRequests.Request request = requests.submit(group.id(), group.name(), peer.strip(),
                Base64.getEncoder().encodeToString(raw), name, note, source);
        log.write("join.requested", group.id(), request.peer(), "join request from "
                + (request.name().isEmpty() ? "a peer" : request.name()) + " (" + request.code() + ")",
                java.util.Map.of("source", source));
        return request;
    }

    /** Approves a pending request: a founder-signed credential that admits that one peer (PWS-N-07). */
    synchronized JoinRequests.Request approve(String id) {
        JoinRequests.Request request = requests.get(id).orElseThrow(() -> new IllegalArgumentException("no request " + id));
        if (!request.status().equals("pending")) {
            throw new IllegalStateException("the request is " + request.status());
        }
        String credential = JoinCredentials.issue(identity, groupId(request.groupId()), PeerId.of(request.peer()));
        JoinRequests.Request approved = requests.update(id, "approved", credential, "");
        log.write("join.approved", request.groupId(), request.peer(), "approved " + request.peer() + " ("
                + request.code() + ")", java.util.Map.of());
        return approved;
    }

    synchronized JoinRequests.Request deny(String id, String reason) {
        JoinRequests.Request request = requests.get(id).orElseThrow(() -> new IllegalArgumentException("no request " + id));
        if (!request.status().equals("pending")) {
            throw new IllegalStateException("the request is " + request.status());
        }
        String why = reason == null ? "" : reason.strip();
        JoinRequests.Request denied = requests.update(id, "denied", "", why.length() > 280 ? why.substring(0, 280) : why);
        log.write("join.denied", request.groupId(), request.peer(), "denied " + request.peer(), java.util.Map.of());
        return denied;
    }

    /** Takes back an approval: the credential admits nobody from now on (PWS-N-10). */
    synchronized JoinRequests.Request revokeApproval(String id) {
        JoinRequests.Request request = requests.get(id).orElseThrow(() -> new IllegalArgumentException("no request " + id));
        if (!request.status().equals("approved")) {
            throw new IllegalStateException("the request is " + request.status());
        }
        fleet.group(request.group()).runtime().revokeJoinCredential(request.credential(),
                CredentialRevocation.PRIVILEGE_WITHDRAWN);
        log.write("join.revoked", request.groupId(), request.peer(), "revoked " + request.peer(), java.util.Map.of());
        return requests.update(id, "revoked", request.credential(), "revoked");
    }

    List<JoinRequests.Request> requests() {
        return requests.all();
    }

    Optional<JoinRequests.Request> requestById(String id) {
        return requests.get(id);
    }

    /** The beacon document for a network peer: only the seeds it can dial, the TLS listener's. */
    BeaconDocument networkDocument() {
        return resigned(beacon.get(), seed -> "tls".equals(seed.transport()), null, null);
    }

    /** The document an invite key points to: its group, the seeds, and the delegation (PWS-N-04). */
    Optional<BeaconDocument> inviteDocument(String code, boolean network) {
        Instant now = clock.instant();
        return invites.byCode(code).filter(i -> i.live(now)).map(invite -> resigned(beacon.get(),
                network ? seed -> "tls".equals(seed.transport()) : seed -> true, invite.groupId(), invite.delegation()));
    }

    private BeaconDocument resigned(BeaconDocument base, Predicate<BeaconDocument.Seed> keep, String onlyGroup,
                                    String invite) {
        List<BeaconDocument.Group> groups = new ArrayList<>();
        for (BeaconDocument.Group g : base.groups()) {
            if (onlyGroup != null && !onlyGroup.equals(g.id())) {
                continue;
            }
            groups.add(new BeaconDocument.Group(g.name(), g.id(), g.founding(), g.seeds().stream().filter(keep).toList(),
                    g.wire(), g.multicast(), g.parameters(), invite != null ? invite : g.invite()));
        }
        return BeaconDocument.signed(identity, clock.instant(), ttl, groups);
    }

    /** Saves a new exposure; the change applies at the restart the caller asks for. */
    Runnable setExposure(Exposure next) {
        if (next.network()) {
            next.bindAddress(); // refuses an address the machine does not have, before anything is written
        }
        Exposure previous = Exposure.read(directory.root(), next.peerPort(), next.httpPort());
        next.write(directory.root());
        log.write("exposure.changed", null, identity.peerId().value(), "exposure: " + next.mode()
                + (next.network() ? " on " + next.address() + " for " + next.allow() : ""), java.util.Map.of());
        return () -> previous.write(directory.root());
    }

    private static GroupId groupId(String id) {
        return GroupId.of(id.startsWith("aspace://") ? id.substring("aspace://".length()) : id);
    }

    static void warn(String message) {
        LOG.log(System.Logger.Level.WARNING, message);
    }
}
