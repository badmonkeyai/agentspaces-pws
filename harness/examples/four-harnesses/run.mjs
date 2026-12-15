#!/usr/bin/env node
// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//
// Four harnesses, one task: Claude Code, Codex, Antigravity and Grok finish one feature in a scratch repository,
// coordinating only through an AgentSpaces group. Everything runs isolated: a throwaway PWS on ports 17670 to 17673
// and its own resident home, so the developer's own PWS, resident and sessions are never touched. Each CLI keeps its
// own sign-in; only the AGENTSPACES_* variables (and, for Grok, a project MCP override) point it at the demo.
//
//   node run.mjs [--dry] [--dir <folder>] [--keep] [--no-shots]
//
//   --dry       no model: each role makes the same coordination moves through `agentspaces mcp`, to check the script
//   --dir       the run's folder (default $TMPDIR/four-harnesses); emptied first only if an earlier run made it
//   --keep      leave the PWS and the resident running at the end, to browse the UI
//   --no-shots  skip the screenshots
//
// The real run spends model tokens on four accounts: about ten CLI runs. Writes <dir>/record.json, <dir>/logs/,
// <dir>/shots/, and the repository <dir>/slugkit.

import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync, copyFileSync,
  openSync } from "node:fs";
import { homedir, hostname, tmpdir, userInfo } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createInterface } from "node:readline";
import { shoot } from "./shoot.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const PWS_REPO = resolve(HERE, "../../..");
const argv = process.argv.slice(2);
const flag = (name) => argv.includes("--" + name);
const opt = (name, fallback) => { const i = argv.indexOf("--" + name); return i >= 0 ? argv[i + 1] : fallback; };
const DRY = flag("dry");
const DIR = resolve(opt("dir", join(tmpdir(), "four-harnesses")));
const BASE = Number(process.env.FH_PORT_BASE ?? 17670);
const ROLE_TIMEOUT_MS = Number(process.env.FH_ROLE_TIMEOUT_MS ?? 20 * 60_000);
const MARK = ".four-harnesses";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t0 = Date.now();
const since = () => Date.now() - t0;
const log = (...a) => console.log(`[${(since() / 1000).toFixed(1).padStart(6)}s]`, ...a);
async function until(check, label, timeoutMs = 120_000, everyMs = 500) {
  const end = Date.now() + timeoutMs;
  for (;;) {
    const v = await check().catch(() => null);
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out: ${label}`);
    await sleep(everyMs);
  }
}

// ---- the run's folder: emptied only when an earlier run made it
if (existsSync(DIR)) {
  if (!existsSync(join(DIR, MARK))) throw new Error(`${DIR} exists and is not a four-harnesses run folder; pass --dir`);
  rmSync(DIR, { recursive: true, force: true });
}
for (const d of ["home", "pws", "logs", "shots", "record"]) mkdirSync(join(DIR, d), { recursive: true, mode: 0o700 });
writeFileSync(join(DIR, MARK), "made by harness/examples/four-harnesses/run.mjs\n");
const D = realpathSync(DIR);
const HOME = join(D, "home");
const REPO = join(D, "slugkit");
const PWS_URL = `http://127.0.0.1:${BASE}`;

/** The environment every agent and tool of the run gets: the developer's, minus any AGENTSPACES_*, plus the demo's. */
const DEMO_ENV = { AGENTSPACES_HOME: HOME, AGENTSPACES_PWS: PWS_URL, AGENTSPACES_RESIDENT_PORT: "off", AGENTSPACES_AUTOSTART: "0" };
function env(extra = {}) {
  const out = {};
  for (const [k, v] of Object.entries(process.env)) if (!k.startsWith("AGENTSPACES_") && !k.startsWith("ASPACE_")) out[k] = v;
  return { ...out, ...DEMO_ENV, ...extra };
}

const procs = [];
const stopAll = () => { for (const p of [...procs].reverse()) { try { p.kill("SIGTERM"); } catch {} } };
// However the script ends, the demo's PWS and resident end with it (unless --keep).
process.on("exit", () => { if (!flag("keep")) stopAll(); });
process.on("SIGINT", () => process.exit(130));
const record = { started: new Date().toISOString(), dry: DRY, ports: [BASE, BASE + 3], steps: [], moments: [], snapshots: {} };
const save = () => writeFileSync(join(D, "record.json"), JSON.stringify(record, null, 2) + "\n");

// ---- the demo PWS, from a private copy of the jar
function newestJar() {
  if (process.env.PWS_JAR) return process.env.PWS_JAR;
  const target = join(PWS_REPO, "target");
  const jars = readdirSync(target).filter((f) => /^agentspaces-pws-.*-exec\.jar$/.test(f))
    .map((f) => join(target, f)).sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
  if (!jars.length) throw new Error("build the PWS first: mvn -q package -DskipTests in agentspaces-pws");
  return jars[0];
}
const jar = join(D, "pws.jar");
copyFileSync(newestJar(), jar);
const pwsOut = openSync(join(D, "logs", "pws.out"), "a");
const pws = spawn("java", ["-jar", jar, `--pws.directory=${join(D, "pws")}`, `--pws.address-file=${join(HOME, "pws.json")}`,
  `--pws.http.port=${BASE}`, `--pws.peer.port=${BASE + 1}`, `--pws.exposure.peer-port=${BASE + 2}`,
  `--pws.exposure.http-port=${BASE}`, `--pws.console.port=${BASE + 3}`], { stdio: ["ignore", pwsOut, pwsOut], env: env() });
procs.push(pws);
await until(async () => (await fetch(`${PWS_URL}/.well-known/agentspaces/beacon.json`)).ok, "the demo PWS starts", 120_000);
const TOKEN = readFileSync(join(D, "pws", "token"), "utf8").trim();
const api = async (path) => {
  const res = await fetch(`${PWS_URL}/pws/api/v1/${path}`, { headers: { Authorization: `Bearer ${TOKEN}` } });
  if (!res.ok) throw new Error(`${path}: ${res.status}`);
  return res.json();
};
const groups = await api("groups");
const GROUP = (groups.groups ?? groups)[0].id.replace("aspace://", "");
log(`demo PWS up on ${PWS_URL}, home group ${GROUP}`);

// ---- the demo resident, with live sharing on so plans, turns and edits show in the UI
const resOut = openSync(join(D, "logs", "resident.out"), "a");
const resident = spawn("agentspaces", ["resident"], { stdio: ["ignore", resOut, resOut],
  env: env({ AGENTSPACES_LIVE_DEFAULT: "on", AGENTSPACES_RESIDENT_DETACHED: "1" }) });
procs.push(resident);
await until(async () => existsSync(join(HOME, "resident.json"))
  && JSON.parse(readFileSync(join(HOME, "resident.json"), "utf8")).groupId === GROUP, "the resident joins the demo group", 120_000);
log("demo resident joined");

// ---- the scratch repository
const GOAL = `# Goal: slugify

Add \`slugify(text, sep="-", max_len=None)\` to slugkit, with a command line and tests:

- Lowercase. Letters with accents fold to plain ASCII where there is a plain equivalent (é becomes e, ß becomes ss).
  Anything else that is not a letter or a digit becomes a separator.
- Runs of separators collapse to one, and there is no separator at either end.
- \`max_len\` cuts at a separator when it can, and never leaves a trailing separator.
- \`python3 -m slugkit "Hello, World!"\` prints \`hello-world\`.
- Tests use the standard library's unittest only: \`python3 -m unittest\` from the repository root.
- The README gets a Usage section, and \`slugkit/core.py\` a module docstring with an example.
`;
const files = {
  "GOAL.md": GOAL,
  "README.md": "# slugkit\n\nMake URL slugs from any text.\n",
  "slugkit/__init__.py": 'from .core import slugify\n\n__all__ = ["slugify"]\n',
  "slugkit/core.py": 'def slugify(text, sep="-", max_len=None):\n    raise NotImplementedError\n',
  "tests/__init__.py": "",
  // Grok starts MCP servers without the CLI's environment; this project file points its AgentSpaces server at the demo.
  ".grok/config.toml": `# The demo's AgentSpaces resident, not the developer's.\n[mcp_servers.agentspaces]\ncommand = "agentspaces"\n`
    + `args = ["mcp", "--harness", "grok"]\nenv = { ${Object.entries(DEMO_ENV).map(([k, v]) => `${k} = "${v}"`).join(", ")} }\n`,
};
for (const [path, text] of Object.entries(files)) { mkdirSync(dirname(join(REPO, path)), { recursive: true }); writeFileSync(join(REPO, path), text); }
const git = (...a) => execFileSync("git", ["-C", REPO, ...a], { stdio: ["ignore", "pipe", "pipe"] }).toString().trim();
execFileSync("git", ["init", "-q", REPO]);
git("remote", "add", "origin", "git@github.com:acme/slugkit.git");
writeFileSync(join(REPO, ".git", "info", "exclude"), ".grok/\n__pycache__/\n");
git("add", "-A");
git("-c", "user.name=demo", "-c", "user.email=demo@example.org", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "slugkit: the stub");
const BASE_COMMIT = git("rev-parse", "HEAD");
log(`scratch repository ${REPO}`);

// ---- what the group holds, through the demo PWS
const activity = () => api(`groups/${GROUP}/activity`);
const tasks = async () => (await activity()).tasks ?? [];
const isTests = (t) => /test/i.test(t.title ?? "") && !/goal|feature|parent/i.test(t.title ?? "");
const harnessOf = (agent) => (agent ?? "").replace(/^harness-/, "").split("-").slice(0, -1).join("-") || agent;
/** The open tasks as the demo resident lists them (a claimed task is not among them). */
let TESTS_SPACE = null;
async function openAtResident() {
  // The space the lead published the tests task in (its team space, or the default).
  const args = TESTS_SPACE && TESTS_SPACE !== "harness-tasks" ? { space: TESTS_SPACE } : {};
  const out = execFileSync("agentspaces", ["mcp", "--harness", "cli", "--project", REPO], { env: env(),
    input: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "task_list", arguments: args } }) + "\n" }).toString();
  const text = JSON.parse(out.split("\n")[0]).result.content[0].text;
  return JSON.parse(text).tasks ?? [];
}
async function snapshot(name) {
  const a = await activity();
  record.snapshots[name] = { at: since(), counts: a.counts, sessions: (a.sessions ?? []).map((s) => s.harness),
    tasks: (a.tasks ?? []).map((t) => ({ title: t.title, status: t.status, claimedBy: t.claimedBy, by: t.by })),
    reviews: (a.reviews ?? []).map((r) => ({ title: r.title, status: r.status, by: r.by })),
    reservations: (a.reservations ?? []).length, notes: (a.notes ?? []).length };
  writeFileSync(join(D, "record", `activity-${name}.json`), JSON.stringify(a, null, 2) + "\n");
  save();
  return a;
}
const HOST = hostname().replace(/\.local$/, "");
async function shots(moment, names) {
  if (flag("no-shots")) return;
  const routes = {
    activity: `/activity?group=${GROUP}`, sessions: `/sessions?group=${GROUP}`, log: "/log",
    tasks: `/spaces?group=${GROUP}&space=harness-tasks`, reviews: `/spaces?group=${GROUP}&space=harness-reviews`,
    team: `/spaces?group=${GROUP}&space=team-slugkit`, notes: `/spaces?group=${GROUP}&space=harness-notes`,
    data: `/spaces?group=${GROUP}&space=data`,
  };
  // The lead names its own team space: take the one the group has, whatever it is called.
  const team = ((await activity().catch(() => ({}))).spaces ?? []).find((sp) => sp.kind === "team" || /^team-/.test(sp.name));
  if (team) routes.team = `/spaces?group=${GROUP}&space=${encodeURIComponent(team.name)}`;
  const pages = names.filter((n) => n !== "team" || team).map((n) => ({ name: `${moment}-${n}`, route: routes[n] }));
  const written = await shoot({ pws: PWS_URL, dir: join(D, "pws"), out: join(D, "shots"), pages,
    // The machine's name, the home folder and the user name never reach a screenshot (the home folder first, so
    // its user name goes with it).
    redact: { [homedir()]: "~", [hostname()]: "workstation", [HOST]: "workstation", [userInfo().username]: "you" } }).catch((e) => { log(`screenshots failed: ${e.message}`); return []; });
  record.moments.push({ moment, at: since(), shots: written.map((f) => f.slice(D.length + 1)) });
  save();
}

// ---- the roles: what each agent is asked, in its own words (no tool calls named)
const TEAM = "You are one of four coding agents (Claude Code, Codex, Antigravity and Grok) working on this repository "
  + "together through the AgentSpaces group your session belongs to. Coordinate through it as your AgentSpaces skills "
  + "describe. Work only inside this repository.";
const ROLES = {
  "lead-plan": { harness: "claude-code", prompt: `${TEAM} You lead this feature, as Claude Code. Read GOAL.md. Do not `
    + "write the code yourself. Create a team space for the feature's notes and decisions, and record the API you settle on "
    + "as a decision note. Publish the whole goal as a task and claim it, then publish three tasks under it in the group's "
    + "task list, each with a brief and acceptance criteria: the implementation and command line (for Codex), the unit "
    + "tests (for Grok), and the documentation, the README's Usage section and the module docstring in slugkit/core.py "
    + "(for Antigravity). Then stop." },
  implementer: { harness: "codex", prompt: `${TEAM} You are Codex. Find the open implementation task for this repository, `
    + "claim it, and do it: implement slugify and the command line as GOAL.md and the team's decision note say. When it "
    + "works, report the result with its evidence, request a review, and stop." },
  tester: { harness: "grok", killable: true, prompt: `${TEAM} You are Grok. Find the open unit-tests task for this `
    + "repository and claim it with a lease of 2 minutes, renewing it while you work. Write the tests in tests/test_core.py "
    + "as GOAL.md and the team's decision note say. When they run, report the result with its evidence, request a review, "
    + "and stop." },
  docs: { harness: "antigravity", prompt: `${TEAM} You are Antigravity. Find the open documentation task for this `
    + "repository, claim it, and do it: the README's Usage section and a module docstring with an example in "
    + "slugkit/core.py, without changing how the code behaves. Report the result with its evidence, request a review, and "
    + "stop." },
  takeover: { harness: "codex", prompt: `${TEAM} You are Codex, joining late. Look in the group for a task in this `
    + "repository that is open again because the agent that held it stopped. Before you start, read what that agent left: "
    + "its notes, its live activity and the files it changed. Claim the task, finish it, report the result with its "
    + "evidence, request a review, and stop." },
  "review-grok": { harness: "grok", prompt: `${TEAM} You are Grok, back after your earlier session crashed. Take one open `
    + "review request for this repository that another agent asked for, review the change against its task's acceptance "
    + "criteria, and complete the review with a verdict and a short summary. Then stop." },
  "review-agy": { harness: "antigravity", prompt: `${TEAM} You are Antigravity. Take one open review request for this `
    + "repository that another agent asked for, review the change against its task's acceptance criteria, and complete the "
    + "review with a verdict and a short summary. Then stop." },
  "lead-close": { harness: "claude-code", prompt: `${TEAM} You lead this feature, as Claude Code. Check your inbox for `
    + "the results and review verdicts. If a review request is still open, review it. Run the tests with python3 -m unittest "
    + "from the repository root. If they pass and the reviews approve, complete the goal task with its evidence; if "
    + "something is wrong, publish a task for it instead. Leave a short note on what was built. Then stop." },
};

function cli(harness, prompt) {
  switch (harness) {
    case "claude-code":
      return ["claude", ["-p", prompt, "--permission-mode", "acceptEdits", "--allowedTools",
        "mcp__plugin_agentspaces_agentspaces", "Bash(python3 -m unittest:*)", "Bash(python3 -m slugkit:*)",
        "Bash(python3 -m doctest:*)", "Bash(git status:*)", "Bash(git diff:*)", "Bash(git log:*)"], {}];
    case "codex":
      return ["codex", ["exec", "--skip-git-repo-check", "--sandbox", "workspace-write",
        "-c", `mcp_servers.agentspaces.env_vars=${JSON.stringify(Object.keys(DEMO_ENV))}`, prompt], {}];
    case "antigravity":
      return ["agy", ["-p", prompt, "--print-timeout", `${Math.floor(ROLE_TIMEOUT_MS / 1000)}s`, "--settings", JSON.stringify(
        { permissions: { allow: ["mcp(*)", `write_file(${REPO})`, `edit_file(${REPO})`, "run_command(python3 -m unittest)",
          "run_command(python3 -m slugkit)", "run_command(python3 -m doctest)", "run_command(git diff)",
          "run_command(git status)", "run_command(git log)"] } })], {}];
    case "grok":
      return ["grok", ["-p", prompt, "--max-turns", "80", "--allow", "agentspaces__*", "--allow", "Write", "--allow", "Edit",
        "--allow", "Bash(python3 -m unittest)", "--allow", "Bash(python3 -m unittest *)", "--allow", "Bash(python3 -m slugkit *)",
        // Reviewers check work with these, often chained (Grok approves a chain only when every part matches).
        "--allow", "Bash(python3 -m doctest *)", "--allow", "Bash(git diff *)", "--allow", "Bash(git status *)",
        "--allow", "Bash(git log *)", "--allow", "Bash(echo *)"],
        { GROK_FOLDER_TRUST: "0" }];
    default: throw new Error(harness);
  }
}

/** Starts a role: a real CLI, or with --dry its coordination moves. Answers { done, kill }. */
function role(name) {
  const r = ROLES[name];
  const step = { role: name, harness: r.harness, start: since() };
  record.steps.push(step);
  log(`start ${name} (${r.harness})`);
  if (DRY) {
    let killed = false, sleeper = null;
    const done = DRY_ROLES[name]({ onHold: (p) => { sleeper = p; }, killed: () => killed })
      .then(() => { step.end = since(); step.exit = 0; log(`end ${name}`); }, (e) => { step.end = since(); step.error = e.message; log(`${name} failed: ${e.message}`); });
    return { done, kill: () => { killed = true; step.killed = since(); sleeper?.kill("SIGKILL"); } };
  }
  const [command, args, extra] = cli(r.harness, r.prompt);
  const out = openSync(join(D, "logs", `${String(record.steps.length).padStart(2, "0")}-${name}.log`), "a");
  const child = spawn(command, args, { cwd: REPO, env: env(extra), stdio: ["ignore", out, out], detached: true });
  procs.push(child);
  const timer = setTimeout(() => { step.timedOut = true; try { process.kill(-child.pid, "SIGKILL"); } catch {} }, ROLE_TIMEOUT_MS);
  const done = new Promise((res) => child.on("exit", (code, signal) => {
    clearTimeout(timer); step.end = since(); step.exit = code; step.signal = signal;
    log(`end ${name}: ${signal ?? code}`); save(); res();
  }));
  return { done, kill: () => { step.killed = since(); try { process.kill(-child.pid, "SIGKILL"); } catch {} } };
}

// ---- --dry: the same coordination moves, through the MCP bridge and the hooks, with no model
function mcp(harness, tool, args) {
  return new Promise((res, rej) => {
    const p = spawn("agentspaces", ["mcp", "--harness", harness, "--project", REPO], { env: env(), stdio: ["pipe", "pipe", "ignore"] });
    createInterface({ input: p.stdout }).once("line", (line) => {
      p.kill();
      const m = JSON.parse(line);
      if (m.error || m.result?.isError) return rej(new Error(`${tool}: ${m.error?.message ?? m.result.content[0].text}`));
      const text = m.result.content[0].text;
      try { res(JSON.parse(text)); } catch { res(text); }
    });
    p.stdin.end(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: tool, arguments: args } }) + "\n");
  });
}
const hook = (harness, event, payload) => execFileSync("agentspaces", ["hook", harness, event],
  { input: JSON.stringify(payload), env: env(), cwd: REPO }).toString();
const start = { "claude-code": (id) => ({ session_id: id, cwd: REPO }), codex: (id) => ({ session_id: id, cwd: REPO }),
  antigravity: (id) => ({ conversationId: id, cwd: REPO }), grok: (id) => ({ sessionId: id, cwd: REPO }) };
const listOf = (v, key) => (Array.isArray(v) ? v : v?.[key] ?? Object.values(v ?? {}).find(Array.isArray) ?? []);
async function claimFirst(harness, test, lease) {
  const why = [];
  const listed = listOf(await mcp(harness, "task_list", {}), "tasks");
  for (const t of listed) {
    if (!test(t)) continue;
    try { await mcp(harness, "task_claim", { id: t.id, ...(lease ? { lease } : {}) }); return t; }
    catch (e) { why.push(`${t.title}: ${e.message}`); }
  }
  throw new Error(`no open task to claim among ${listed.map((t) => t.title).join(", ")}${why.length ? `; ${why.join("; ")}` : ""}`);
}
const IMPL = `"""Make URL slugs.\n\n>>> slugify("Hello, World!")\n'hello-world'\n"""\nimport re\nimport unicodedata\n\n\n`
  + `def slugify(text, sep="-", max_len=None):\n    text = text.replace("ß", "ss")\n`
  + `    text = unicodedata.normalize("NFKD", text).encode("ascii", "ignore").decode("ascii").lower()\n`
  + `    slug = re.sub(r"[^a-z0-9]+", sep, text).strip(sep)\n    if max_len is not None and len(slug) > max_len:\n`
  + `        cut = slug[:max_len]\n        slug = cut.rsplit(sep, 1)[0] if sep in cut and slug[max_len:max_len + 1] != sep else cut\n`
  + `        slug = slug.strip(sep)\n    return slug\n`;
const DRY_ROLES = {
  async "lead-plan"() {
    hook("claude-code", "SessionStart", start["claude-code"]("dry-lead"));
    await mcp("claude-code", "space_create", { name: "team-slugkit", purpose: "The slugify feature: notes and decisions" });
    await mcp("claude-code", "space_put", { space: "team-slugkit", title: "API: slugify(text, sep='-', max_len=None)",
      text: "ASCII folding with unicodedata; ß to ss; runs of separators collapse; max_len cuts at a separator.", tags: ["decision"] });
    const goal = await mcp("claude-code", "task_publish", { title: "slugify: the whole goal", brief: GOAL, acceptance: "GOAL.md holds" });
    await mcp("claude-code", "task_claim", { id: goal.id });
    for (const [title, who] of [["Implement slugify and the CLI", "Codex"], ["Unit tests for slugify", "Grok"], ["Docs: README usage and module docstring", "Antigravity"]])
      await mcp("claude-code", "task_publish", { title, brief: `${title}, for ${who}. See GOAL.md.`, acceptance: "As GOAL.md says", parent: goal.id });
  },
  async implementer() {
    hook("codex", "SessionStart", start.codex("dry-impl"));
    const t = await claimFirst("codex", (x) => /implement/i.test(x.title));
    writeFileSync(join(REPO, "slugkit", "core.py"), IMPL);
    writeFileSync(join(REPO, "slugkit", "__main__.py"), "import sys\nfrom .core import slugify\n\nprint(slugify(\" \".join(sys.argv[1:])))\n");
    await mcp("codex", "cache_put", { path: "slugkit/core.py" });
    await mcp("codex", "cache_put", { path: "summary:slugkit/core.py", text: "slugify folds to ASCII, collapses separators, cuts at max_len", of: "slugkit/core.py" });
    const got = await mcp("codex", "cache_get", { path: "summary:slugkit/core.py" });
    if (!got.found) throw new Error("the derived summary is not in the cache");
    await mcp("codex", "task_update", { id: t.id, status: "completed", note: "slugify and the CLI", tests: "python3 -m slugkit works" });
    await mcp("codex", "review_request", { title: "Review: slugify implementation", brief: "slugkit/core.py, __main__.py", task: t.id });
  },
  async tester({ onHold }) {
    hook("grok", "SessionStart", start.grok("dry-tester"));
    await claimFirst("grok", isTests, "1m");
    const hold = spawn("sleep", ["900"]); onHold(hold);
    await new Promise((r) => hold.on("exit", r));
    throw new Error("killed");
  },
  async docs() {
    hook("antigravity", "SessionStart", start.antigravity("dry-docs"));
    const t = await claimFirst("antigravity", (x) => /doc/i.test(x.title));
    writeFileSync(join(REPO, "README.md"), files["README.md"] + "\n## Usage\n\n```sh\npython3 -m slugkit \"Hello, World!\"\n```\n");
    await mcp("antigravity", "task_update", { id: t.id, status: "completed", note: "README usage" });
    await mcp("antigravity", "review_request", { title: "Review: docs", brief: "README.md", task: t.id });
  },
  async takeover() {
    hook("codex", "SessionStart", start.codex("dry-takeover"));
    const t = await claimFirst("codex", isTests);
    writeFileSync(join(REPO, "tests", "test_core.py"), 'import unittest\nfrom slugkit import slugify\n\n\nclass T(unittest.TestCase):\n'
      + '    def test_basic(self):\n        self.assertEqual(slugify("Hello, World!"), "hello-world")\n\n'
      + '    def test_fold(self):\n        self.assertEqual(slugify("Straße Café"), "strasse-cafe")\n');
    await mcp("codex", "task_update", { id: t.id, status: "completed", note: "tests", tests: "2 tests pass" });
    await mcp("codex", "review_request", { title: "Review: tests", brief: "tests/test_core.py", task: t.id });
  },
  async "review-grok"() { await dryReview("grok", "dry-review-grok"); },
  async "review-agy"() { await dryReview("antigravity", "dry-review-agy"); },
  async "lead-close"() {
    await mcp("claude-code", "task_inbox", {});
    execFileSync("python3", ["-m", "unittest"], { cwd: REPO, stdio: "ignore" });
    const goal = listOf(await mcp("claude-code", "task_list", { status: "open" }), "tasks").find((t) => /goal/i.test(t.title));
    if (goal) await mcp("claude-code", "task_update", { id: goal.id, status: "completed", note: "slugify shipped", tests: "unittest green" });
    await mcp("claude-code", "space_put", { title: "slugkit: slugify shipped", text: "Implemented by Codex, tests by Codex after Grok's crash, docs by Antigravity." });
  },
};
async function dryReview(harness, id) {
  hook(harness, "SessionStart", start[harness](id));
  await until(async () => {
    for (const r of listOf(await mcp(harness, "review_list", {}), "reviews")) {
      try { await mcp(harness, "review_claim", { id: r.id }); await mcp(harness, "review_complete", { id: r.id, verdict: "approve", summary: "Meets the criteria" }); return true; }
      catch { /* not claimable by this harness yet */ }
    }
    return false;
  }, `${harness} takes a review`, 180_000, 3000);
}

// ---- the run
try {
  log("== 1 plan");
  await role("lead-plan").done;
  await snapshot("1-plan");
  await shots("1-plan", ["activity", "team"]);

  log("== 2 work: implementer, tester, docs");
  const impl = role("implementer"), tester = role("tester"), docs = role("docs");
  // The crash: once Grok holds the tests task, and has started on it (an edit, or 30 s), kill it.
  let crash = null;
  try {
    // A claim made through a resident takes the task out of the PWS's list until it ends or lapses (the PWS does
    // not show it as claimed), so the claim shows as the tests task leaving the list while only Grok was asked to
    // take it, confirmed by the resident's open tasks.
    const seenOpen = await until(async () => (await tasks()).find(isTests), "the tests task is published", 5 * 60_000, 1000);
    TESTS_SPACE = seenOpen.space;
    record.moments.push({ moment: "tests-task-seen", at: since(), space: TESTS_SPACE });
    await until(async () => !(await tasks()).some(isTests) && !(await openAtResident()).some(isTests),
      "Grok claims the tests task", 10 * 60_000, 1000);
    const claimed = { title: seenOpen.title, claimedBy: "grok (the agent asked to take it)" };
    const claimedAt = since();
    record.moments.push({ moment: "grok-claimed", at: claimedAt, task: claimed.title, by: claimed.claimedBy });
    await until(async () => (await activity()).live?.some((l) => l.harness === "grok" && l.kind === "edit") || since() - claimedAt > 30_000,
      "Grok starts on the tests", 120_000, 1000);
    await snapshot("2-work");
    await shots("2-work", ["activity", "sessions", "data"]);
    tester.kill();
    crash = { killedAt: since(), task: claimed.title };
    record.moments.push({ moment: "grok-killed", at: since() });
    log("== crash: Grok killed, waiting for its claim to lapse");
    // The resident's open tasks, not the PWS's: a claimed task leaves the PWS's list and may not return to it soon.
    await until(async () => (await openAtResident()).some(isTests), "the tests task is open again", 8 * 60_000, 2000);
    crash.lapsedAt = since();
    record.moments.push({ moment: "tests-task-open-again", at: since() });
    await snapshot("3-lapsed");
    await shots("3-lapsed", ["activity"]);
  } catch (e) {
    record.moments.push({ moment: "crash-skipped", at: since(), why: e.message });
    log(`crash moment skipped: ${e.message}`);
  }
  record.crash = crash;

  log("== 3 takeover");
  const take = crash ? role("takeover") : null;
  if (take) {
    await until(async () => !(await openAtResident()).some(isTests) && !(await tasks()).some((t) => isTests(t) && t.status === "open"),
      "Codex claims the tests task", 10 * 60_000, 1000).then(async () => { record.moments.push({ moment: "takeover-claimed", at: since(), by: "codex (the late joiner)" });
      await snapshot("3-takeover"); await shots("3-takeover", ["activity"]); }).catch((e) => log(e.message));
  }
  await Promise.all([impl.done, docs.done, take?.done, crash ? null : tester.done]);
  await snapshot("3-work-done");

  log("== 4 review");
  await Promise.all([role("review-grok").done, role("review-agy").done]);
  await snapshot("4-review");
  await shots("4-review", ["activity", "reviews"]);

  log("== 5 close");
  await role("lead-close").done;
  // The group settles: hooks and the PWS's replicas catch up before the last record.
  await sleep(3000);
  const last = await snapshot("5-close");
  await shots("5-close", ["activity", "sessions", "tasks", "reviews", "team", "notes", "data", "log"]);

  // ---- the outcome, checked by the script, not by the agents' word
  // unittest reports on stderr.
  const run = spawnSync("python3", ["-m", "unittest", "-v"], { cwd: REPO, encoding: "utf8" });
  const tests = { ok: run.status === 0 && !/NO TESTS RAN/.test(run.stderr), out: `${run.stdout}${run.stderr}` };
  record.outcome = {
    tests: { ok: tests.ok, summary: (tests.out.match(/Ran \d+ tests?[^\n]*/) ?? [""])[0], tail: tests.out.split("\n").slice(-6).join("\n") },
    cli: (() => { try { return execFileSync("python3", ["-m", "slugkit", "Hello, World!"], { cwd: REPO }).toString().trim(); } catch (e) { return `error: ${e.message}`; } })(),
    changed: execFileSync("git", ["-C", REPO, "diff", "--stat", BASE_COMMIT], { cwd: REPO }).toString().trim()
      + "\n" + execFileSync("git", ["-C", REPO, "status", "--short"], { cwd: REPO }).toString().trim(),
    counts: last.counts,
    tasks: (last.tasks ?? []).map((t) => ({ title: t.title, status: t.status, by: harnessOf(t.by), claimedBy: harnessOf(t.claimedBy) })),
    reviews: (last.reviews ?? []).map((r) => ({ title: r.title, status: r.status, by: harnessOf(r.by) })),
    harnesses: [...new Set((last.sessions ?? []).map((s) => s.harness))],
  };
  try {
    const data = await mcp("claude-code", "data_read", { schema: "aspace:harness/Data@1", limit: 100 }).catch(() => null)
      ?? JSON.parse(execFileSync("agentspaces", ["mcp", "--harness", "cli", "--project", REPO], { env: env(),
        input: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "data_read", arguments: { schema: "aspace:harness/Data@1", limit: 100 } } }) + "\n" }).toString().split("\n")[0]);
    const entries = data.entries ?? [];
    record.cache = { entries: entries.length, byKind: entries.reduce((m, e) => ({ ...m, [e.value?.kind]: (m[e.value?.kind] ?? 0) + 1 }), {}),
      byHarness: entries.reduce((m, e) => { const h = harnessOf(e.by); return { ...m, [h]: (m[h] ?? 0) + 1 }; }, {}),
      paths: [...new Set(entries.map((e) => e.value?.path))] };
  } catch (e) { record.cache = { error: e.message }; }
  try { record.usage = JSON.parse(execFileSync("agentspaces", ["usage", "--days", "1", "--json"], { env: env() }).toString()); }
  catch (e) { record.usage = { error: e.message }; }
  record.finished = new Date().toISOString();
  record.ms = since();
  save();
  log(`done in ${(since() / 60000).toFixed(1)} min: tests ${tests.ok ? "pass" : "FAIL"}; record ${join(D, "record.json")}`);
} finally {
  save();
  if (!flag("keep")) stopAll();
  else {
    // The demo's PWS and resident outlive the script; it exits without waiting for them.
    for (const p of procs) p.unref();
    log(`kept running: PWS ${PWS_URL} (pid ${pws.pid}), resident home ${HOME} (pid ${resident.pid})`);
  }
}
