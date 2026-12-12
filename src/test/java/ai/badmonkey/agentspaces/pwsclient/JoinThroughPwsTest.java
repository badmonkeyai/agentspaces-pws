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
package ai.badmonkey.agentspaces.pwsclient;

import ai.badmonkey.agentspaces.agent.AgentSpaces;
import ai.badmonkey.agentspaces.api.space.Lease;
import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.api.space.Template;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.peering.node.PeerNode;
import ai.badmonkey.agentspaces.pws.Pws;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.SpringBootConfiguration;
import org.springframework.boot.autoconfigure.EnableAutoConfiguration;
import org.springframework.context.ConfigurableApplicationContext;

import java.net.ServerSocket;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Optional;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * A Spring Boot starter peer that knows only the home group's id and the PWS's beacon URL joins
 * the home group through the beacon document (agentspaces-pws.md phase 0, PWS-A-02, PWS-A-06),
 * and an entry it writes reaches the PWS.
 */
class JoinThroughPwsTest {

    /** The entry the client writes. */
    public record Ping(String text) {
    }

    /** A plain starter application in a package the PWS does not scan. */
    @SpringBootConfiguration
    @EnableAutoConfiguration
    static class Client {
    }

    @TempDir
    Path dir;

    @Test
    void aStarterPeerJoinsHomeByIdThroughTheBeaconDocumentAndItsEntryReachesThePws() throws Exception {
        int pwsPeer = freePort();
        try (Pws.Running pws = Pws.start("--pws.directory=" + dir.resolve("pws"), "--pws.http.port=0",
                "--pws.peer.port=" + pwsPeer, "--pws.address-file=" + dir.resolve("pws.json"),
                "--pws.console.port=" + freePort())) {
            AgentSpaces pwsFleet = pws.context().getBean(AgentSpaces.class);
            String home = "aspace://" + pwsFleet.group("home").id().value();

            try (ConfigurableApplicationContext client = new SpringApplication(Client.class).run(
                    "--spring.main.web-application-type=none",
                    "--spring.main.banner-mode=off",
                    "--agentspaces.keystore=" + dir.resolve("client-keys"),
                    "--agentspaces.bind=127.0.0.1:" + freePort(),
                    "--agentspaces.security.profile=dev-local",
                    "--agentspaces.groups[0].name=home",
                    "--agentspaces.groups[0].join=" + home,
                    "--agentspaces.groups[0].spaces[0].name=harness-notes",
                    "--agentspaces.groups[0].bootstrap.order=url",
                    "--agentspaces.groups[0].bootstrap.url=" + pws.url() + "/.well-known/agentspaces/beacon.json",
                    "--agentspaces.groups[0].bootstrap.url-allow-plain=true",
                    "--agentspaces.groups[0].bootstrap.url-allow-private=true")) {
                PeerIdentity clientPeer = client.getBean(PeerIdentity.class);
                PeerNode pwsNode = pws.context().getBean(PeerNode.class);
                long deadline = System.nanoTime() + Duration.ofSeconds(20).toNanos();
                // fm: (a) hang guard, 20 s for a loopback join (policy)
                while (pwsNode.groups().iterator().next().membership().allMembers().stream()
                        .noneMatch(m -> m.id().equals(clientPeer.peerId())) && System.nanoTime() < deadline) {
                    Thread.sleep(50);
                }
                assertThat(pwsNode.groups().iterator().next().membership().allMembers())
                        .as("the PWS sees the client in home").anyMatch(m -> m.id().equals(clientPeer.peerId()));

                Space notes = client.getBean(AgentSpaces.class).group("home").space("harness-notes");
                notes.write(new Ping("hello from a client"), Lease.of(Duration.ofMinutes(5)));
                Space pwsNotes = pwsFleet.group("home").space("harness-notes");
                Optional<Ping> seen = pwsNotes.read(Template.of(Ping.class), Duration.ofSeconds(20));
                assertThat(seen).map(Ping::text).contains("hello from a client");
            }
        }
    }

    private static int freePort() throws Exception {
        try (ServerSocket socket = new ServerSocket(0, 0, java.net.InetAddress.getLoopbackAddress())) {
            return socket.getLocalPort();
        }
    }
}
