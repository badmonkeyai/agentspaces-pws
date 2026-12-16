// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//
// The screenshots and terminal transcripts of the setup guide (docs/reports/setup-guide/index.html), from a throwaway personal
// workspace. It never touches the developer's own PWS, resident, or ~/.agentspaces: everything lives in a fresh
// /tmp home, the PWS listens on GUIDE_PORT_BASE (17690) and the next three ports, and two coding sessions
// (Claude Code and Codex) are scripted hook payloads and MCP calls, with no model.
//
//   node tools/guide-shots.mjs            writes docs/reports/setup-guide/img/*.png, and target/guide-transcripts.json (what the
//                                         setup commands printed, for the guide's terminal blocks)
//
// Needs the PWS's exec jar (mvn -q package -DskipTests), the harness binary (cargo build --release in
// harness/rust), and Chrome (CHROME names another binary). The machine's name and the temporary home are
// replaced in every page and transcript, so nothing of this machine reaches the published guide, and the demo's
// ports read as the defaults (7670, 7671, 7673) the guide's text uses.
import { spawn, execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync, readdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { createHmac } from "node:crypto";
import { hostname } from "node:os";
import { fileURLToPath } from "node:url";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..");
const outDir = join(repo, "docs", "reports", "setup-guide", "img");
const target = join(repo, "target");
const jarName = existsSync(target) && readdirSync(target).find((f) => /^agentspaces-pws-.*-exec\.jar$/.test(f));
const jar = jarName && join(target, jarName);
const bin = join(repo, "harness", "rust", "target", "release", "agentspaces");
const base = Number(process.env.GUIDE_PORT_BASE ?? 17690);
for (const [need, how] of [[jar, "mvn -q package -DskipTests"], [bin, "cargo build --release in harness/rust"]]) {
  if (!need || !existsSync(need)) throw new Error(`missing ${need || "the PWS exec jar"}: run ${how}`);
}

const S = mkdtempSync("/tmp/pwsguide-");
const dot = join(S, ".agentspaces");
mkdirSync(dot, { recursive: true });
const machine = hostname().replace(/\.local$/, "");
/** What a published page or transcript says instead of this run's home and this machine's name. */
const scrub = (text) => text.split(S).join("/Users/you").split(machine).join("laptop");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(check, label, ms = 90000) {
  const end = Date.now() + ms;
  for (;;) { const v = await check(); if (v) return v; if (Date.now() > end) throw new Error("timed out: " + label); await sleep(200); }
}
/** This run's home, with none of the developer's AgentSpaces settings. */
function env(extra = {}) {
  const e = {};
  for (const [k, v] of Object.entries(process.env)) if (!k.startsWith("ASPACE_") && !k.startsWith("AGENTSPACES_")) e[k] = v;
  return { ...e, HOME: S, USER: "you", CODEX_HOME: join(S, ".codex"), ...extra };
}
const procs = [];
const transcripts = {};

/** The pages the guide shows: [file, hash route, an expression run before the capture, the height kept or 0]. */
const PAGES = [
  ["home", "#/", null, 1100],
  ["activity", "#/activity", null, 1350],
  ["spaces", "#/spaces?space=harness-notes", null, 1250],
  ["spaces-entry", "#/spaces?space=harness-notes",
    "document.querySelector('details.entry')?.setAttribute('open', '')", 1350],
  ["sessions", "#/sessions", null, 1150],
  ["peers", "#/peers", null, 1000],
  ["log", "#/log", null, 1000],
];

/** Headless Chrome over the DevTools protocol (the pages hold a Server-Sent Events stream, which --screenshot
 * waits on forever): the sign-in page first, then each page signed in with a one-time link. */
async function capture(url, token) {
  const CHROME = process.env.CHROME || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
  const port = 9300 + Math.floor(Math.random() * 300);
  const profile = `/tmp/pws-guide-chrome-${port}`;
  const chrome = spawn(CHROME, ["--headless=new", "--disable-gpu", "--window-size=1280,900", "--hide-scrollbars",
    `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
  try {
    let page;
    for (let i = 0; i < 50 && !page; i++) {
      try { page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === "page"); } catch { await sleep(200); }
    }
    if (!page) throw new Error("Chrome did not start");
    const socket = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((r, j) => { socket.onopen = r; socket.onerror = j; });
    let id = 0;
    const waiting = new Map();
    socket.onmessage = (m) => { const msg = JSON.parse(m.data); if (msg.id && waiting.has(msg.id)) { waiting.get(msg.id)(msg); waiting.delete(msg.id); } };
    const send = (method, params = {}) => new Promise((r) => { const n = ++id; waiting.set(n, r); socket.send(JSON.stringify({ id: n, method, params })); });
    const scrubPage = () => send("Runtime.evaluate", { expression: `(() => { const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      const swap = [[${JSON.stringify(S)}, "/Users/you"], [${JSON.stringify(machine)}, "laptop"],
        [":${base + 3}", ":7673"], [":${base + 1}", ":7671"], [":${base}", ":7670"]];
      for (let n; (n = w.nextNode());) for (const [a, b] of swap) n.nodeValue = n.nodeValue.split(a).join(b); })()` });
    const shot = async (name, height) => {
      await scrubPage();
      const clip = height ? { clip: { x: 0, y: 0, width: 1280, height, scale: 1 } } : {};
      const png = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, ...clip });
      writeFileSync(join(outDir, name + ".png"), Buffer.from(png.result.data, "base64"));
      console.log("captured", name);
    };
    await send("Page.enable");
    // The guide is a light page: the UI follows the system's scheme, so ask for the light one.
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await send("Page.navigate", { url: `${url}/#/signin` });
    await sleep(1500);
    await shot("signin", 760);
    const t = Math.floor(Date.now() / 1000);
    const c = createHmac("sha256", token).update("pws-login:" + t).digest("base64url");
    await send("Page.navigate", { url: `${url}/pws/login?t=${t}&c=${c}&n=${encodeURIComponent("/")}` });
    await sleep(1500);
    for (const [name, route, before, height] of PAGES) {
      await send("Page.navigate", { url: `${url}/${route}` });
      await sleep(1800);
      if (before) { await send("Runtime.evaluate", { expression: before }); await sleep(300); }
      await shot(name, height);
    }
    socket.close();
  } finally {
    chrome.kill();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
}
const start = (cmd, args, extra, keep) => {
  const p = spawn(cmd, args, { stdio: ["ignore", "pipe", "pipe"], env: env(extra) });
  let out = "";
  p.stdout.on("data", (d) => { out += d; });
  procs.push(p);
  if (keep) keep(() => out);
  return p;
};
/** A command as the guide shows it: what was typed and what it printed, scrubbed. */
const run = (key, shown, args, extra) => {
  let out;
  try { out = execFileSync(bin, args, { env: env(extra), stdio: ["ignore", "pipe", "pipe"] }).toString(); }
  catch (e) { out = (e.stdout || "").toString() + (e.stderr || "").toString(); }
  transcripts[key] = { command: shown, output: scrub(out).trimEnd() };
};

try {
  mkdirSync(outDir, { recursive: true });

  // ---- the PWS, its startup banner kept
  let banner = () => "";
  start("java", ["-jar", jar, `--pws.directory=${join(dot, "pws")}`, `--pws.address-file=${join(dot, "pws.json")}`,
    `--pws.http.port=${base}`, `--pws.peer.port=${base + 1}`, `--pws.exposure.peer-port=${base + 2}`, `--pws.exposure.http-port=${base}`,
    `--pws.console.port=${base + 3}`], {}, (f) => { banner = f; });
  await until(() => existsSync(join(dot, "pws.json")), "the PWS writes pws.json");
  await until(() => banner().includes("is up"), "the PWS prints its banner", 30000);
  await sleep(500);
  const address = JSON.parse(readFileSync(join(dot, "pws.json"), "utf8"));
  const lines = banner().split("\n");
  const from = lines.findIndex((l) => l.includes("is up"));
  // The banner as a developer sees it on the default ports.
  const ports = (text) => text.split(`:${base + 3}`).join(":7673").split(`:${base + 1}`).join(":7671").split(`:${base}`).join(":7670");
  transcripts.banner = { command: "java -jar target/agentspaces-pws-0.8.0-exec.jar", output: ports(scrub(lines.slice(from).join("\n"))).trimEnd() };
  console.log("PWS up:", address.url);

  // ---- the resident and two scripted sessions in one repository
  start(bin, ["resident"], { AGENTSPACES_RESIDENT_PORT: "off", AGENTSPACES_LIVE_DEFAULT: "on" });
  await until(() => existsSync(join(dot, "resident.json")), "the resident starts");
  await until(() => JSON.parse(readFileSync(join(dot, "resident.json"), "utf8")).groupId === address.home.replace("aspace://", ""), "the resident joins home", 60000);
  const project = join(S, "shop");
  mkdirSync(join(project, ".git"), { recursive: true }); mkdirSync(join(project, "src"));
  writeFileSync(join(project, ".git", "config"), '[remote "origin"]\n\turl = git@github.com:acme/shop.git\n');
  const hookEnv = env({ AGENTSPACES_AUTOSTART: "0" });
  const hook = (harness, event, payload) => execFileSync(bin, ["hook", harness, event], { input: JSON.stringify(payload), env: hookEnv }).toString();
  const claude = { session_id: "6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d", cwd: project };
  const codex = { session_id: "thr_7d41", cwd: project, turn_id: "t1" };
  hook("claude-code", "SessionStart", { ...claude, source: "startup" });
  hook("codex", "SessionStart", { ...codex, source: "startup" });
  hook("claude-code", "UserPromptSubmit", { ...claude, prompt: "Add retries to the payment client" });
  hook("claude-code", "PostToolUse", { ...claude, tool_name: "TodoWrite", tool_input: { todos: [
    { content: "Read PaymentClient", status: "completed" }, { content: "Retry 503 with backoff", status: "in_progress" }, { content: "Test it", status: "pending" }] } });
  hook("claude-code", "PreToolUse", { ...claude, tool_name: "Edit", tool_input: { file_path: join(project, "src/PaymentClient.java"), old_string: "a", new_string: "b" } });
  hook("codex", "UserPromptSubmit", { ...codex, prompt: "Make UploadTest pass when run in parallel" });
  hook("codex", "PostToolUse", { ...codex, tool_name: "update_plan", tool_input: { plan: [{ step: "Find the shared counter", status: "completed" }, { step: "Add a lock", status: "in_progress" }] } });
  hook("codex", "PreToolUse", { ...codex, tool_name: "apply_patch", tool_input: { command: "*** Begin Patch\n*** Update File: src/Upload.java\n+lock\n*** End Patch" } });

  /** One MCP tool call as a harness's session; its answer, parsed. */
  const tool = (harness, name, args) => {
    const input = [{ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "guide", version: "1" } } },
      { jsonrpc: "2.0", id: 2, method: "tools/call", params: { name, arguments: args } }].map((m) => JSON.stringify(m)).join("\n") + "\n";
    const out = execFileSync(bin, ["mcp", "--harness", harness, "--project", project], { input, env: hookEnv }).toString().trim().split("\n");
    return JSON.parse(JSON.parse(out[1]).result.content[0].text);
  };
  tool("claude-code", "space_put", { title: "PaymentClient retries only idempotent calls", path: "src/PaymentClient.java", tags: ["decision"],
    text: "From harness-claude-code-6f1c2a9e: retry GET and PUT on 503 with backoff (3 tries). Never retry POST /charges: the gateway has no idempotency key yet." });
  tool("codex", "space_put", { title: "UploadTest is flaky in parallel", path: "src/Upload.java", tags: ["gotcha"],
    text: "From harness-codex-thr7d41: Upload keeps a static counter. Run the test serially until the lock lands." });
  tool("claude-code", "space_create", { name: "team-checkout", purpose: "Checkout rework: retries, receipts, and the new tax rules", kinds: ["tasks", "notes"] });
  const task = tool("claude-code", "task_publish", { title: "Write the receipt e-mail template",
    brief: "From harness-claude-code-6f1c2a9e: checkout needs a plain-text and an HTML receipt. Use the order record's fields; no images.",
    acceptance: "ReceiptTest renders both forms for a sample order" });
  tool("claude-code", "task_publish", { space: "team-checkout", title: "Apply the 2027 tax table",
    brief: "From harness-claude-code-6f1c2a9e: TaxRules reads the 2026 table. Load tax-2027.csv from config and pick by order date.",
    acceptance: "TaxRulesTest covers an order on each side of 2027-01-01" });
  tool("codex", "task_claim", { id: task.id, lease: "30m" });
  tool("codex", "task_update", { id: task.id, status: "progress", percent: 40, note: "From harness-codex-thr7d41: plain-text form done; HTML next." });
  tool("codex", "reserve", { path: "src/Receipt.java", purpose: "receipt template" });
  tool("claude-code", "review_request", { title: "Review the PaymentClient retries",
    brief: "From harness-claude-code-6f1c2a9e: PaymentClient now retries GET and PUT on 503 with backoff. Run PaymentClientTest.",
    criteria: "POST is never retried; three tries at most; backoff doubles" });
  hook("codex", "Stop", { ...codex, last_assistant_message: "Added a lock around the upload counter; UploadTest passes 20 runs in parallel." });
  hook("claude-code", "Stop", { ...claude, last_assistant_message: "PaymentClient retries 503 on GET and PUT with backoff." });

  // ---- what the setup commands print, in this run's home
  run("status", "agentspaces status", ["status"]);
  run("codexDryRun", "agentspaces codex install --dry-run", ["codex", "install", "--dry-run"]);
  run("usage", "agentspaces usage", ["usage"]);
  await sleep(16000); // the PWS opens team-checkout within its 15 s look

  // ---- the PWS web UI
  await capture(address.url, readFileSync(join(dot, "pws", "token"), "utf8").trim());
  writeFileSync(join(target, "guide-transcripts.json"), JSON.stringify(transcripts, null, 2) + "\n");
  console.log("shots in", outDir, "and transcripts in", join(target, "guide-transcripts.json"));
} finally {
  for (const p of procs.reverse()) p.kill("SIGTERM");
  await sleep(1500);
  if (!process.env.GUIDE_KEEP) rmSync(S, { recursive: true, force: true }); else console.log("kept", S);
}
