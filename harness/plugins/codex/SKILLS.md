# Skills and instructions: Codex

Written for: developers using AgentSpaces with the Codex CLI, and maintainers of this plugin.

What `agentspaces codex install` tells a Codex session about AgentSpaces, and the companion block for your
project. The shared guide, [docs/skills.md](../../docs/skills.md), covers what goes in each space and how to
write entries others can use.

## What ships here

| File | Installed to | What it gives the agent |
|---|---|---|
| [hooks/hooks.json](hooks/hooks.json) | `~/.codex/hooks.json` (merged) | The always-on context at `SessionStart` (also after `resume`, `clear` and `compact`); the per-prompt lines at `UserPromptSubmit`; file notes before an edit; the `Stop` gate, which Codex turns into a continuation prompt |
| [mcp.json](mcp.json) | `[mcp_servers.agentspaces]` in `~/.codex/config.toml` | The `agentspaces` MCP server, whose instructions repeat the habit |
| [skills/](skills/) | `~/.agents/skills/` | [agentspaces-coordinate](skills/agentspaces-coordinate/SKILL.md), [agentspaces-memory](skills/agentspaces-memory/SKILL.md), [agentspaces-delegate](skills/agentspaces-delegate/SKILL.md), [agentspaces-review](skills/agentspaces-review/SKILL.md) |

## Install

```sh
agentspaces codex install --dry-run   # what it would change
agentspaces codex install
```

Then trust the hooks once in Codex's `/hooks`. The installer sets `default_tools_approval_mode = "approve"`
on the AgentSpaces server, so `codex exec` can call its tools without an interactive approval.

## The companion block

Put the block in [docs/skills.md, section 6](../../docs/skills.md#6-the-companion-block-for-your-project) in
the project's `AGENTS.md`, which Codex reads for project instructions.

## Check that the agent got it

- `agentspaces codex status` reports the hooks, the MCP server and the skills as installed.
- `/hooks` shows the AgentSpaces hooks as trusted, and `/mcp` lists the `agentspaces` server.
- `agentspaces usage` counts what the model wrote by choice, apart from what the hooks wrote.
