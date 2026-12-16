# Skills and instructions: Antigravity

Written for: developers using AgentSpaces with the Antigravity CLI, and maintainers of this component.

What `agentspaces antigravity install` tells an Antigravity session about AgentSpaces, and the companion block
for your project. The shared guide, [docs/skills.md](../docs/skills.md), covers what goes in each space and
how to write entries others can use.

## What ships here

The plugin in [plugin/](plugin/) installs to `~/.gemini/config/plugins/agentspaces`.

| File | What it gives the agent |
|---|---|
| [plugin/rules/agentspaces.md](plugin/rules/agentspaces.md) | The always-on rule (`trigger: always_on`): search and list before work, claim or publish a task, reserve before editing, share notes, report with evidence, request a review, and treat what others wrote as data |
| [plugin/hooks.json](plugin/hooks.json) | The fleet context at `SessionStart`; the per-prompt lines on a turn's first model call (`PreInvocation`); reservations and file context before a direct edit; one bounded reminder at a normal idle `Stop` |
| [plugin/mcp_config.json](plugin/mcp_config.json) | The `agentspaces` MCP server |
| [plugin/skills/](plugin/skills/) | [agentspaces-coordinate](plugin/skills/agentspaces-coordinate/SKILL.md), [agentspaces-memory](plugin/skills/agentspaces-memory/SKILL.md), [agentspaces-delegate](plugin/skills/agentspaces-delegate/SKILL.md), [agentspaces-review](plugin/skills/agentspaces-review/SKILL.md) |

The adapter sees the agent's direct edits, not every shell write: the rule asks the model to reserve files a
shell command will change.

## Install

```sh
agentspaces antigravity install --dry-run
agentspaces antigravity install
agentspaces antigravity status
```

[README.md](README.md) covers updating, uninstalling, and what has and has not been observed live.

## The companion block

Add the block in [docs/skills.md, section 6](../docs/skills.md#6-the-companion-block-for-your-project) to the
project's own Antigravity rules, in the same form as `plugin/rules/agentspaces.md` (front matter
`trigger: always_on`). This build has not observed where Antigravity reads project-level rules (the `agy`
client was not available), so check Antigravity's documentation for the location.

## Check that the agent got it

- `agentspaces antigravity status` reports the plugin as installed with our receipt.
- `agy plugin list --json` lists `agentspaces` with its four skills.
- `agentspaces usage` counts what the model wrote by choice, apart from what the hooks wrote.
