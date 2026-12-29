# Cross-harness memory

Written for: developers who want to see a note written in a Codex session read in a Claude Code
session, with the real harnesses.

`run.sh` makes a scratch repository, has Codex share a note through the `agentspaces` MCP server,
then asks Claude Code, with the AgentSpaces plugin loaded from `plugins/claude-code`, to find it and
say who wrote it. The resident attributes the note to Codex's session agent, and Claude Code reads that
provenance.

This spends model tokens: one short `codex exec` run and one short `claude -p` run. The build's own
proof of the same flow, with no model, is `e2e/.../CrossHarnessMemoryTest`, which drives the plugins'
hook and MCP files directly.

## Run it

1. Put `agentspaces` on your `PATH` (see the repository README); the first hook starts the resident.
2. Sign in to Codex and Claude Code.
3. Run `./run.sh`, or `CODEX=skip ./run.sh` to write the Codex-side note with the CLI, as a Codex
   session would, and run only the Claude Code half.

The Codex half follows Codex's documented `exec` and `-c` flags. The same flow, a Codex session sharing notes
through the `agentspaces` MCP server for another vendor's session to read, last ran on 12 December 2026 in
[the four-harness report](../../../docs/reports/four-harnesses/index.html).
