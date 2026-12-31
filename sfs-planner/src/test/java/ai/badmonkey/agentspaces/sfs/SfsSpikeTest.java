/*
 * Copyright 2026 Bad Monkey, Inc.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     https://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package ai.badmonkey.agentspaces.sfs;

import ai.badmonkey.agentspaces.api.ad.AgentCard;
import ai.badmonkey.agentspaces.api.ad.GroupAdvertisement;
import ai.badmonkey.agentspaces.api.ad.PeerAdvertisement;
import ai.badmonkey.agentspaces.api.space.ConflictStrategyType;
import ai.badmonkey.agentspaces.api.space.Lease;
import ai.badmonkey.agentspaces.api.space.Template;
import ai.badmonkey.agentspaces.common.codec.CborCodec;
import ai.badmonkey.agentspaces.common.id.GroupId;
import ai.badmonkey.agentspaces.discovery.AdCache;
import ai.badmonkey.agentspaces.discovery.DiscoveryService;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.peering.membership.GroupMembership;
import ai.badmonkey.agentspaces.peering.node.GroupRuntime;
import ai.badmonkey.agentspaces.peering.node.PeerNode;
import ai.badmonkey.agentspaces.peering.transport.TcpTransport;
import ai.badmonkey.agentspaces.sfs.planner.Planner;
import ai.badmonkey.agentspaces.sfs.sme.Sme;
import ai.badmonkey.agentspaces.space.replicated.ReplicatedSpace;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;
import org.junit.jupiter.api.io.TempDir;

import java.io.IOException;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.time.InstantSource;
import java.util.List;
import java.util.Set;
import java.util.stream.Collectors;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * Phase 0's spike (pws-sfs-planner.md §8): the child's two peers join a home group, each enrolls its agent with a
 * card, and the planner gets the SME's answer through the SME's card. The home peer stands in for the PWS: a
 * plain peer holding the {@code plans} space.
 */
class SfsSpikeTest {

    private static final String FOUNDING = "sfs-spike-v1";

    /** PSP-PK-04: both agents are in the group, with cards, within 10 s of the child's start. */
    private static final Duration ENROLL_BUDGET = Duration.ofSeconds(10);

    private record Home(PeerNode node, ReplicatedSpace plans, DiscoveryService discovery) implements AutoCloseable {
        @Override
        public void close() {
            plans.close();
            node.close();
        }
    }

    private static Home startHome(int port) throws Exception {
        PeerIdentity identity = PeerIdentity.generate();
        PeerNode node = PeerNode.builder(identity).build();
        node.listen(new TcpTransport(), "127.0.0.1:" + port);
        GroupId groupId = GroupId.fromFounding(FOUNDING.getBytes(StandardCharsets.UTF_8));
        GroupAdvertisement group = new GroupAdvertisement("aspace://" + groupId.value(),
                PeerIdentity.generate().peerId(), groupId, Instant.EPOCH, Duration.ofDays(365),
                Sfs.GROUP, GroupAdvertisement.MembershipPolicy.OPEN,
                ConflictStrategyType.LEASE_RACE, GroupAdvertisement.GossipParameters.defaults());
        GroupRuntime runtime = node.joinGroup(group,
                new GroupMembership.Config(Duration.ofSeconds(30), Duration.ofSeconds(2), 2),
                List.<PeerAdvertisement.Endpoint>of());
        CborCodec codec = CborCodec.defaultCodec();
        DiscoveryService discovery = new DiscoveryService(runtime, new AdCache(codec, InstantSource.system()), codec,
                identity.peerId());
        ReplicatedSpace plans = ReplicatedSpace.builder(runtime, Sfs.PLANS, identity, "home")
                .settleWindow(Duration.ofMillis(100))
                .build();
        node.startTicking(Duration.ofMillis(200));
        return new Home(node, plans, discovery);
    }

    private static int freePort() throws IOException {
        try (ServerSocket socket = new ServerSocket(0, 50, InetAddress.getLoopbackAddress())) {
            return socket.getLocalPort();
        }
    }

    private static Set<String> cardNames(Home home) {
        return home.discovery().find(AgentCard.class, card -> true).stream()
                .map(card -> card.agent().localName()).collect(Collectors.toSet());
    }

    /**
     * The child's peers dial out only (§6.10), so the planner reaches the SME's card, and the SME the planner's
     * request, through home.
     */
    @Test
    @Timeout(180)
    void bothAgentsEnrollAndThePlannerAsksTheSmeThroughItsCard(@TempDir Path dir) throws Exception {
        int port = freePort();
        try (Home home = startHome(port)) {
            long started = System.nanoTime();
            try (Sfs.Running sfs = Sfs.start(new Sfs.Options(null, null, FOUNDING, "127.0.0.1:" + port, dir, false,
                    List.of()))) {
                long deadline = started + Duration.ofSeconds(60).toNanos();
                while (!cardNames(home).containsAll(Set.of(Planner.NAME, Sme.NAME)) && System.nanoTime() < deadline) {
                    Thread.sleep(50);
                }
                Duration enrolled = Duration.ofNanos(System.nanoTime() - started);
                System.out.println("sfs spike: both cards at home " + enrolled.toMillis() + " ms after start");
                assertThat(cardNames(home)).as("cards at home").contains(Planner.NAME, Sme.NAME);
                assertThat(enrolled).as("PSP-PK-04").isLessThanOrEqualTo(ENROLL_BUDGET);

                List<AgentCard> cards = home.discovery().find(AgentCard.class,
                        card -> Set.of(Planner.NAME, Sme.NAME).contains(card.agent().localName()));
                assertThat(cards.stream().map(AgentCard::issuer).distinct()).as("two peers, two issuers").hasSize(2);

                home.plans().write(new PlanRequest("m-1", "srad/x.md", List.of(
                        "records: Status.java, Mission.java",
                        "docs: pws-usage.md",
                        "resident: Status.java, resident.rs")), Lease.of(Duration.ofMinutes(5)));
                long answerBy = System.nanoTime() + Duration.ofSeconds(60).toNanos();
                List<PlanReply> replies = List.of();
                while (replies.isEmpty() && System.nanoTime() < answerBy) {
                    Thread.sleep(100);
                    replies = home.plans().readAll(Template.of(PlanReply.class), 10);
                }
                assertThat(replies).as("the planner answered").hasSize(1);
                PlanReply reply = replies.get(0);
                assertThat(reply.note()).isNull();
                assertThat(reply.advisedBy()).startsWith(Sme.NAME + "@");
                assertThat(reply.parallel()).containsExactly("1,2", "3");
                assertThat(reply.ordered()).containsExactly("1->3: both change Status.java");
            }
        }
    }

    /** The SME's phase 0 rule, without the fabric. */
    @Test
    void theSmeOrdersStepsThatShareAFile() {
        OrderAdvice advice = Sme.adviseFor(new PlanDraft("m", List.of("a: X.java", "b: Y.java", "c: X.java, Z.java",
                "d: Z.java")));
        assertThat(advice.parallel()).containsExactly("1,2", "3", "4");
        assertThat(advice.ordered()).containsExactly("1->3: both change X.java", "3->4: both change Z.java");
        assertThat(advice.basis()).isEqualTo("rules");
    }
}
