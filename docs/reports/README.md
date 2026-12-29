# The reports site

This folder is the GitHub Pages site. [`index.html`](index.html) lists the reports. Each report is one self-contained
page that uses the shared assets here, copied from the Bad Monkey site template (as in
`agentspaces-example-apps/docs/reports/`). Every page sets `<body class="report">`, which gives it plain section
headings, a one-colour headline and the brand's header, footer and colours (the rules at the end of
[`css/report.css`](css/report.css)).

| Path | What it is |
|---|---|
| [index.html](index.html) | The landing page: every report, newest first. |
| [setup-guide/](setup-guide/README.md) | Set up the PWS and the four coding agents on a development machine, with screenshots. |
| [four-harnesses/](four-harnesses/README.md) | Four coding agents from four vendors finish one feature through AgentSpaces. |
| [css/](css/README.md) | The Bad Monkey stylesheet and the reports' own additions. |
| [js/](js/README.md) | The syntax highlighter. |
| [svg/](svg/README.md) | The logos and the favicon. |

To check a page's layout after an edit, render it headless and look (from the page's folder):
`"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless=new --window-size=1300,9000 --screenshot=page.png file://$PWD/index.html`.
