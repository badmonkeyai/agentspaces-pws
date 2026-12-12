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
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * D12 as built on 2026-11-19, end to end and without a model, driven by the plugins' hook and MCP files:
 * a Codex session's prompt, plan, edit, and turn reach a Claude Code session as its opening context, as
 * the digest on its next prompt, as a warning before it edits the same file, and through the MCP
 * resources and tools.
 */
class LiveWorkTest {

    private static final ObjectMapper JSON = new ObjectMapper();
    private static final Path PLUGINS = Path.of("../plugins");

    @TempDir
    Path dir;

    @Test
    void aCodexSessionsWorkReachesAClaudeCodeSessionWhileBothWork() throws Exception {
        Cli.require();
        Path home = dir.resolve("home");
        Path repo = dir.resolve("app");
        Files.createDirectories(repo.resolve(".git"));
        Files.createDirectories(repo.resolve("src"));
        Files.writeString(repo.resolve(".git/config"), "[remote \"origin\"]\n\turl = git@github.com:acme/app.git\n");
        try (Resident resident = Resident.start(dir)) {
            Map<String, String> env = resident.env();
            assertThat(JSON.readTree(cli(List.of("live", "status"), env)).path("enabled").asBoolean()).isFalse();
            assertThat(JSON.readTree(cli(List.of("live", "on"), env)).path("enabled").asBoolean()).isTrue();

            // Codex works: its plugin's hooks report the prompt, the plan, an edit, and the turn.
            String codex = "\"session_id\":\"thr_123\",\"cwd\":\"" + repo + "\",\"turn_id\":\"turn-1\"";
            hook("codex", "SessionStart", "{" + codex + ",\"source\":\"startup\"}", env);
            hook("codex", "UserPromptSubmit", "{" + codex + ",\"prompt\":\"Make UploadTest pass in parallel\"}", env);
            hook("codex", "PostToolUse", "{" + codex + ",\"tool_name\":\"update_plan\",\"tool_input\":{\"plan\":"
                    + "[{\"step\":\"Write a failing test\",\"status\":\"completed\"},{\"step\":\"Add a lock\","
                    + "\"status\":\"in_progress\"}]}}", env);
            hook("codex", "PreToolUse", "{" + codex + ",\"tool_name\":\"apply_patch\",\"tool_input\":{\"command\":"
                    + "\"*** Begin Patch\\n*** Update File: src/Upload.java\\n@@\\n-a\\n+b\\n*** End Patch\"}}", env);
            // It patched a file and left nothing for the group, so its first stop is held back (Codex continues
            // with the reason as its prompt); the continued turn's stop passes with Codex's empty JSON.
            assertThat(hook("codex", "Stop", "{" + codex + ",\"last_assistant_message\":"
                    + "\"Added a lock around the upload counter.\"}", env)).as("held back once")
                    .startsWith("{\"decision\":\"block\"").contains("space_put");
            assertThat(hook("codex", "Stop", "{" + codex + ",\"stop_hook_active\":true,\"last_assistant_message\":"
                    + "\"Left a note for the group.\"}", env)).as("Codex's Stop prints JSON").isEqualTo("{}");

            // Claude Code starts in the same repository: its opening context shows Codex's live work.
            String claude = "\"session_id\":\"6f1c2a9e\",\"cwd\":\"" + repo + "\"";
            String start = context(hook("claude-code", "SessionStart", "{" + claude + ",\"source\":\"startup\"}", env));
            assertThat(start).contains("Live sessions in this repository (1):")
                    .contains("codex harness-codex-thr123 plan: completed: Write a failing test; in_progress: Add a lock")
                    .contains("last concluded: Left a note for the group.")
                    .contains("editing src/Upload.java");

            // Codex finishes another turn; Claude Code's next prompt carries it as the digest.
            Thread.sleep(5); // the digest is "since the last prompt", on the wall clock
            hook("codex", "Stop", "{" + codex + ",\"last_assistant_message\":\"UploadTest passes in parallel now.\"}", env);
            String digest = context(hook("claude-code", "UserPromptSubmit", "{" + claude + ",\"prompt\":\"review it\"}", env));
            assertThat(digest).contains("since your last prompt")
                    .contains("codex harness-codex-thr123 concluded: UploadTest passes in parallel now.");

            // Claude Code is about to edit the file Codex edits: it is warned before the edit runs.
            String warning = context(hook("claude-code", "PreToolUse", "{" + claude + ",\"tool_name\":\"Edit\","
                    + "\"tool_input\":{\"file_path\":\"" + repo.resolve("src/Upload.java") + "\",\"old_string\":\"b\","
                    + "\"new_string\":\"c\"}}", env));
            assertThat(warning).contains("src/Upload.java is also being edited by codex session thr_123");

            // And through Claude Code's MCP server: the live resource and tool.
            Map<String, String> claudeEnv = new HashMap<>(env);
            claudeEnv.put("CLAUDE_PROJECT_DIR", repo.toString());
            try (CrossHarnessMemoryTest.Mcp mcp = CrossHarnessMemoryTest.Mcp.start(
                    CrossHarnessMemoryTest.command(PLUGINS.resolve("claude-code/.mcp.json")), repo, claudeEnv)) {
                mcp.initialize();
                JsonNode live = JSON.readTree(mcp.request("resources/read", Map.of("uri", "agentspaces://live"))
                        .path("result").path("contents").get(0).path("text").asText());
                assertThat(live.path("sessions").findValuesAsText("agent")).contains("harness-codex-thr123");
                JsonNode turns = mcp.call("live_activity", Map.of("session", "thr_123", "kind", "turn"));
                assertThat(turns.path("activity").findValuesAsText("text"))
                        .containsExactly("UploadTest passes in parallel now.", "Left a note for the group.",
                                "Added a lock around the upload counter.");
            }
        }
    }

    private static String context(String hookOutput) throws Exception {
        return JSON.readTree(hookOutput).path("hookSpecificOutput").path("additionalContext").asText();
    }

    private static String hook(String harness, String event, String payload, Map<String, String> env) throws Exception {
        CrossHarnessMemoryTest.Run run = CrossHarnessMemoryTest.hook(harness, event, payload, env);
        assertThat(run.exit()).isZero();
        return run.out().strip();
    }

    private static String cli(List<String> args, Map<String, String> env) throws Exception {
        List<String> argv = new java.util.ArrayList<>(Cli.argv());
        argv.addAll(args);
        ProcessBuilder builder = new ProcessBuilder(argv);
        Resident.apply(builder, env);
        Process process = builder.start();
        process.getOutputStream().close();
        // fm: (a) hang guard 30 s (policy)
        assertThat(process.waitFor(30, TimeUnit.SECONDS)).isTrue();
        return new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
    }
}
