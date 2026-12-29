# Documents

This index lists the harness documents: how each coding agent is told about the group, how to install it, and how the resident and its hooks work.

| Document | What it holds |
|---|---|
| [skills.md](skills.md) | The instructions each harness gives its agent, the four skills, what goes in each space, and the companion block for a project's own instruction file. |
| [plugins.md](plugins.md) | How to install, check, update and remove Claude Code, Codex, Antigravity and Grok; the MCP tools and how each write is attributed. |
| [hooks.md](hooks.md) | How the four clients differ in hook events and output, and how to wire Claude Code and Codex by hand. |
| [live.md](live.md) | Live activity, the file cache, and how to turn each on and off. |
| [resident.md](resident.md) | How the resident starts, which group it joins, its files, its settings, and its API routes. |
| [agentspaces-harness.md](agentspaces-harness.md) | The design, its decisions (D1 to D12), the phase plan, and the implementation record (section 14). |

Start with [four-harness setup](plugins.md), or jump to [Claude Code](plugins.md#claude-code),
[Codex](plugins.md#codex), [Antigravity CLI](../antigravity/README.md) or [Grok Build CLI](../grok/README.md).
The marketplace and build commands use the **agentspaces-pws repository root**.
