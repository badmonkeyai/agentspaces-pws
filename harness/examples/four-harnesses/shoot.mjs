// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//
// Screenshots of a PWS's web UI at one moment: headless Chrome over the DevTools protocol signs in with a one-time
// link made from the PWS's token (as tools/a11y.mjs does) and saves a PNG of each route asked for. Over the protocol,
// not --screenshot: the pages hold a Server-Sent Events stream open, so the network never goes quiet.
//
//   import { shoot } from "./shoot.mjs";
//   await shoot({ pws: "http://127.0.0.1:17670", dir: "<pws directory>", out: "<folder>",
//                 pages: [{ name: "activity", route: "/activity?group=<key>" }], full: true,
//                 redact: { "my-mac": "workstation" } });

import { spawn } from "node:child_process";
import { createHmac } from "node:crypto";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const CHROME = process.env.CHROME || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Saves `<out>/<name>.png` for each page; answers the files written. */
export async function shoot({ pws, dir, out, pages, full = true, width = 1360, height = 900, settleMs = 1800, redact = {} }) {
  const token = readFileSync(join(dir, "token"), "utf8").trim();
  const link = (route) => {
    const t = Math.floor(Date.now() / 1000);
    const c = createHmac("sha256", token).update("pws-login:" + t).digest("base64url");
    return `${pws}/pws/login?t=${t}&c=${c}&n=${encodeURIComponent(route)}`;
  };
  mkdirSync(out, { recursive: true });
  const port = 9600 + Math.floor(Math.random() * 300);
  const profile = join(out, `.chrome-${port}`);
  const chrome = spawn(CHROME, ["--headless=new", "--disable-gpu", `--window-size=${width},${height}`, "--hide-scrollbars",
    `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
  const written = [];
  try {
    let target;
    for (let i = 0; i < 75 && !target; i++) {
      try { target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === "page"); }
      catch { await sleep(200); }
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
    await send("Page.enable");
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await send("Page.navigate", { url: link("/") });
    await sleep(settleMs);
    for (const page of pages) {
      await send("Page.navigate", { url: `${pws}/#${page.route}` });
      await sleep(settleMs);
      // Display-only replacements (a machine's name, say), in text and hover titles, just before the capture.
      if (Object.keys(redact).length) await send("Runtime.evaluate", { expression: `(() => {
        const map = Object.entries(${JSON.stringify(redact)}).filter(([a]) => a);
        const swap = (s) => map.reduce((t, [a, b]) => t.split(a).join(b), s);
        const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
        for (let n = w.nextNode(); n; n = w.nextNode()) n.nodeValue = swap(n.nodeValue);
        document.querySelectorAll("[title]").forEach((e) => { e.title = swap(e.title); });
      })()` });
      const png = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: full });
      const file = join(out, `${page.name}.png`);
      writeFileSync(file, Buffer.from(png.result.data, "base64"));
      written.push(file);
    }
    ws.close();
  } finally {
    chrome.kill();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  return written;
}
