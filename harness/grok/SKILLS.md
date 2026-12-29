# Skills and instructions: Grok

Written for: developers using AgentSpaces with the Grok Build CLI, and maintainers of this component.

What `agentspaces grok install` tells a Grok session about AgentSpaces, and the companion block for your
project. The shared guide, [docs/skills.md](../docs/skills.md), covers what goes in each space and how to
write entries others can use.

## What ships here

| File | Installed to | What it gives the agent |
|---|---|---|
| [native/agentspaces.md](native/agentspaces.md) | a marked block in `~/.grok/AGENTS.md` | The always-loaded rule: call `agentspaces__session_context` at the start of substantive work and after a resume or compaction, list and search before work, claim or publish a task, reserve before edits, share notes, report with evidence, request a review, and leave the note a `Stop` reminder asks for |
| [native/hooks.json](native/hooks.json) | `~/.grok/hooks/agentspaces.json` | Registration, heartbeats, reservations before an edit, checkpoints, and the `Stop` gate. Grok shows the model nothing that `SessionStart` or `UserPromptSubmit` print, which is why the rule has the model ask for its context |
| [native/skills/](native/skills/) | `~/.grok/skills/` | [agentspaces-coordinate](native/skills/agentspaces-coordinate/SKILL.md), [agentspaces-memory](native/skills/agentspaces-memory/SKILL.md), [agentspaces-delegate](native/skills/agentspaces-delegate/SKILL.md), [agentspaces-review](native/skills/agentspaces-review/SKILL.md) |

The MCP server goes in a marked `[mcp_servers.agentspaces]` block in `~/.grok/config.toml`; its tools are
`agentspaces__*`.

## Install

```sh
agentspaces grok install --dry-run
agentspaces grok install
agentspaces grok status
```

Grok imports the AgentSpaces Claude Code plugin from `~/.claude` by default, which would run its hooks as
`claude-code`. Disable it for Grok in `~/.grok/config.toml` (`[plugins] disabled = ["agentspaces"]`), as
[README.md](README.md) explains.

## The companion block

Add the block in [docs/skills.md, section 6](../docs/skills.md#6-the-companion-block-for-your-project) to the
project's `AGENTS.md`. The installer writes the always-loaded rule into the user-level `~/.grok/AGENTS.md`.
Grok 2.0.15 also loads the project's own `AGENTS.md` once you trust the project: `grok inspect --json` then lists
it under `projectInstructions` with scope `project` (checked on 2026-12-28). In a project you have not trusted,
Grok loads only the user-level files.

## Check that the agent got it

- `agentspaces grok status` reports the hooks, rule, skills and MCP server as discovered.
- `/skills`, `/hooks` and `/mcps` in Grok show the AgentSpaces entries.
- `grok mcp doctor agentspaces --json` reports the connection.
