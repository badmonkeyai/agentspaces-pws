# The reports site

Written for: anyone adding or editing a report.

This folder is the GitHub Pages site. [`index.html`](index.html) lists the reports. Each report is one self-contained
page that uses the shared assets here, copied from the Bad Monkey site template (as in
`agentspaces-example-apps/docs/reports/`).

| Path | What it is |
|---|---|
| [index.html](index.html) | The landing page: every report, newest first. |
| [setup-guide/](setup-guide/README.md) | Set up the PWS and the four coding agents on a development machine, with screenshots. |
| [four-harnesses/](four-harnesses/README.md) | Four coding agents from four vendors finish one feature through AgentSpaces. |
| [css/](css/README.md) | The Bad Monkey stylesheet and the reports' own additions. |
| [js/](js/README.md) | The syntax highlighter. |
| [svg/](svg/README.md) | The logos and the favicon. |

To check a page's layout after an edit, render it headless and look:
`"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless=new --window-size=1300,9000 --screenshot=page.png file://$PWD/index.html`.
