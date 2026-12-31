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

import org.springframework.boot.SpringApplication;
import org.springframework.boot.SpringBootConfiguration;
import org.springframework.boot.autoconfigure.EnableAutoConfiguration;
import org.springframework.context.ConfigurableApplicationContext;

import java.net.ServerSocket;
import java.nio.file.Path;

/** A plain Spring Boot starter peer, in a package the PWS does not scan, that joins a group through a beacon URL. */
@SpringBootConfiguration
@EnableAutoConfiguration
public class ClientPeer {

    /** The harness records' names, as a harness session's peer uses them. */
    @org.springframework.context.annotation.Bean
    ai.badmonkey.agentspaces.api.spi.SchemaRegistry harnessSchemas() {
        return new ai.badmonkey.agentspaces.harness.records.HarnessSchemas();
    }

    /** Starts one with the home group's harness spaces, joined by id through the PWS's beacon document. */
    public static ConfigurableApplicationContext join(Path keys, String pwsUrl, String groupId) throws Exception {
        return join(keys, pwsUrl + "/.well-known/agentspaces/beacon.json", groupId, "dev-local");
    }

    /**
     * Starts one joined by id through a beacon document, under a security profile, with more arguments
     * (a join credential, a join timeout).
     */
    public static ConfigurableApplicationContext join(Path keys, String documentUrl, String groupId, String profile,
                                                      String... extra) throws Exception {
        java.util.List<String> args = new java.util.ArrayList<>(java.util.List.of(
                "--spring.main.web-application-type=none",
                "--spring.main.banner-mode=off",
                "--agentspaces.keystore=" + keys,
                "--agentspaces.bind=127.0.0.1:" + freePort(),
                "--agentspaces.security.profile=" + profile,
                "--agentspaces.content.enabled=true",
                "--agentspaces.content.store.path=" + keys.resolveSibling(keys.getFileName() + "-content"),
                "--agentspaces.pdt.enabled=true",
                "--agentspaces.groups[0].name=home",
                "--agentspaces.groups[0].join=" + groupId,
                "--agentspaces.groups[0].spaces[0].name=harness-notes",
                "--agentspaces.groups[0].spaces[1].name=files",
                "--agentspaces.groups[0].spaces[2].name=harness-presence",
                "--agentspaces.groups[0].spaces[3].name=harness-live",
                "--agentspaces.groups[0].spaces[4].name=harness-spaces",
                "--agentspaces.groups[0].spaces[5].name=harness-tasks",
                "--agentspaces.groups[0].spaces[6].name=harness-reviews",
                "--agentspaces.groups[0].spaces[7].name=harness-reservations",
                "--agentspaces.groups[0].spaces[8].name=inbox",
                "--agentspaces.groups[0].spaces[9].name=metrics",
                "--agentspaces.groups[0].spaces[10].name=outbox",
                "--agentspaces.groups[0].bootstrap.order=url",
                "--agentspaces.groups[0].bootstrap.url=" + documentUrl,
                "--agentspaces.groups[0].bootstrap.url-allow-plain=true",
                "--agentspaces.groups[0].bootstrap.url-allow-private=true"));
        args.addAll(java.util.List.of(extra));
        return new SpringApplication(ClientPeer.class).run(args.toArray(String[]::new));
    }

    public static int freePort() throws Exception {
        try (ServerSocket socket = new ServerSocket(0, 0, java.net.InetAddress.getLoopbackAddress())) {
            return socket.getLocalPort();
        }
    }
}
