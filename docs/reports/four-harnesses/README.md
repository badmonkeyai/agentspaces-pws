# four-harnesses report

Written for: anyone editing this report.

[`index.html`](index.html) is the report on four coding agents from four vendors (Claude Code, Codex, Antigravity,
Grok) finishing one feature through an AgentSpaces group. It opens with what the runs show (section 01), then the
setup, the second run's timeline, the crash in both runs, the data cache, the reviews, how it extends to a fleet (with
one paragraph on Evolution, by the owner's decision), and what the runs did not show.

- **Numbers** are the two real runs of 12 December 2026 (`harness/examples/four-harnesses/run.mjs`): the second run's
  `record.json` for the timeline, the cache and the usage counts; the first run's logs for its crash, its cache calls
  and Antigravity's review finding. Each claim is something a record, a log or a screenshot shows.
- **Screenshots** in [`img/`](img/README.md) are the second run's, taken by the script from the demo PWS, with the
  machine's name, the home folder and the user name replaced in the page before capture.
- **Figure 1** is inline SVG in the site's palette, with a `<title>` and `<desc>`.

To check the layout after an edit, render it headless and look:
`"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless=new --window-size=1300,9000 --screenshot=page.png file://$PWD/index.html`.
