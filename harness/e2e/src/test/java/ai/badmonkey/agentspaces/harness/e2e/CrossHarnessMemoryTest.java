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

import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.harness.records.Note;
import ai.badmonkey.agentspaces.measure.Direction;
import ai.badmonkey.agentspaces.measure.Measure;
import ai.badmonkey.agentspaces.measure.Params;
import ai.badmonkey.agentspaces.measure.Rec;
import ai.badmonkey.agentspaces.measure.Unit;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.TimeUnit;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * Phase 1.3's proof (agentspaces-harness.md section 11), without a model: the plugins' own files drive
 * the run. Codex's SessionStart hook (plugins/codex/hooks/hooks.json) registers a Codex session, and
 * its MCP server (plugins/codex/mcp.json) writes a note. Then a Claude Code session's SessionStart hook
 * (plugins/claude-code/hooks/hooks.json) gets the note in its context, and its MCP server
 * (plugins/claude-code/.mcp.json) finds it with its provenance. The scripted run with real harnesses
 * is examples/cross-harness-memory/run.sh, which spends model tokens.
 */
class CrossHarnessMemoryTest {

    private static final ObjectMapper JSON = new ObjectMapper();
    private static final Path PLUGINS = Path.of("../plugins");

    @TempDir
    Path dir;

    @Test
    void aNoteFromACodexSessionIsReadWithProvenanceInAClaudeCodeSession() throws Exception {
        Cli.require();
        Path home = dir.resolve("home");
        Path repo = dir.resolve("app");
        Files.createDirectories(repo.resolve(".git"));
        Files.writeString(repo.resolve(".git/config"), "[remote \"origin\"]\n\turl = git@github.com:acme/app.git\n");
        try (Resident resident = Resident.start(dir); JavaPeer java = JavaPeer.join(dir.resolve("java-keys"), resident)) {
            Map<String, String> env = resident.env();
            assertThat(hook("codex", "SessionStart", payload("thr_123", repo), env).exit()).isZero();
            try (Mcp codex = Mcp.start(command(PLUGINS.resolve("codex/mcp.json")), PLUGINS.resolve("codex"), env)) {
                codex.initialize();
                assertThat(codex.tools()).contains("space_put", "space_search", "space_get", "peer_discover");
                long started = System.nanoTime();
                JsonNode put = codex.call("space_put", Map.of("title", "UploadTest is flaky in parallel",
                        "text", "Run UploadTest serially (mvn -Dsurefire.parallel=none). CI key AKIAIOSFODNN7EXAMPLE",
                        "tags", List.of("gotcha", "tests")));
                // fm: (b) performance claim, recorded
                Measure.record("harness.mcp.tool-call", Unit.MS, Direction.LOWER, (System.nanoTime() - started) / 1e6,
                        Rec.with().params(Params.of("tool", "space_put")));
                assertThat(put.path("agent").asText()).isEqualTo("harness-codex-thr123");
                assertThat(put.path("repo").asText()).isEqualTo("git@github.com:acme/app.git");
                assertThat(put.path("redactions").asInt()).isEqualTo(1);
            }
            // The Java member reads the note as a typed record, written by the Codex session's own agent.
            List<Space.Entry<Note>> notes = java.await("harness-notes", Note.class, e -> !e.isEmpty(), Duration.ofSeconds(15));
            assertThat(notes).hasSize(1);
            assertThat(notes.getFirst().value().title()).isEqualTo("UploadTest is flaky in parallel");
            assertThat(notes.getFirst().value().text()).contains("[REDACTED:aws-access-key]");
            assertThat(notes.getFirst().attestation()).isEqualTo(Space.Attestation.AGENT_ATTESTED);
            assertThat(notes.getFirst().issuer().localName()).isEqualTo("harness-codex-thr123");

            // Claude Code: its SessionStart context already names the note and who wrote it.
            Run start = hook("claude-code", "SessionStart", payload("6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d", repo), env);
            String context = JSON.readTree(start.out()).path("hookSpecificOutput").path("additionalContext").asText();
            assertThat(context).contains("Notes for this repository, newest first (1):")
                    .contains("[gotcha, tests] UploadTest is flaky in parallel")
                    .contains("codex, agent harness-codex-thr123")
                    .doesNotContain("AKIAIOSFODNN7EXAMPLE");

            // ...and its MCP server, which Claude Code starts with CLAUDE_PROJECT_DIR, finds it by meaning.
            Map<String, String> claudeEnv = new HashMap<>(env);
            claudeEnv.put("CLAUDE_PROJECT_DIR", repo.toString());
            try (Mcp claude = Mcp.start(command(PLUGINS.resolve("claude-code/.mcp.json")), repo, claudeEnv)) {
                claude.initialize();
                JsonNode found = claude.call("space_search", Map.of("query", "upload test parallel"));
                assertThat(found.path("notes")).hasSize(1);
                JsonNode note = found.path("notes").get(0);
                assertThat(note.path("title").asText()).isEqualTo("UploadTest is flaky in parallel");
                assertThat(note.path("harness").asText()).isEqualTo("codex");
                assertThat(note.path("session").asText()).isEqualTo("thr_123");
                assertThat(note.path("agent").asText()).isEqualTo("harness-codex-thr123");
                assertThat(note.path("attestation").asText()).isEqualTo("AGENT_ATTESTED");
                assertThat(note.path("text").asText()).contains("[REDACTED:aws-access-key]");
                JsonNode peers = claude.call("peer_discover", Map.of());
                assertThat(peers.path("peers").findValuesAsText("agent"))
                        .contains("harness-codex-thr123", "harness-claude-code-6f1c2a9e");
            }
        }
    }

    // ------------------------------------------------------------------ the harnesses' side

    record Run(int exit, String out) {
    }

    /** Runs the command a plugin's hooks.json names for an event, with the CLI in place of the bare command. */
    static Run hook(String harness, String event, String payload, Map<String, String> env) throws Exception {
        JsonNode hooks = JSON.readTree(Files.readString(PLUGINS.resolve(harness + "/hooks/hooks.json")));
        String command = hooks.path("hooks").path(event).get(0).path("hooks").get(0).path("command").asText();
        List<String> argv = new ArrayList<>(List.of(command.split(" ")));
        assertThat(argv.get(0)).isEqualTo("agentspaces");
        argv.remove(0);
        argv.addAll(0, Cli.argv());
        ProcessBuilder builder = new ProcessBuilder(argv);
        Resident.apply(builder, env);
        Process process = builder.start();
        try (OutputStream in = process.getOutputStream()) {
            in.write(payload.getBytes(StandardCharsets.UTF_8));
        }
        // fm: (a) hang guard 30 s (policy)
        assertThat(process.waitFor(30, TimeUnit.SECONDS)).isTrue();
        return new Run(process.exitValue(), new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8));
    }

    /** The command line a plugin's MCP file declares, with the CLI in place of the bare command. */
    static List<String> command(Path mcpFile) throws IOException {
        JsonNode server = JSON.readTree(Files.readString(mcpFile)).path("mcpServers").path("agentspaces");
        assertThat(server.path("command").asText()).isEqualTo("agentspaces");
        List<String> argv = new ArrayList<>(Cli.argv());
        server.path("args").forEach(a -> argv.add(a.asText()));
        return argv;
    }

    private static String payload(String sessionId, Path cwd) {
        return "{\"session_id\":\"" + sessionId + "\",\"cwd\":\"" + cwd
                + "\",\"hook_event_name\":\"SessionStart\",\"source\":\"startup\"}";
    }

    static int freePort() throws IOException {
        try (ServerSocket socket = new ServerSocket(0)) {
            return socket.getLocalPort();
        }
    }

    /** A minimal MCP client over stdio: newline-delimited JSON-RPC, one request at a time. */
    static final class Mcp implements AutoCloseable {
        private final Process process;
        private final OutputStream in;
        private final BlockingQueue<String> lines = new ArrayBlockingQueue<>(64);
        private int ids;

        private Mcp(Process process) {
            this.process = process;
            this.in = process.getOutputStream();
            Thread.ofVirtual().start(() -> {
                try (BufferedReader out = new BufferedReader(new InputStreamReader(process.getInputStream(),
                        StandardCharsets.UTF_8))) {
                    for (String line; (line = out.readLine()) != null; ) {
                        lines.put(line);
                    }
                } catch (IOException | InterruptedException ended) {
                    // the server exited
                }
            });
        }

        static Mcp start(List<String> argv, Path cwd, Map<String, String> env) throws IOException {
            ProcessBuilder builder = new ProcessBuilder(argv).directory(cwd.toFile());
            Resident.apply(builder, env);
            return new Mcp(builder.start());
        }

        void initialize() throws Exception {
            JsonNode init = request("initialize", Map.of("protocolVersion", "2025-11-25", "capabilities", Map.of(),
                    "clientInfo", Map.of("name", "e2e", "version", "1")));
            assertThat(init.path("result").path("serverInfo").path("name").asText()).isEqualTo("agentspaces-harness");
            send(Map.of("jsonrpc", "2.0", "method", "notifications/initialized"));
        }

        List<String> tools() throws Exception {
            return request("tools/list", Map.of()).path("result").path("tools").findValuesAsText("name");
        }

        JsonNode call(String tool, Map<String, Object> arguments) throws Exception {
            JsonNode result = request("tools/call", Map.of("name", tool, "arguments", arguments)).path("result");
            assertThat(result.path("isError").asBoolean(false)).as(result.toString()).isFalse();
            return JSON.readTree(result.path("content").get(0).path("text").asText());
        }

        JsonNode request(String method, Object params) throws Exception {
            int id = ++ids;
            send(Map.of("jsonrpc", "2.0", "id", id, "method", method, "params", params));
            // fm: (a) ceiling 30 s (policy)
            String line = lines.poll(30, TimeUnit.SECONDS);
            assertThat(line).as("an answer to " + method).isNotNull();
            JsonNode answer = JSON.readTree(line);
            assertThat(answer.path("id").asInt()).isEqualTo(id);
            return answer;
        }

        private void send(Object message) throws IOException {
            in.write((JSON.writeValueAsString(message) + "\n").getBytes(StandardCharsets.UTF_8));
            in.flush();
        }

        @Override
        public void close() throws Exception {
            in.close();
            if (!process.waitFor(10, TimeUnit.SECONDS)) {
                process.destroyForcibly();
            }
        }
    }
}
