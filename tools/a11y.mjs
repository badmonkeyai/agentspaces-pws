// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//
// The accessibility check of the PWS's pages (agentspaces-pws.md PWS-Q-UX-02): headless Chrome over the
// DevTools protocol signs in with a one-time link, opens every page in the light and the dark scheme,
// and runs axe-core's WCAG 2.1 A and AA rules. Needs Chrome and axe-core; not part of verify.sh.
//
//   node tools/a11y.mjs --axe <path to axe.min.js> [--pws http://127.0.0.1:7670] [--dir ~/.agentspaces/pws]
//                       [--shots <folder>]   also saves a PNG of each page in each scheme
//                       [--full]             with --shots, the whole page rather than the window
//
// It drives Chrome over the protocol, not with --screenshot: the pages hold a Server-Sent Events stream
// open, and headless Chrome's --virtual-time-budget waits for the network to go quiet, which it never does.
//
// Exits 1 when a page has a serious or critical violation, and prints every violation.
import { spawn } from "node:child_process";
import { createHmac } from "node:crypto";
import { readFileSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const arg = (name, fallback) => {
  const i = process.argv.indexOf("--" + name);
  return i > 0 ? process.argv[i + 1] : fallback;
};
const pws = arg("pws", "http://127.0.0.1:7670").replace(/\/$/, "");
const dir = arg("dir", join(homedir(), ".agentspaces", "pws"));
const axePath = arg("axe", process.env.AXE);
const shots = arg("shots", null);
const full = process.argv.includes("--full");
if (!axePath) {
  console.error("a11y: pass --axe <path to axe-core's axe.min.js> (npm install axe-core puts it in node_modules/axe-core)");
  process.exit(2);
}
const axe = readFileSync(axePath, "utf8");
const token = readFileSync(join(dir, "token"), "utf8").trim();
const CHROME = process.env.CHROME || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const PAGES = ["/", "/activity", "/groups", "/spaces", "/sessions", "/files", "/peers", "/access", "/log", "/signin"];

function link(route) {
  const t = Math.floor(Date.now() / 1000);
  const c = createHmac("sha256", token).update("pws-login:" + t).digest("base64url");
  return `${pws}/pws/login?t=${t}&c=${c}&n=${encodeURIComponent(route)}`;
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const port = 9300 + Math.floor(Math.random() * 300);
const profile = `/tmp/pws-a11y-${port}`;
const chrome = spawn(CHROME, ["--headless=new", "--disable-gpu", "--window-size=1280,900",
  `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
let failed = false;
try {
  let target;
  for (let i = 0; i < 50 && !target; i++) {
    try {
      target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === "page");
    } catch { await sleep(200); }
  }
  if (!target) throw new Error("Chrome did not start");
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0;
  const waiting = new Map();
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    if (msg.id && waiting.has(msg.id)) { waiting.get(msg.id)(msg); waiting.delete(msg.id); }
  };
  const send = (method, params = {}) => new Promise((r) => { const n = ++id; waiting.set(n, r); ws.send(JSON.stringify({ id: n, method, params })); });
  const evaluate = async (expression) => {
    const res = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (res.result?.exceptionDetails) throw new Error(JSON.stringify(res.result.exceptionDetails));
    return res.result?.result?.value;
  };
  await send("Page.enable");
  await send("Page.navigate", { url: link("/") });
  await sleep(1500);
  for (const scheme of ["light", "dark"]) {
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: scheme }] });
    for (const page of PAGES) {
      await send("Page.navigate", { url: `${pws}/#${page}` });
      await sleep(1200);
      await evaluate(axe);
      const violations = await evaluate(`axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"] } })
        .then((r) => r.violations.map((v) => ({ id: v.id, impact: v.impact, help: v.help, nodes: v.nodes.length,
          targets: v.nodes.slice(0, 3).map((n) => n.target.join(" ")) })))`);
      if (shots) {
        const { mkdirSync, writeFileSync } = await import("node:fs");
        mkdirSync(shots, { recursive: true });
        const png = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: full });
        writeFileSync(join(shots, `${scheme}-${page === "/" ? "home" : page.slice(1)}.png`), Buffer.from(png.result.data, "base64"));
      }
      const serious = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
      if (serious.length) failed = true;
      console.log(`${scheme.padEnd(5)} ${page.padEnd(10)} ${violations.length ? violations.length + " violation(s)" : "clean"}`);
      for (const v of violations) console.log(`      ${v.impact}: ${v.id} (${v.nodes}) ${v.help} :: ${v.targets.join(" | ")}`);
    }
  }
  ws.close();
} finally {
  chrome.kill();
  await sleep(300);
  rmSync(profile, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
