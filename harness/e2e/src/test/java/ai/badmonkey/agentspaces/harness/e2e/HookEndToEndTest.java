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
import ai.badmonkey.agentspaces.harness.records.Presence;
import ai.badmonkey.agentspaces.measure.Direction;
import ai.badmonkey.agentspaces.measure.Measure;
import ai.badmonkey.agentspaces.measure.Params;
import ai.badmonkey.agentspaces.measure.Rec;
import ai.badmonkey.agentspaces.measure.Unit;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.IOException;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * Phase 0.3's proof (agentspaces-harness.md section 11): the `agentspaces` command, run the way
 * Claude Code and Codex run a SessionStart hook, prints `additionalContext` against a running resident (a Java member of its group reads the presence
 * entries its session agents write) and prints nothing when it is down. The hook's time is a measurement; its 2-second budget is the
 * CLI's own bound, tested in the CLI's own suite.
 */
class HookEndToEndTest {

    private static final ObjectMapper JSON = new ObjectMapper();

    @TempDir
    Path dir;

    record Run(int exit, String out, String err, double millis) {
    }

    @Test
    void bothHarnessesGetTheirContextFromARunningResidentAndNothingWhenItIsDown() throws Exception {
        Cli.require();
        Path home = dir.resolve("home");
        Path repo = dir.resolve("app");
        Files.createDirectories(repo.resolve(".git"));
        Files.writeString(repo.resolve(".git/config"), "[remote \"origin\"]\n\turl = git@github.com:acme/app.git\n");
        Map<String, String> env;
        try (Resident resident = Resident.start(dir); JavaPeer java = JavaPeer.join(dir.resolve("java-keys"), resident)) {
            env = resident.env();
            Run claude = hook("claude-code", payload("6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d", repo), env);
            assertThat(claude.exit()).isZero();
            String claudeContext = JSON.readTree(claude.out()).path("hookSpecificOutput").path("additionalContext")
                    .asText();
            assertThat(JSON.readTree(claude.out()).path("hookSpecificOutput").path("hookEventName").asText())
                    .isEqualTo("SessionStart");
            assertThat(claudeContext).contains("AgentSpaces fleet context (group harness)")
                    .contains("harness-claude-code-6f1c2a9e");

            // Codex starts in the same repository: its context names the Claude Code session, which
            // reached it through the fleet's presence space, not through the hook.
            Run codex = hook("codex", payload("thr_123", repo), env);
            assertThat(codex.exit()).isZero();
            String codexContext = JSON.readTree(codex.out()).path("hookSpecificOutput").path("additionalContext")
                    .asText();
            assertThat(codexContext).contains("harness-codex-thr123")
                    .contains("Other sessions in this repository (1):")
                    .contains("claude-code session 6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d");

            // A Java member of the resident's group reads what the Rust session agents wrote.
            List<Space.Entry<Presence>> entries = java.await("harness-presence", Presence.class, e -> e.size() == 2,
                    Duration.ofSeconds(15));
            assertThat(entries).extracting(e -> e.value().harness()).containsExactlyInAnyOrder("claude-code", "codex");
            assertThat(entries).allSatisfy(e -> {
                assertThat(e.value().repo()).as("resolved from cwd by the resident").isEqualTo("git@github.com:acme/app.git");
                assertThat(e.attestation()).isEqualTo(Space.Attestation.AGENT_ATTESTED);
                assertThat(e.issuer().encoded()).startsWith(resident.peer() + "/harness-");
            });

            Run status = cli(List.of("daemon", "status", "--json"), "", env);
            assertThat(status.exit()).isZero();
            JsonNode body = JSON.readTree(status.out());
            assertThat(body.path("sessions")).hasSize(2);

            Run end = hook("codex", "{\"session_id\":\"thr_123\",\"hook_event_name\":\"SessionEnd\"}", "SessionEnd", env);
            assertThat(end.exit()).isZero();
            assertThat(end.out()).isEmpty();
            assertThat(JSON.readTree(cli(List.of("daemon", "status", "--json"), "", env).out()).path("sessions"))
                    .hasSize(1);
            for (Run run : List.of(claude, codex)) {
                // fm: (b) performance claim, recorded; the 2 s budget is the CLI's bound
                Measure.record("harness.hook.session-start", Unit.MS, Direction.LOWER, run.millis(),
                        Rec.with().params(Params.of("resident", "up")));
            }
        }

        Run down = hook("claude-code", payload("6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d", repo), env);
        assertThat(down.exit()).isZero();
        assertThat(down.out()).as("a hook prints nothing when the resident is down").isEmpty();
        // fm: (b) performance claim, recorded
        Measure.record("harness.hook.session-start", Unit.MS, Direction.LOWER, down.millis(),
                Rec.with().params(Params.of("resident", "down")));
        Run statusDown = cli(List.of("daemon", "status"), "", env);
        assertThat(statusDown.exit()).isEqualTo(1);
    }

    private static String payload(String sessionId, Path cwd) {
        return "{\"session_id\":\"" + sessionId + "\",\"transcript_path\":null,\"cwd\":\"" + cwd
                + "\",\"hook_event_name\":\"SessionStart\",\"source\":\"startup\"}";
    }

    private static Run hook(String harness, String payload, Map<String, String> env) throws Exception {
        return hook(harness, payload, "SessionStart", env);
    }

    private static Run hook(String harness, String payload, String event, Map<String, String> env) throws Exception {
        return cli(List.of("hook", harness, event), payload, env);
    }

    private static Run cli(List<String> args, String stdin, Map<String, String> env) throws Exception {
        List<String> command = new java.util.ArrayList<>(Cli.argv());
        command.addAll(args);
        ProcessBuilder builder = new ProcessBuilder(command);
        Resident.apply(builder, env);
        long started = System.nanoTime();
        Process process = builder.start();
        process.getOutputStream().write(stdin.getBytes(StandardCharsets.UTF_8));
        process.getOutputStream().close();
        // fm: (a) hang guard 30 s (policy); the hook's own budget is 2 s
        assertThat(process.waitFor(30, TimeUnit.SECONDS)).as("the CLI finished").isTrue();
        double millis = (System.nanoTime() - started) / 1e6;
        String out = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8).strip();
        String err = new String(process.getErrorStream().readAllBytes(), StandardCharsets.UTF_8).strip();
        return new Run(process.exitValue(), out, err, millis);
    }

    private static int freePort() throws IOException {
        try (ServerSocket socket = new ServerSocket(0)) {
            return socket.getLocalPort();
        }
    }
}
