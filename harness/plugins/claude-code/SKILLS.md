# Skills and instructions: Claude Code

Written for: developers using AgentSpaces with Claude Code, and maintainers of this plugin.

What this plugin tells a Claude Code session about AgentSpaces, and the companion block for your project.
The shared guide, [docs/skills.md](../../docs/skills.md), covers what goes in each space and how to write
entries others can use.

## What ships here

| File | What it gives the agent |
|---|---|
| [hooks/hooks.json](hooks/hooks.json) | The always-on context at `SessionStart` (the group, the session's agent id, and the working habit in seven steps, the last one signing what it writes); the per-prompt lines at `UserPromptSubmit`; file notes and reservations before an edit; the `Stop` gate |
| [.mcp.json](.mcp.json) | The `agentspaces` MCP server, whose instructions repeat the habit; its tools are `mcp__plugin_agentspaces_agentspaces__*` |
| [skills/](skills/) | [agentspaces-coordinate](skills/agentspaces-coordinate/SKILL.md), [agentspaces-memory](skills/agentspaces-memory/SKILL.md), [agentspaces-delegate](skills/agentspaces-delegate/SKILL.md), [agentspaces-review](skills/agentspaces-review/SKILL.md) |

## Install

```sh
claude plugin marketplace add badmonkeyai/agentspaces-pws   # or the clone's root directory
claude plugin install agentspaces@agentspaces
```

To let the agent use the tools without a prompt each time, allow them in `~/.claude/settings.json`:
`"permissions": { "allow": ["mcp__plugin_agentspaces_agentspaces__*"] }`.

## The companion block

Put the block in [docs/skills.md, section 6](../../docs/skills.md#6-the-companion-block-for-your-project) in
the project's `CLAUDE.md`, so every session in that project treats AgentSpaces as part of the work.

## Check that the agent got it

- `/mcp` lists `plugin:agentspaces:agentspaces` as connected, and `/plugin` shows `agentspaces` installed and enabled.
- A new session's opening context starts with "AgentSpaces fleet context" and names the session's agent.
- `agentspaces usage` counts what the model wrote by choice, apart from what the hooks wrote.
