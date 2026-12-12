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

import ai.badmonkey.agentspaces.bootstrap.BeaconDocument;
import ai.badmonkey.agentspaces.identity.FileKeystore;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.peering.node.JoinCredentials;
import ai.badmonkey.agentspaces.pwsclient.ClientPeer;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.springframework.context.ConfigurableApplicationContext;

import java.io.IOException;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermissions;
import java.time.Duration;
import java.util.Base64;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

/** Phase 2n (agentspaces-pws.md): join requests and approval, invite keys, and network exposure. */
class PwsAccessTest {

    private static final HttpClient HTTP = HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(2)).build();
    private static final ObjectMapper JSON = new ObjectMapper();

    @TempDir
    Path dir;

    private Pws.Running pws;
    private String url;
    private String token;

    private void start(String... extra) throws Exception {
        java.util.List<String> args = new java.util.ArrayList<>(java.util.List.of(
                "--pws.directory=" + dir.resolve("pws"), "--pws.http.port=0",
                "--pws.peer.port=" + ClientPeer.freePort(), "--pws.address-file=" + dir.resolve("pws.json"),
                "--pws.console.port=" + ClientPeer.freePort()));
        args.addAll(java.util.List.of(extra));
        pws = Pws.start(args.toArray(String[]::new));
        url = pws.url();
        token = Files.readString(dir.resolve("pws/token")).strip();
    }

    @Test
    void aPeerAsksToJoinAnInviteGroupIsApprovedJoinsAndLosesItWhenTheApprovalIsRevoked() throws Exception {
        start();
        try {
            String team = found("team");
            String teamKey = team.substring("aspace://".length());
            Path local = dir.resolve("pws/local/team.invite");
            assertThat(Files.readString(local)).startsWith("aspace-inv1-").contains("@127.0.0.1:");
            assertThat(PosixFilePermissions.toString(Files.getPosixFilePermissions(local))).isEqualTo("rw-------");

            PeerIdentity requester = FileKeystore.loadOrCreate(dir.resolve("req-keys"));
            String publicKey = Base64.getEncoder().encodeToString(requester.rawPublicKey());
            HttpResponse<String> asked = post("/pws/join/requests", "{\"group\":\"" + team + "\",\"peer\":\""
                    + requester.peerId().value() + "\",\"publicKey\":\"" + publicKey + "\",\"name\":\"laptop\"}", false);
            assertThat(asked.statusCode()).as(asked.body()).isEqualTo(202);
            JsonNode request = JSON.readTree(asked.body());
            assertThat(request.path("status").asText()).isEqualTo("pending");
            assertThat(request.path("code").asText()).isEqualTo(InviteKeys.verificationCode(requester.rawPublicKey()));
            String id = request.path("id").asText();

            PeerIdentity other = PeerIdentity.generate();
            assertThat(post("/pws/join/requests", "{\"group\":\"" + team + "\",\"peer\":\"" + other.peerId().value()
                    + "\",\"publicKey\":\"" + publicKey + "\"}", false).statusCode()).as("key and PeerID differ").isEqualTo(400);
            String home = get("groups").get(0).path("id").asText();
            assertThat(post("/pws/join/requests", "{\"group\":\"" + home + "\",\"peer\":\"" + requester.peerId().value()
                    + "\",\"publicKey\":\"" + publicKey + "\"}", false).statusCode()).as("home is open").isEqualTo(400);

            assertThat(get("join-requests").toString()).contains(id).contains("\"name\":\"laptop\"");
            assertThat(publicGet("/pws/join/requests/" + id).path("credential").isMissingNode()).isTrue();
            assertThat(post("/pws/api/v1/join-requests/" + id + "/approve", null, true).statusCode()).isEqualTo(200);
            JsonNode approved = publicGet("/pws/join/requests/" + id);
            assertThat(approved.path("status").asText()).isEqualTo("approved");
            String credential = approved.path("credential").asText();
            assertThat(credential).isNotBlank();

            String document = url + BeaconDocument.WELL_KNOWN;
            try (ConfigurableApplicationContext stranger = ClientPeer.join(dir.resolve("stranger-keys"), document, team,
                    "dev-local")) {
                refused(stranger, teamKey);
            }
            try (ConfigurableApplicationContext client = ClientPeer.join(dir.resolve("req-keys"), document, team,
                    "dev-local", "--agentspaces.groups[0].join-credential=" + credential)) {
                await(() -> get("groups/" + teamKey + "/members").toString().contains(requester.peerId().value()));

                assertThat(post("/pws/api/v1/join-requests/" + id + "/revoke", null, true).statusCode()).isEqualTo(200);
                assertThat(publicGet("/pws/join/requests/" + id).path("status").asText()).isEqualTo("revoked");
                await(() -> !get("groups/" + teamKey + "/members").toString().contains(requester.peerId().value()));
            }
            assertThat(get("log?kind=join").toString()).contains("join.requested").contains("join.approved")
                    .contains("join.revoked");
        } finally {
            pws.close();
        }
    }

    @Test
    void anInviteKeyAdmitsWhoeverRedeemsItUntilItIsRevoked() throws Exception {
        start();
        try {
            String crew = found("crew");
            String crewKey = crew.substring("aspace://".length());
            HttpResponse<String> minted = post("/pws/api/v1/groups/" + crewKey + "/invites",
                    "{\"label\":\"weekend\",\"days\":1}", true);
            assertThat(minted.statusCode()).as(minted.body()).isEqualTo(201);
            JsonNode invite = JSON.readTree(minted.body());
            String key = invite.path("key").asText();
            String code = invite.path("code").asText();
            assertThat(key).startsWith("aspace-inv1-" + code + "-").endsWith(url.substring("http://".length()));
            assertThat(invite.path("url").asText()).contains("/j/" + code + "#");

            BeaconDocument document = BeaconDocument.parse(HTTP.send(HttpRequest.newBuilder(URI.create(url + "/j/" + code))
                    .build(), HttpResponse.BodyHandlers.ofByteArray()).body());
            assertThat(document.verifies()).isTrue();
            BeaconDocument.Group group = document.groups().get(0);
            assertThat(group.id()).isEqualTo(crew);
            assertThat(group.invite()).isNotBlank();

            // What a client does with the key: the secret gives the invite signing key, which signs a credential.
            String[] parts = key.substring("aspace-inv1-".length(), key.indexOf('@')).split("-");
            InviteKeys.Secret secret = InviteKeys.derive(InviteKeys.base32Decode(parts[1]));
            assertThat(secret.code()).isEqualTo(code);
            String delegation = Base64.getEncoder().encodeToString(InviteKeys.base32Decode(parts[2]));
            assertThat(delegation).isEqualTo(group.invite());
            PeerIdentity guest = FileKeystore.loadOrCreate(dir.resolve("guest-keys"));
            String credential = JoinCredentials.issueDelegated(delegation, secret.inviteKey().getPrivate(), guest.peerId());

            String beacon = url + BeaconDocument.WELL_KNOWN;
            assertThat(get("groups/" + crewKey + "/invites").toString()).contains("weekend").contains("this machine");
            try (ConfigurableApplicationContext client = ClientPeer.join(dir.resolve("guest-keys"), beacon, crew,
                    "dev-local", "--agentspaces.groups[0].join-credential=" + credential)) {
                await(() -> get("groups/" + crewKey + "/members").toString().contains(guest.peerId().value()));

                assertThat(send("DELETE", "/pws/api/v1/invites/" + code).statusCode()).isEqualTo(200);
                assertThat(HTTP.send(HttpRequest.newBuilder(URI.create(url + "/j/" + code)).build(),
                        HttpResponse.BodyHandlers.discarding()).statusCode()).isEqualTo(404);
                await(() -> !get("groups/" + crewKey + "/members").toString().contains(guest.peerId().value()));
            }
            PeerIdentity late = FileKeystore.loadOrCreate(dir.resolve("late-keys"));
            String lateCredential = JoinCredentials.issueDelegated(delegation, secret.inviteKey().getPrivate(), late.peerId());
            try (ConfigurableApplicationContext latecomer = ClientPeer.join(dir.resolve("late-keys"), beacon, crew,
                    "dev-local", "--agentspaces.groups[0].join-credential=" + lateCredential)) {
                refused(latecomer, crewKey);
            }
            // A restart in place (any group change) rebuilds every group; the revocation must survive it
            // (the adversarial review found the core keeps revocations only for the life of a process).
            found("after");
            PeerIdentity later = FileKeystore.loadOrCreate(dir.resolve("later-keys"));
            String laterCredential = JoinCredentials.issueDelegated(delegation, secret.inviteKey().getPrivate(), later.peerId());
            try (ConfigurableApplicationContext afterRestart = ClientPeer.join(dir.resolve("later-keys"), beacon, crew,
                    "dev-local", "--agentspaces.groups[0].join-credential=" + laterCredential)) {
                refused(afterRestart, crewKey);
            }
        } finally {
            pws.close();
        }
    }

    /**
     * PWS-G-02: a second PWS joins an invite group by the key alone, appears in the group, shows the
     * member's channel and the console's space statistics, and rejoins after it restarts.
     */
    @Test
    void anotherPwsJoinsByTheInviteKeyAndRejoinsAfterARestart() throws Exception {
        start();
        Pws.Running second = null;
        try {
            String crew = found("crew");
            String crewKey = crew.substring("aspace://".length());
            HttpResponse<String> minted = post("/pws/api/v1/groups/" + crewKey + "/invites",
                    "{\"label\":\"other pws\",\"days\":1}", true);
            assertThat(minted.statusCode()).as(minted.body()).isEqualTo(201);
            String key = JSON.readTree(minted.body()).path("key").asText();

            String[] secondArgs = {"--pws.directory=" + dir.resolve("second"), "--pws.http.port=0",
                    "--pws.peer.port=" + ClientPeer.freePort(), "--pws.address-file=" + dir.resolve("second.json"),
                    "--pws.console.port=" + ClientPeer.freePort()};
            second = Pws.start(secondArgs);
            Other other = new Other(second.url(), Files.readString(dir.resolve("second/token")).strip());
            String secondPeer = other.get("status").path("peer").asText();
            assertThat(secondPeer).isNotBlank();

            assertThat(other.post("groups/join", "{\"invite\":\"not-a-key\",\"name\":\"crew\"}").statusCode())
                    .isEqualTo(400);
            HttpResponse<String> joined = other.post("groups/join", "{\"invite\":\"" + key + "\",\"name\":\"crew\"}");
            assertThat(joined.statusCode()).as(joined.body()).isEqualTo(202);
            await(() -> other.idle() && other.get("groups").toString().contains(crewKey));
            await(() -> get("groups/" + crewKey + "/members").toString().contains(secondPeer));

            JsonNode members = get("groups/" + crewKey + "/members");
            JsonNode row = null;
            for (JsonNode m : members) {
                if (m.path("peer").asText().equals(secondPeer)) {
                    row = m;
                }
            }
            assertThat(row).isNotNull();
            assertThat(row.path("channel").asText()).isNotBlank();
            JsonNode homeSpaces = get("groups/" + get("groups").get(0).path("key").asText() + "/spaces");
            assertThat(homeSpaces.get(0).has("written")).as(homeSpaces.toString()).isTrue();
            assertThat(homeSpaces.get(0).has("inProgress")).isTrue();

            // The join form is kept: after a restart the second PWS rejoins with the credential it signed.
            second.close();
            await(() -> !get("groups/" + crewKey + "/members").toString().contains(secondPeer));
            second = Pws.start(secondArgs);
            Other again = new Other(second.url(), other.token());
            await(() -> again.get("groups").toString().contains(crewKey));
            await(() -> get("groups/" + crewKey + "/members").toString().contains(secondPeer));
        } finally {
            if (second != null) {
                second.close();
            }
            pws.close();
        }
    }

    /** The second PWS's API. */
    private record Other(String url, String token) {

        JsonNode get(String route) throws Exception {
            return JSON.readTree(HTTP.send(HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/" + route))
                    .header("Authorization", "Bearer " + token).build(), HttpResponse.BodyHandlers.ofString()).body());
        }

        HttpResponse<String> post(String route, String json) throws Exception {
            return HTTP.send(HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/" + route))
                    .header("Authorization", "Bearer " + token).header("Content-Type", "application/json")
                    .POST(HttpRequest.BodyPublishers.ofString(json)).build(), HttpResponse.BodyHandlers.ofString());
        }

        boolean idle() {
            try {
                JsonNode status = get("status");
                return !status.path("restarting").asBoolean() && status.has("lastRestart");
            } catch (Exception restarting) {
                return false;
            }
        }
    }

    @Test
    void theHostCheckAndTheAllowListReadOnlyWhatTheySay() {
        assertThat(PwsHttp.loopbackHost("127.0.0.1:7670")).isTrue();
        assertThat(PwsHttp.loopbackHost("localhost")).isTrue();
        assertThat(PwsHttp.loopbackHost("[::1]:7670")).isTrue();
        assertThat(PwsHttp.loopbackHost("127.0.0.1.attacker.example")).as("a DNS name a rebinding page controls").isFalse();
        assertThat(PwsHttp.loopbackHost("127.evil:7670")).isFalse();
        for (String bad : new String[] {"10/8", "10.0.0.0/8/1", "192.168.1/24", "host.example/24"}) {
            org.assertj.core.api.Assertions.assertThatThrownBy(() -> Exposure.Cidr.parse(bad)).as(bad)
                    .isInstanceOf(IllegalArgumentException.class);
        }
        assertThat(Exposure.Cidr.parse("10.0.0.0/8").prefix()).isEqualTo(8);
    }

    @Test
    void onTheNetworkAPeerJoinsOverTlsFromAnAllowedRangeAndIsShutOutOfOthers() throws Exception {
        int netPeer = ClientPeer.freePort();
        int netHttp = ClientPeer.freePort();
        start("--pws.exposure.peer-port=" + netPeer, "--pws.exposure.http-port=" + netHttp);
        try {
            assertThat(post("/pws/api/v1/exposure", "{\"mode\":\"network\",\"address\":\"127.0.0.1\","
                    + "\"allow\":[\"127.0.0.1/32\"]}", true).statusCode()).isEqualTo(202);
            awaitIdle();
            JsonNode exposure = get("access").path("exposure");
            assertThat(exposure.path("bound").asText()).isEqualTo("127.0.0.1");
            String network = "http://127.0.0.1:" + netHttp;

            BeaconDocument document = BeaconDocument.parse(HTTP.send(HttpRequest.newBuilder(
                    URI.create(network + BeaconDocument.WELL_KNOWN)).build(), HttpResponse.BodyHandlers.ofByteArray()).body());
            assertThat(document.verifies()).isTrue();
            BeaconDocument.Group home = document.groupByName("home").orElseThrow();
            assertThat(home.seeds()).singleElement().satisfies(s -> {
                assertThat(s.transport()).isEqualTo("tls");
                assertThat(s.address()).isEqualTo("127.0.0.1:" + netPeer);
            });
            assertThat(HTTP.send(HttpRequest.newBuilder(URI.create(network + "/pws/api/v1/status"))
                    .header("Authorization", "Bearer " + token).build(), HttpResponse.BodyHandlers.discarding()).statusCode())
                    .as("the UI and the API stay on loopback").isEqualTo(404);
            assertThat(HTTP.send(HttpRequest.newBuilder(URI.create(network + "/")).build(),
                    HttpResponse.BodyHandlers.discarding()).statusCode()).isEqualTo(404);

            PeerIdentity remote = FileKeystore.loadOrCreate(dir.resolve("remote-keys"));
            String homeKey = home.id().substring("aspace://".length());
            try (ConfigurableApplicationContext client = ClientPeer.join(dir.resolve("remote-keys"),
                    network + BeaconDocument.WELL_KNOWN, home.id(), "mtls")) {
                await(() -> get("groups/" + homeKey + "/members").toString().contains(remote.peerId().value()));
            }

            assertThat(post("/pws/api/v1/exposure", "{\"mode\":\"network\",\"address\":\"127.0.0.1\","
                    + "\"allow\":[\"10.0.0.0/8\"]}", true).statusCode()).isEqualTo(202);
            awaitIdle();
            assertThatThrownBy(() -> HTTP.send(HttpRequest.newBuilder(URI.create(network + BeaconDocument.WELL_KNOWN))
                    .build(), HttpResponse.BodyHandlers.discarding())).as("closed to a source outside the ranges")
                    .isInstanceOf(IOException.class);
            try (Socket socket = new Socket()) {
                socket.connect(new InetSocketAddress("127.0.0.1", netPeer), 2000);
                socket.setSoTimeout(2000);
                assertThat(readOrReset(socket)).as("the peer port closes it before a byte").isEqualTo(-1);
            }

            assertThat(post("/pws/api/v1/exposure", "{\"mode\":\"loopback\"}", true).statusCode()).isEqualTo(202);
            awaitIdle();
            assertThatThrownBy(() -> new Socket("127.0.0.1", netPeer).close()).isInstanceOf(IOException.class);
            assertThat(get("log?kind=exposure").toString()).contains("exposure.changed").contains("exposure.network");
        } finally {
            pws.close();
        }
    }

    /**
     * A peer the PWS must not admit. The core reports no refused admission (no counter, no event, and
     * the refused peer gets no channel), so the check is a bounded window: the peer has started and is
     * dialing, and for 3 s the PWS does not list it, nor does it list the PWS.
     */
    private void refused(ConfigurableApplicationContext client, String groupKey) throws Exception {
        String pwsPeer = get("status").path("peer").asText();
        String peer = client.getBean(PeerIdentity.class).peerId().value();
        var node = client.getBean(ai.badmonkey.agentspaces.peering.node.PeerNode.class);
        long until = System.nanoTime() + Duration.ofSeconds(3).toNanos();
        // fm: (b) a bounded window for an absence, with no signal of the refusal to wait on
        while (System.nanoTime() < until) {
            assertThat(get("groups/" + groupKey + "/members").toString()).as("the PWS refuses " + peer)
                    .doesNotContain(peer);
            assertThat(node.groups().iterator().next().membership().allMembers()).as("nor is the PWS its member")
                    .noneMatch(m -> m.id().value().equals(pwsPeer));
            Thread.sleep(100);
        }
    }

    private static int readOrReset(Socket socket) {
        try {
            return socket.getInputStream().read();
        } catch (IOException reset) {
            return -1;
        }
    }

    private String found(String name) throws Exception {
        HttpResponse<String> founded = post("/pws/api/v1/groups", "{\"name\":\"" + name + "\",\"admission\":\"invite\"}", true);
        assertThat(founded.statusCode()).as(founded.body()).isEqualTo(202);
        awaitIdle();
        return JSON.readTree(founded.body()).path("id").asText();
    }

    private HttpResponse<String> post(String path, String json, boolean authed) throws Exception {
        HttpRequest.Builder request = HttpRequest.newBuilder(URI.create(url + path))
                .header("Content-Type", "application/json")
                .POST(json == null ? HttpRequest.BodyPublishers.ofString("{}") : HttpRequest.BodyPublishers.ofString(json));
        if (authed) {
            request.header("Authorization", "Bearer " + token);
        }
        return HTTP.send(request.build(), HttpResponse.BodyHandlers.ofString());
    }

    private HttpResponse<String> send(String method, String path) throws Exception {
        return HTTP.send(HttpRequest.newBuilder(URI.create(url + path)).header("Authorization", "Bearer " + token)
                .method(method, HttpRequest.BodyPublishers.noBody()).build(), HttpResponse.BodyHandlers.ofString());
    }

    private JsonNode get(String route) throws Exception {
        return JSON.readTree(HTTP.send(HttpRequest.newBuilder(URI.create(url + "/pws/api/v1/" + route))
                .header("Authorization", "Bearer " + token).build(), HttpResponse.BodyHandlers.ofString()).body());
    }

    private JsonNode publicGet(String path) throws Exception {
        return JSON.readTree(HTTP.send(HttpRequest.newBuilder(URI.create(url + path)).build(),
                HttpResponse.BodyHandlers.ofString()).body());
    }

    private void awaitIdle() throws Exception {
        await(() -> {
            try {
                JsonNode status = get("status");
                return !status.path("restarting").asBoolean() && status.has("lastRestart");
            } catch (IOException restarting) {
                return false;
            }
        });
        JsonNode last = get("status").path("lastRestart");
        assertThat(last.path("ok").asBoolean()).as(last.toString()).isTrue();
    }

    private static void await(Check check) throws Exception {
        long deadline = System.nanoTime() + Duration.ofSeconds(30).toNanos();
        while (!check.ok()) {
            if (System.nanoTime() > deadline) {
                throw new AssertionError("timed out after 30 s");
            }
            Thread.sleep(100);
        }
    }

    @FunctionalInterface
    private interface Check {
        boolean ok() throws Exception;
    }
}
