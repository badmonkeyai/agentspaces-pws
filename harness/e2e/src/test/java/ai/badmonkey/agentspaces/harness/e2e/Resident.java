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
package ai.badmonkey.agentspaces.harness.e2e;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.io.IOException;
import java.net.ServerSocket;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;

/**
 * The Rust resident under test (agentspaces-pws.md PWS-H-10): {@code agentspaces resident} in a scratch home, with a
 * group of its own founded with the text {@code agentspaces-harness/tester} and listening on a free loopback port, no
 * PWS, and the harness API on its socket only. {@link #env()} is what the command needs to reach it; a hook started
 * with it never starts another resident.
 */
final class Resident implements AutoCloseable {

    /** The founding text of the resident's group, from {@code USER=tester}. */
    static final String FOUNDING = "agentspaces-harness/tester";

    private static final ObjectMapper JSON = new ObjectMapper();

    private final Process process;
    private final Path dir;
    private final Path home;
    private final int peerPort;
    private final JsonNode address;

    private Resident(Process process, Path dir, Path home, int peerPort, JsonNode address) {
        this.process = process;
        this.dir = dir;
        this.home = home;
        this.peerPort = peerPort;
        this.address = address;
    }

    /** Starts a resident under {@code dir} and waits until it answers on its socket. */
    static Resident start(Path dir) throws Exception {
        Cli.require();
        Path home = dir.resolve("home");
        int peerPort = freePort();
        List<String> argv = new ArrayList<>(Cli.argv());
        argv.add("resident");
        ProcessBuilder builder = new ProcessBuilder(argv).redirectErrorStream(true)
                .redirectOutput(dir.resolve("resident.log").toFile());
        Map<String, String> env = new HashMap<>(environment(dir, home));
        env.put("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:" + peerPort);
        apply(builder, env);
        Process process = builder.start();
        Path file = home.resolve("resident.json");
        long deadline = System.nanoTime() + Duration.ofSeconds(30).toNanos();
        while (!Files.exists(file)) {
            if (!process.isAlive() || System.nanoTime() > deadline) {
                process.destroyForcibly();
                throw new IllegalStateException("the resident did not start: "
                        + Files.readString(dir.resolve("resident.log")));
            }
            Thread.sleep(20);
        }
        JsonNode address = JSON.readTree(Files.readString(file));
        return new Resident(process, dir, home, peerPort, address);
    }

    /** What the command needs to reach a resident in {@code home} under {@code dir}. */
    static Map<String, String> environment(Path dir, Path home) {
        Map<String, String> env = new HashMap<>();
        env.put("HOME", dir.toString());
        env.put("USER", "tester");
        env.put("AGENTSPACES_HOME", home.toString());
        env.put("AGENTSPACES_PWS", "off");
        env.put("AGENTSPACES_RESIDENT_PORT", "off");
        env.put("AGENTSPACES_AUTOSTART", "0");
        return env;
    }

    /** Sets {@code env} on a process, after removing the variables that would point it elsewhere. */
    static void apply(ProcessBuilder builder, Map<String, String> env) {
        Map<String, String> target = builder.environment();
        target.keySet().removeIf(k -> k.startsWith("ASPACE_") || k.equals("AGENTSPACES_URL")
                || k.equals("AGENTSPACES_TOKEN") || k.equals("AGENTSPACES_TOKEN_FILE"));
        target.putAll(env);
    }

    /** The command's environment for this resident. */
    Map<String, String> env() {
        return environment(dir, home);
    }

    /** The resident's peer listener, the seed a Java peer joins through. */
    String seed() {
        return "tcp://127.0.0.1:" + peerPort;
    }

    /** The resident's PeerID. */
    String peer() {
        return address.path("peer").asText();
    }

    /** Stops the resident (SIGTERM), which retires its sessions. */
    @Override
    public void close() throws Exception {
        process.destroy();
        if (!process.waitFor(15, TimeUnit.SECONDS)) {
            process.destroyForcibly();
        }
    }

    static int freePort() throws IOException {
        try (ServerSocket socket = new ServerSocket(0)) {
            return socket.getLocalPort();
        }
    }
}
