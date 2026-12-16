# setup-guide

Written for: anyone editing the setup guide.

[`index.html`](index.html) is the step-by-step guide to running the PWS on a development machine and connecting
Claude Code, Codex, Antigravity and Grok to it. Its commands come from [CONTRIBUTING.md](../../../CONTRIBUTING.md),
[running.md](../../running.md) and the [harness documents](../../../harness/docs/README.md); keep them in step when
those change.

- **Screenshots and terminal output** come from `tools/guide-shots.mjs`: a throwaway PWS and resident in a fresh
  `/tmp` home on ports 17690 to 17693, with a Claude Code and a Codex session scripted as hook payloads and MCP
  calls (no model). It writes [`img/`](img/README.md) and `target/guide-transcripts.json`. The machine's name, the
  home folder and the demo's ports are replaced in every page and transcript before capture, so rerun it rather
  than capturing your own PWS, which holds your real work.
- **The terminal blocks** are pasted from `target/guide-transcripts.json` (HTML-escaped). The ids in them change
  with every run.

To check the layout after an edit, render it headless and look:
`"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless=new --window-size=1300,9000 --screenshot=page.png file://$PWD/index.html`.
