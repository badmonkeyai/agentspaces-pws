// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//
// The PWS web UI (agentspaces-pws.md section 4.4, PWS-Q-UX-01/02): hash routes over the read-only API.
// Everything a peer wrote reaches the page as text nodes, never as HTML.

const API = "/pws/api/v1/";
const main = document.getElementById("main");
const status = document.getElementById("status");
let timer = null;

function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === false || v == null) continue;
    if (k === "on") for (const [ev, fn] of Object.entries(v)) el.addEventListener(ev, fn);
    else if (k === "class") el.className = v;
    else el.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of children.flat()) if (c != null && c !== false) el.append(c instanceof Node ? c : String(c));
  return el;
}

function say(text) {
  status.textContent = text;
  if (text) setTimeout(() => { if (status.textContent === text) status.textContent = ""; }, 4000);
}

async function api(path) {
  const res = await fetch(API + path, { credentials: "same-origin", headers: { Accept: "application/json" } });
  if (res.status === 401) { location.hash = "#/signin"; throw new Error("signed out"); }
  if (!res.ok) throw new Error((await res.json().catch(() => ({}))).error || res.statusText);
  return res.json();
}

async function change(method, path, body) {
  const res = await fetch(API + path, { method, credentials: "same-origin",
    headers: body === undefined ? {} : { "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body) });
  const json = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(json.error || res.statusText);
  return json;
}

// A change to the groups restarts the PWS in place; wait for it, then say how it went.
async function afterRestart(what) {
  say(what + ": the PWS is restarting.");
  const started = Date.now();
  await new Promise((r) => setTimeout(r, 400));
  while (Date.now() - started < 60000) {
    try {
      const s = await api("status");
      if (!s.restarting && s.lastRestart) {
        if (s.lastRestart.ok) say(what + ": done.");
        else say(what + " failed and was undone: " + s.lastRestart.error);
        return render();
      }
    } catch { /* restarting */ }
    await new Promise((r) => setTimeout(r, 500));
  }
  say(what + ": the PWS did not come back within a minute; check its log.");
}

function connectCard(g, s) {
  const seed = s.peerEndpoint.replace("tcp://", "");
  const starter = `agentspaces:
  groups:
    - name: ${g.name}
      join: ${g.id}
      bootstrap:
        order: [ url ]
        url: ${s.url}/.well-known/agentspaces/beacon.json
        url-allow-plain: true
        url-allow-private: true
`;
  const groovy = `agentspaces:
  bind: 127.0.0.1:0
  security: { profile: dev-local }
  groups:
    - name: ${g.name}
      join: ${g.id}
      seeds: [ "${seed}" ]
`;
  const aspace = `ASPACE_SEEDS=${s.peerEndpoint} ASPACE_JOIN=${g.id} ASPACE_PROFILE=dev-local aspace status`;
  const desktop = `AGENTSPACES_DEV_SEED=${seed} AGENTSPACES_DEV_GROUP=${g.key} npm start`;
  const block = (title, text, note) => h("div", {}, h("h3", {}, title), note ? h("p", { class: "muted" }, note) : null,
    h("pre", {}, text), copyButton(text));
  const invite = g.admission === "invite";
  return h("details", { class: "connect" }, h("summary", {}, "Connect a client"),
    invite ? h("p", { class: "lede" }, "This group admits by invite. Your own Rust harness, Groovy console (Configure peer…), "
      + "and Desktop join with this PWS's local invite on their own. Any other client needs an invite key (Access page) "
      + "or an approved join request; with the settings below alone it connects but is never admitted.") : null,
    block("A Spring Boot starter peer", starter),
    block("The Groovy console", groovy, "The peer YAML of a notebook."),
    block("aspace (Rust)", aspace),
    block("AgentSpaces Desktop", desktop, "Run in the Desktop checkout."),
    h("p", { class: "muted" }, "The Rust harness, the Groovy console, and Desktop find this PWS through ~/.agentspaces/pws.json on their own."));
}

function params() {
  const [path, query] = location.hash.slice(1).split("?");
  return { path: path || "/", q: new URLSearchParams(query || "") };
}

function link(path, q) {
  const s = new URLSearchParams(q).toString();
  return "#" + path + (s ? "?" + s : "");
}

function short(id) {
  if (!id) return "";
  const s = String(id).replace("aspace://", "");
  return s.length > 14 ? s.slice(0, 6) + "…" + s.slice(-6) : s;
}

// What a coding harness is called in a line ("claude: ..."), and in a heading.
const HARNESS = { "claude-code": "claude", codex: "codex", antigravity: "antigravity", grok: "grok", cli: "cli", mcp: "mcp" };
const HARNESS_TITLE = { "claude-code": "Claude Code", codex: "Codex", antigravity: "Antigravity", grok: "Grok", cli: "CLI" };

// An agent's local name (the part after its peer id), or "" for a peer writing as itself.
function localOf(id) {
  const s = String(id || "");
  if (s.includes("/")) return s.slice(s.indexOf("/") + 1);
  return s.startsWith("harness-") ? s : "";
}

// Who wrote it, as a person reads it: "claude" or "codex" for a coding session's agent
// (harness-claude-code-31e10ec4), the harness a record names when it names one, the agent's own name
// otherwise, and "peer zFfQg1…" for a peer writing as itself.
function who(id, harness) {
  if (harness && HARNESS[harness]) return HARNESS[harness];
  const local = localOf(id);
  if (!local) return id ? "peer " + short(id) : "";
  const m = /^harness-(claude-code|codex|antigravity|grok|cli|mcp|[a-z]+?)-(.+)$/.exec(local);
  if (m) return HARNESS[m[1]] || m[1];
  return local.length > 24 ? short(local) : local;
}

// The session a coding session's agent belongs to (its id's tail), for the detail line.
function sessionOf(id) {
  const m = /^harness-(?:claude-code|[a-z]+?)-(.+)$/.exec(localOf(id));
  return m ? m[1] : "";
}

// A name with the full id on hover and for screen readers' detail.
function person(id, harness) {
  return h("span", { class: "who", title: id || "" }, who(id, harness));
}

function when(iso) {
  if (!iso) return "";
  const d = new Date(iso);
  return isNaN(d) ? String(iso) : d.toLocaleString();
}

function ago(iso) {
  const t = Date.parse(iso || "");
  if (isNaN(t)) return "";
  const s = Math.max(0, Math.round((Date.now() - t) / 1000));
  if (s < 60) return s + " s ago";
  if (s < 3600) return Math.round(s / 60) + " min ago";
  if (s < 86400) return Math.round(s / 3600) + " h ago";
  return Math.round(s / 86400) + " d ago";
}

// A time to come as "in 4 min", with the full date on hover.
function until(iso) {
  const t = Date.parse(iso || "");
  if (isNaN(t)) return "";
  const s = Math.round((t - Date.now()) / 1000);
  const text = s <= 0 ? "expired" : s < 60 ? "in " + s + " s" : s < 3600 ? "in " + Math.round(s / 60) + " min"
    : s < 86400 ? "in " + Math.round(s / 3600) + " h" : "in " + Math.round(s / 86400) + " d";
  return h("time", { datetime: iso, title: when(iso) }, text);
}

// A time as "4 min ago", with the full date on hover.
function age(iso) {
  return h("time", { datetime: iso || "", title: when(iso) }, ago(iso));
}

// A task's or review's state as a chip: open, claimed, progress, completed, failed, approve, changes, comment.
function statusChip(status, extra) {
  return h("span", { class: "chip st-" + String(status || "").replace(/[^a-z]/g, "") }, status + (extra ? " " + extra : ""));
}

/** A line diff of two texts (LCS), as rows of [op, line]: " " same, "-" only in the older, "+" only in the newer. */
function lineDiff(older, newer) {
  const a = older.split("\n"), b = newer.split("\n");
  if (a.length * b.length > 4_000_000) return null;
  const w = b.length + 1, len = new Uint32Array((a.length + 1) * w);
  for (let i = a.length - 1; i >= 0; i--)
    for (let j = b.length - 1; j >= 0; j--)
      len[i * w + j] = a[i] === b[j] ? len[(i + 1) * w + j + 1] + 1 : Math.max(len[(i + 1) * w + j], len[i * w + j + 1]);
  const out = [];
  let i = 0, j = 0;
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) { out.push([" ", a[i]]); i++; j++; }
    else if (len[(i + 1) * w + j] >= len[i * w + j + 1]) out.push(["-", a[i++]]);
    else out.push(["+", b[j++]]);
  }
  while (i < a.length) out.push(["-", a[i++]]);
  while (j < b.length) out.push(["+", b[j++]]);
  return out;
}

/** The diff rows with unchanged runs folded to three lines of context around each change. */
function diffView(rows) {
  const keep = rows.map((r, i) => r[0] !== " " || rows.slice(Math.max(0, i - 3), i + 4).some((x) => x[0] !== " "));
  const lines = [];
  let skipped = 0;
  rows.forEach((r, i) => {
    if (!keep[i]) { skipped++; return; }
    if (skipped) { lines.push(h("span", { class: "diff-skip" }, "\u2026 " + skipped + " unchanged line" + (skipped === 1 ? "" : "s") + "\n")); skipped = 0; }
    lines.push(h("span", { class: r[0] === "+" ? "diff-add" : r[0] === "-" ? "diff-del" : "" }, r[0] + " " + r[1] + "\n"));
  });
  if (skipped) lines.push(h("span", { class: "diff-skip" }, "\u2026 " + skipped + " unchanged line" + (skipped === 1 ? "" : "s") + "\n"));
  return h("pre", { class: "diff" }, lines);
}

/**
 * The harness file history (harness-file-history): each repository tree, its current files, and a file's versions,
 * with one version's text and a diff against another.
 */
async function repoSections(key, q) {
  const repos = await api("groups/" + key + "/repos").catch(() => []);
  const repo = q.get("repo"), file = q.get("file");
  const out = [h("h2", {}, "Repositories"),
    h("p", { class: "muted" }, "The current files coding sessions read or edited, one tree per repository. Every version is kept 7 days, " +
      "at least the last 500. Pick a file to see its versions and compare two."),
    table([["Repository"], ["Files", "num"], ["Harnesses"], ["Newest change"]], repos.map((r) => h("tr", {},
      h("td", {}, h("a", { href: link("/files", { group: key, repo: r.id }), "aria-current": r.id === repo ? "true" : null },
        h("span", { class: "id" }, r.id))),
      h("td", { class: "num" }, String(r.files ?? "")),
      h("td", {}, (r.harnesses || []).map((x) => h("span", { class: "chip" }, x))),
      h("td", {}, r.newest ? when(r.newest) : (r.error ? h("span", { class: "muted" }, "loading") : "")))))];
  if (!repo) return out;
  const files = await api("groups/" + key + "/repos/" + repo + "/files").catch(() => []);
  out.push(h("h3", {}, "Current files"),
    table([["File"], ["Size", "num"], ["Last change"], ["By"], ["When"]], files.map((f) => h("tr", {},
      h("td", {}, h("a", { href: link("/files", { group: key, repo, file: f.path }), "aria-current": f.path === file ? "true" : null }, f.path)),
      h("td", { class: "num" }, bytes(f.size)), h("td", {}, h("span", { class: "chip" }, f.kind)),
      h("td", {}, f.harness), h("td", {}, when(f.at))))));
  if (!file) return out;
  const versions = await api("groups/" + key + "/repos/" + repo + "/history?limit=200&path=" + encodeURIComponent(file)).catch(() => []);
  const shown = q.get("a") || (versions[0] && versions[0].version) || "";
  const against = q.get("b") || "";
  const at = (v) => link("/files", { group: key, repo, file, a: v, b: against });
  out.push(h("h3", {}, file + ": " + versions.length + " version" + (versions.length === 1 ? "" : "s")),
    table([["When"], ["Kind"], ["By"], ["Size", "num"], ["Show"], ["Compare"]], versions.map((v) => h("tr", {},
      h("td", {}, when(v.at)), h("td", {}, h("span", { class: "chip" }, v.kind)),
      h("td", {}, v.harness, h("div", { class: "id muted" }, short(v.session))), h("td", { class: "num" }, bytes(v.size)),
      h("td", {}, v.version === shown ? h("b", {}, "shown") : h("a", { href: at(v.version) }, "Show")),
      h("td", {}, v.version === shown ? "" : v.version === against ? h("b", {}, "compared") :
        h("a", { href: link("/files", { group: key, repo, file, a: shown, b: v.version }) }, "Compare with shown"))))));
  if (!shown) return out;
  const text = (v) => api("groups/" + key + "/repos/" + repo + "/text?path=" + encodeURIComponent(file) + "&version=" + encodeURIComponent(v));
  const one = await text(shown).catch((e) => ({ error: String(e.message || e) }));
  if (one.error) { out.push(h("p", { class: "empty" }, "That version's text is not available here yet: " + one.error)); return out; }
  if (against) {
    const two = await text(against).catch(() => null);
    const older = two && new Date(two.at) <= new Date(one.at) ? two : one, newer = older === one ? two : one;
    const rows = two ? lineDiff(older.text, newer.text) : null;
    out.push(h("h3", {}, "Changes from " + when(older.at) + " to " + when(newer.at)),
      rows ? diffView(rows) : h("p", { class: "empty" }, "Too large to compare here; download both versions instead."));
  } else {
    out.push(h("h3", {}, "As of " + when(one.at) + (one.truncated ? " (first 2 MiB)" : "")), h("pre", { class: "file-text" }, one.text));
  }
  return out;
}

/** Items grouped by a key, in the order each key first appears (the API lists the newest first). */
function grouped(items, keyOf) {
  const groups = new Map();
  for (const item of items) {
    const k = keyOf(item);
    if (!groups.has(k)) groups.set(k, []);
    groups.get(k).push(item);
  }
  return [...groups.entries()];
}

/** One version of a swarm file, for the list a grouped row opens. */
function versionLine(f) {
  return h("li", {}, h("span", { class: "id" }, short(f.root)), " ", bytes(f.bytes), ", ", when(f.created),
    f.completeHolders != null ? ", " + f.completeHolders + " holder" + (f.completeHolders === 1 ? "" : "s") : "");
}

/** A file's versions as one row: the newest version's details, and every version behind a disclosure. */
function versionsCell(label, versions) {
  if (versions.length === 1) return h("td", {}, label, h("div", { class: "id muted" }, short(versions[0].root)));
  return h("td", {}, h("details", {}, h("summary", {}, label, " ", h("span", { class: "chip" }, versions.length + " versions")),
    h("ul", { class: "plain" }, versions.map(versionLine))));
}

/** The content swarm, split: files members published, grouped by name; the harness cache's copies, grouped by path. */
function swarmSections(swarm) {
  const copies = swarm.filter((f) => f.kind === "data");
  const published = swarm.filter((f) => f.kind !== "data");
  const out = [h("h2", {}, "Content swarm"),
    h("p", { class: "muted" }, "Files members published to the swarm, one row per name; a file published again is a new version."),
    table([["Name"], ["Size", "num"], ["Type"], ["Holders", "num"], ["Publisher"], ["Newest"]],
      grouped(published, (f) => f.name || f.root).map(([name, versions]) => {
        const f = versions[0];
        return h("tr", {},
          versionsCell(f.name ? h("strong", {}, f.name) : h("span", { class: "id" }, short(f.root)), versions),
          h("td", { class: "num" }, bytes(f.bytes)), h("td", {}, f.mediaType),
          h("td", { class: "num" }, String(f.completeHolders ?? "")),
          h("td", {}, person(f.publisher)), h("td", {}, when(f.created)));
      }))];
  if (copies.length) {
    const byPath = grouped(copies, (f) => f.path || f.name || f.root);
    out.push(h("h2", {}, "Cache copies"),
      h("p", { class: "muted" }, "Large files coding sessions read or edited, cached for the other sessions. A copy lives as long " +
        "as its cache entry, an hour by default, and the harness withdraws it after that. " + copies.length + " copies of " +
        byPath.length + " files."),
      table([["File"], ["Size", "num"], ["Repository"], ["Newest"]],
        byPath.map(([path, versions]) => {
          const f = versions[0];
          const label = h("span", {}, h("strong", {}, f.name || path),
            f.path && f.path !== f.name ? h("div", { class: "id muted" }, f.path) : null);
          return h("tr", {}, versionsCell(label, versions),
            h("td", { class: "num" }, bytes(f.bytes)), h("td", { class: "id" }, f.repo ? f.repo.split("/").pop() : ""),
            h("td", {}, when(f.created)));
        })));
  }
  return out;
}

function bytes(n) {
  if (n == null) return "";
  if (n < 1024) return n + " B";
  if (n < 1024 * 1024) return (n / 1024).toFixed(1) + " KiB";
  return (n / 1024 / 1024).toFixed(1) + " MiB";
}

// A type's short name: aspace:harness/Note@1 is Note, ai.badmonkey.x.SharedFile#v1 is SharedFile.
function typeName(t) {
  const s = String(t || "").split("#")[0].replace(/@\d+$/, "");
  return s.slice(Math.max(s.lastIndexOf("."), s.lastIndexOf("$"), s.lastIndexOf("/")) + 1) || s;
}

function copyButton(text, label = "Copy") {
  return h("button", { type: "button", class: "quiet", on: { click: async () => {
    try { await navigator.clipboard.writeText(text); say("Copied."); } catch { say("Copy failed; select the text instead."); }
  } } }, label);
}

function table(headers, rows, caption) {
  return h("table", {}, caption ? h("caption", { class: "muted" }, caption) : null,
    h("thead", {}, h("tr", {}, headers.map(([label, cls]) => h("th", { scope: "col", class: cls }, label)))),
    h("tbody", {}, rows.length ? rows : h("tr", {}, h("td", { colspan: headers.length, class: "muted" }, "Nothing yet."))));
}

// The log's lines, 100 at a time: a busy day has thousands, more than anyone reads at once.
function logTable(lines, shown = 100) {
  const row = (l) => h("tr", {},
    h("td", { class: "when" }, h("time", { datetime: l.t, title: when(l.t) }, new Date(l.t).toLocaleTimeString())),
    h("td", {}, h("span", { class: "chip" }, l.kind)), h("td", {}, l.summary,
      l.type ? h("span", { class: "muted" }, " · " + typeName(l.type)) : null,
      l.bytes ? h("span", { class: "muted" }, " · " + bytes(Number(l.bytes))) : null),
    h("td", {}, l.actor ? person(l.actor) : ""));
  const wrap = h("div", {}, table([["Time"], ["Kind"], ["What"], ["Who"]], lines.slice(0, shown).map(row)));
  if (lines.length > shown) {
    wrap.append(h("div", { class: "row" }, h("span", { class: "muted" }, "Showing " + shown + " of " + lines.length + " lines."),
      h("button", { type: "button", class: "quiet", on: { click: () => wrap.replaceWith(logTable(lines, shown + 100)) } }, "Show 100 more")));
  }
  return wrap;
}

function admissionPill(a) {
  return a ? h("span", { class: "pill " + a }, a) : h("span", { class: "muted" }, "unknown");
}

async function groupPicker(q, path) {
  const groups = await api("groups");
  const key = q.get("group") || (groups[0] && groups[0].key) || "";
  const select = h("select", { id: "group", on: { change: (e) => { location.hash = link(path, { group: e.target.value }); } } },
    groups.map((g) => h("option", { value: g.key, selected: g.key === key }, g.name + " (" + short(g.id) + ")")));
  return { groups, key, picker: h("label", {}, "Group", select) };
}

const pages = {
  // The command center (srad/developer-tools/pws-sfs-planner.md §3.11): the pulse, the work in progress per member,
  // the locks held, the backlog and the spaces, each state with the evidence from §3.11.1 beside it.
  async "/"({ q }) {
    const { key, picker } = await groupPicker(q, "/");
    if (!key) return [h("h1", {}, "Command"), h("p", { class: "muted" }, "No group yet. Found or join one on Groups.")];
    const c = await api("groups/" + key + "/command");
    const p = c.pulse;
    const act = (label, body, title) => h("button", { type: "button", class: "quiet small", title,
      on: { click: async (e) => {
        e.target.disabled = true;
        try {
          if (body.award) await change("POST", "groups/" + key + "/inbox/" + body.award + "/release", {});
          else await change("POST", "groups/" + key + "/command/order", body);
          say(label + ": ordered; the holder's resident carries it out.");
        } catch (err) { say(label + " failed: " + err.message); e.target.disabled = false; }
      } } }, label);
    const stateChip = (s) => h("span", { class: "pill cc-" + s.replace(/ /g, "-") }, s);
    const name = (r) => (HARNESS_TITLE[r.harness] || r.harness || "") + " " + short(r.session || r.agent || r.holder || "");
    const states = Object.entries(p.states || {}).map(([k, v]) => v + " " + k).join(" · ");
    const pulse = h("div", { class: "stats" },
      h("div", { class: "stat" }, h("b", {}, String(p.members)), h("small", {}, "members" + (states ? ": " + states : ""))),
      h("div", { class: "stat" }, h("b", {}, String(p.locks)), h("small", {}, "locks" + (p.staleLocks ? ", " + p.staleLocks + " stale" : ""))),
      h("div", { class: "stat" }, h("b", {}, String(p.backlog)), h("small", {}, "backlog")),
      h("div", { class: "stat" + (p.stuck ? " warn" : "") }, h("b", {}, String(p.stuck)), h("small", {}, "stuck")));

    const wip = c.wip.length ? h("ul", { class: "plain cc-wip" }, c.wip.map((m) => h("li", { class: "box" },
      h("div", { class: "tile-head" }, stateChip(m.state), h("b", {}, name(m)),
        h("span", { class: "muted small" }, m.repo ? " " + m.repo.split("/").slice(-1)[0] : ""),
        h("span", { class: "spacer" }),
        m.session && m.state !== "gone" ? act("Nudge", { action: "nudge", session: m.session }, "Its next Stop or prompt says to continue") : null,
        m.offer ? act("Offer", { action: "offer", session: m.session, target: m.offer }, "Offer the top fitting backlog item at its next Stop") : null,
        m.session ? act("Stop", { action: "stop", session: m.session }, "Keep going off for this session until its next prompt") : null),
      h("div", { class: "small" }, m.evidence),
      m.tasks.map((t) => h("div", { class: "small" }, "task ", h("b", {}, t.title), " · claim until " + new Date(t.claimExpires).toLocaleTimeString(),
        t.progressAt ? [" · progress ", age(t.progressAt), t.note ? ": " + t.note : ""] : " · no progress yet")),
      h("div", { class: "muted small" }, [
        m.editing ? "editing " + m.editing.split("/").slice(-1)[0] : null,
        m.lastTurn ? "last turn " + age(m.lastTurn) : null,
        m.locks ? m.locks + " locks" + (m.staleLocks ? " (" + m.staleLocks + " stale)" : "") : null,
        m.status ? "status " + m.status.state + (m.status.note ? ": " + m.status.note : "") : null].filter(Boolean).join(" · ")))))
      : h("p", { class: "empty" }, "No member is live and nothing is claimed.");

    const unlock = (l) => {
      if (!l.session) return null;
      if (l.kind === "file") return act("Release", { action: "unlock", session: l.session, target: l.id }, "Withdraw this reservation");
      if (l.kind === "task" || l.kind === "review") return act("Release", { action: "unclaim", session: l.session, target: l.id }, "Release this claim");
      if (l.kind === "award") return act("Release", { award: l.id }, "Release the award back to bidding");
      return null;
    };
    const locks = c.locks.length ? table([["Kind"], ["What"], ["Holder"], ["Left"], ["State"], [""]],
      c.locks.slice().sort((a, b) => (a.state === "stale" ? 0 : 1) - (b.state === "stale" ? 0 : 1)).map((l) => h("tr", {},
        h("td", {}, h("span", { class: "chip" }, l.kind + (l.auto ? " auto" : ""))),
        h("td", { class: "small clip", title: l.what }, l.what),
        h("td", { class: "small" }, name(l)),
        h("td", { class: "small" }, l.left || ""),
        h("td", { class: "small" }, stateChip(l.state), " ", h("span", { class: "muted" }, l.why || l.evidence || "")),
        h("td", {}, l.state === "stale" ? unlock(l) : null))))
      : h("p", { class: "empty" }, "Nothing held.");

    const kinds = [...new Set(c.backlog.map((b) => b.kind))];
    const repos = [...new Set(c.backlog.map((b) => b.repo).filter(Boolean))];
    const fk = q.get("kind") || "", fr = q.get("repo") || "";
    const shown = c.backlog.filter((b) => (!fk || b.kind === fk) && (!fr || b.repo === fr));
    const filter = (id, label, value, options) => h("label", { for: id }, label, h("select", { id,
      on: { change: (e) => { const n = Object.fromEntries(q); if (e.target.value) n[id.slice(3)] = e.target.value; else delete n[id.slice(3)]; n.group = key; location.hash = link("/", n); } } },
      h("option", { value: "" }, "all"), options.map((o) => h("option", { value: o, selected: o === value }, o.split("/").slice(-1)[0]))));
    const backlog = [h("form", { class: "filters" }, filter("cc-kind", "Kind", fk, kinds), filter("cc-repo", "Repository", fr, repos)),
      shown.length ? table([["Age"], ["Space"], ["Title"], ["State"]], shown.map((b) => h("tr", {},
        h("td", { class: "small" }, b.age),
        h("td", { class: "mono small" }, b.space),
        h("td", { class: "small" }, b.title, b.kind === "request" ? h("span", { class: "muted" }, " (" + b.bids + " bids)") : null),
        h("td", { class: "small" }, b.state === "stuck" ? [stateChip("stuck"), " ", h("span", { class: "muted" }, b.why)] : ""))))
        : h("p", { class: "empty" }, "The backlog is empty.")];

    const spaces = h("ul", { class: "plain" }, c.spaces.map((sp) => h("li", {},
      h("a", { class: "space-name", href: link("/spaces", { group: key, space: sp.name }) }, sp.name), " ",
      h("span", { class: "muted small" }, sp.entries + " entries" + (sp.claimed ? ", " + sp.claimed + " claimed" : "") + (sp.latest ? ", newest " : "")),
      sp.latest ? h("span", { class: "muted small" }, age(sp.latest)) : null)));

    return [h("h1", {}, "Command"), h("form", { class: "filters" }, picker), pulse,
      h("h2", {}, "Work in progress"), wip,
      h("h2", {}, "Locks held"), locks,
      h("h2", {}, "Backlog"), backlog,
      h("h2", {}, "Spaces"), spaces];
  },

  async "/home"() {
    const [s, groups] = await Promise.all([api("status"), api("groups")]);
    const home = groups.find((g) => g.name === "home") || groups[0];
    const snippet = home ? `agentspaces:
  groups:
    - name: ${home.name}
      join: ${home.id}
      bootstrap:
        order: [ url ]
        url: ${s.url}/.well-known/agentspaces/beacon.json
        url-allow-plain: true
        url-allow-private: true
` : "";
    return [
      h("h1", {}, "Your personal workspace"),
      h("p", { class: "lede" }, "This PWS holds your groups and serves the beacon document your harness sessions, notebooks, and Desktop join through."),
      h("div", { class: "cards" },
        h("div", { class: "card" }, h("div", { class: "k" }, "Groups"), h("div", { class: "v" }, String(groups.length))),
        h("div", { class: "card" }, h("div", { class: "k" }, "Members in home"), h("div", { class: "v" }, String(home ? home.members : 0))),
        h("div", { class: "card" }, h("div", { class: "k" }, "Up for"), h("div", { class: "v" }, Math.round(s.uptime / 60) + " min")),
        h("div", { class: "card" }, h("div", { class: "k" }, "Version"), h("div", { class: "v mono" }, s.pws))),
      s.console ? h("p", { class: "row" }, h("a", { class: "button", href: s.console, rel: "noopener" }, "Open the console"),
        h("span", { class: "muted" }, "Your beacon, every member of your groups, and the traffic between them.")) : null,
      h("h2", {}, "This PWS"),
      table([["What"], ["Value"]], [
        h("tr", {}, h("td", {}, "Web UI and beacon"), h("td", { class: "id" }, s.url)),
        h("tr", {}, h("td", {}, "Peer"), h("td", { class: "id" }, s.peer)),
        h("tr", {}, h("td", {}, "Peer endpoint"), h("td", { class: "id" }, s.peerEndpoint)),
        h("tr", {}, h("td", {}, "Started"), h("td", {}, when(s.started))),
        s.console ? h("tr", {}, h("td", {}, "Console"), h("td", {}, h("a", { href: s.console, rel: "noopener" }, s.console))) : null,
      ].filter(Boolean)),
      home ? [
        h("h2", {}, "Connect a client to " + home.name),
        h("p", { class: "muted" }, "The harness and Desktop find this PWS on their own through ~/.agentspaces/pws.json. A Spring Boot starter peer joins with this configuration:"),
        h("pre", {}, snippet), copyButton(snippet, "Copy the configuration"),
      ] : null,
    ];
  },

  async "/groups"() {
    const [groups, s] = await Promise.all([api("groups"), api("status")]);
    const rows = groups.map((g) => {
      const detail = h("div", {});
      const open = h("details", { on: { toggle: async (e) => {
        if (!e.target.open || detail.childElementCount) return;
        try {
          const f = await api("groups/" + g.key + "/founding");
          const blob = URL.createObjectURL(new Blob([f.base64 + "\n"], { type: "text/plain" }));
          detail.append(
            h("p", { class: "muted" }, "The signed founding, as the starter's founding-document property:"),
            h("pre", {}, f.yaml), h("div", { class: "row" }, copyButton(f.yaml, "Copy YAML"), copyButton(f.base64, "Copy base64"),
              h("a", { href: blob, download: g.name + ".founding" }, "Download " + g.name + ".founding")));
        } catch (err) { detail.append(h("p", { class: "muted" }, err.message)); }
      } } }, h("summary", {}, "Founding document"), detail);
      const leave = g.name === "home" ? null : h("button", { type: "button", class: "quiet", on: { click: async () => {
        if (!confirm("Leave " + g.name + "? This PWS stops holding it; you can join it again later.")) return;
        try { await change("DELETE", "groups/" + g.key); await afterRestart("Leaving " + g.name); } catch (err) { say(err.message); }
      } } }, "Leave");
      return h("tr", {},
        h("td", {}, h("strong", {}, g.name)),
        h("td", { class: "id" }, g.id),
        h("td", {}, admissionPill(g.admission)),
        h("td", { class: "num" }, String(g.members)),
        h("td", {}, g.founded ? "this PWS" : h("span", { class: "id" }, short(g.founder))),
        h("td", {}, g.holdsFounding ? open : h("span", { class: "muted" }, "none held"), connectCard(g, s)),
        h("td", {}, leave));
    });

    const foundName = h("input", { id: "found-name", required: true, pattern: "[a-z][a-z0-9-]{0,63}", autocomplete: "off" });
    const foundAdmission = h("select", { id: "found-admission" },
      h("option", { value: "open" }, "open: anyone who reaches this PWS"),
      h("option", { value: "invite" }, "invite: invited and approved peers only"));
    const found = h("form", { class: "filters", on: { submit: async (e) => {
      e.preventDefault();
      try { await change("POST", "groups", { name: foundName.value, admission: foundAdmission.value }); await afterRestart("Founding " + foundName.value); }
      catch (err) { say(err.message); }
    } } }, h("label", { for: "found-name" }, "Name", foundName), h("label", { for: "found-admission" }, "Admission", foundAdmission),
      h("button", { type: "submit" }, "Found the group"));

    const beacon = h("input", { id: "join-beacon", type: "url", placeholder: "http://host:7670", autocomplete: "off" });
    const joinGroup = h("input", { id: "join-group", placeholder: "name or aspace:// id, when it lists several", autocomplete: "off" });
    const joinName = h("input", { id: "join-name", placeholder: "optional", autocomplete: "off" });
    const byBeacon = h("form", { class: "filters", on: { submit: async (e) => {
      e.preventDefault();
      try { const r = await change("POST", "groups/join", { beacon: beacon.value, group: joinGroup.value, name: joinName.value }); await afterRestart("Joining " + r.name); }
      catch (err) { say(err.message); }
    } } }, h("label", { for: "join-beacon" }, "Beacon URL", beacon), h("label", { for: "join-group" }, "Group", joinGroup),
      h("label", { for: "join-name" }, "Name here", joinName), h("button", { type: "submit" }, "Join"));

    const inviteKey = h("input", { id: "join-invite", placeholder: "aspace-inv1-… or http://host:7670/j/…", autocomplete: "off", spellcheck: "false" });
    const inviteName = h("input", { id: "join-invite-name", placeholder: "optional", autocomplete: "off" });
    const byInvite = h("form", { class: "filters", on: { submit: async (e) => {
      e.preventDefault();
      try { const r = await change("POST", "groups/join", { invite: inviteKey.value, name: inviteName.value }); inviteKey.value = ""; await afterRestart("Joining " + r.name); }
      catch (err) { say(err.message); }
    } } }, h("label", { for: "join-invite" }, "Invite key", inviteKey), h("label", { for: "join-invite-name" }, "Name here", inviteName),
      h("button", { type: "submit" }, "Join with the key"));

    const founding = h("textarea", { id: "join-founding", rows: 3, cols: 60, spellcheck: "false" });
    const seeds = h("input", { id: "join-seeds", placeholder: "host:port, host:port", autocomplete: "off" });
    const byHandName = h("input", { id: "join-hand-name", placeholder: "optional", autocomplete: "off" });
    const byHand = h("form", { class: "filters", on: { submit: async (e) => {
      e.preventDefault();
      const list = seeds.value.split(",").map((x) => x.trim()).filter(Boolean);
      try { const r = await change("POST", "groups/join", { founding: founding.value.trim(), seeds: list, name: byHandName.value }); await afterRestart("Joining " + r.name); }
      catch (err) { say(err.message); }
    } } }, h("label", { for: "join-founding" }, "Founding document (base64)", founding), h("label", { for: "join-seeds" }, "Seeds", seeds),
      h("label", { for: "join-hand-name" }, "Name here", byHandName), h("button", { type: "submit" }, "Join"));

    return [h("h1", {}, "Groups"),
      h("p", { class: "lede" }, "The groups this PWS is in. Admission is fixed in each group's signed founding."),
      table([["Name"], ["Id"], ["Admission"], ["Members", "num"], ["Founded by"], ["Founding and clients"], [h("span", { class: "visually-hidden" }, "Actions")]], rows),
      h("h2", {}, "Found a group"),
      h("p", { class: "muted" }, "This PWS signs its founding, serves it in the beacon document, and holds it."), found,
      h("h2", {}, "Join a group"),
      h("p", { class: "muted" }, "From another PWS or beacon: its address, and the group when it lists several. The PWS checks the signed founding against the group's id before it joins."), byBeacon,
      h("p", { class: "muted" }, "An invite group: paste the invite key its owner gave you. The PWS signs its own join credential with it and keeps it, so it rejoins after a restart."), byInvite,
      h("details", {}, h("summary", {}, "Join with a founding document and seeds instead"), byHand)];
  },

  async "/spaces"({ q }) {
    const { key, picker, groups } = await groupPicker(q, "/spaces");
    if (!key) return [h("h1", {}, "Spaces"), h("p", { class: "muted" }, "No group yet.")];
    const spaces = await api("groups/" + key + "/spaces");
    // Open on the space asked for, else the first that holds something, rather than an empty one.
    const name = q.get("space") || ((spaces.find((s) => s.present > 0) || spaces[0]) || {}).name;
    const page = Number(q.get("page") || 0);
    const out = [h("h1", {}, "Spaces"), h("form", { class: "filters" }, picker),
      h("p", { class: "muted" }, "Written counts every entry this PWS holds, completed ones included; in progress is an entry a taker has claimed; queued waits for one. Present, claims, and tombstones are the replica's own counts."),
      table([["Space"], ["Written", "num"], ["Completed", "num"], ["Queued", "num"], ["In progress", "num"], ["Present", "num"], ["Claims", "num"], ["Tombstones", "num"]],
        spaces.map((s) => h("tr", {},
          h("td", {}, h("a", { href: link("/spaces", { group: key, space: s.name }), "aria-current": s.name === name ? "true" : null }, s.name),
            s.purpose ? h("div", { class: "muted" }, s.purpose, s.createdBy ? [" (created by ", person(s.createdBy), ")"] : null) : null),
          h("td", { class: "num" }, String(s.written ?? "")), h("td", { class: "num" }, String(s.completed ?? "")),
          h("td", { class: "num" }, String(s.queued ?? "")), h("td", { class: "num" }, String(s.inProgress ?? "")),
          h("td", { class: "num" }, String(s.present ?? "")), h("td", { class: "num" }, String(s.claims ?? "")),
          h("td", { class: "num" }, String(s.tombstones ?? "")))))];
    if (!name) return out;
    const e = await api("groups/" + key + "/spaces/" + encodeURIComponent(name) + "/entries?page=" + page);
    // One row an entry: who wrote it and its one line ("claude: The upload test is flaky"), opened for the
    // details and the value; its state; and when it was written.
    const detail = (label, value) => value ? h("tr", {}, h("th", { scope: "row" }, label), h("td", {}, value)) : null;
    const rows = e.entries.map((x) => {
      const name = who(x.writer, x.value && x.value.harness);
      const line = x.summary && x.summary !== x.type ? x.summary : typeName(x.type);
      // A live-work entry says what kind it is (prompt, turn, plan, edit) rather than "Activity".
      const kind = typeName(x.type) === "Activity" && x.value && x.value.kind ? x.value.kind : typeName(x.type);
      const tags = Object.entries(x.tags || {});
      return h("tr", {},
        h("td", {}, h("details", { class: "entry" },
          h("summary", {}, h("span", { class: "chip" }, kind), h("span", { class: "line" }, h("b", {}, name), ": ", line)),
          h("table", { class: "kv" }, h("tbody", {},
            detail("Written by", h("span", { class: "id" }, x.writer)),
            detail("Session", sessionOf(x.writer) || (x.value && x.value.session) || ""),
            detail("Signed by", x.attestation === "AGENT_ATTESTED" ? "its agent's own key" : "the writing peer"),
            detail("Written", when(x.at)),
            detail("Lease ends", x.leaseExpires ? when(x.leaseExpires) : ""),
            detail("Size", bytes(x.bytes)),
            detail("Type", h("span", { class: "id" }, x.type)),
            tags.length ? detail("Tags", h("span", { class: "id" }, tags.map(([k, v]) => k + " = " + v).join("   "))) : null,
            detail("Entry", h("span", { class: "id" }, x.id)))),
          h("pre", {}, JSON.stringify(x.value, null, 2)))),
        h("td", { class: "state" }, x.state === "claimed"
          ? h("span", { class: "chip st-claimed", title: "until " + when(x.claimExpires) }, "claimed by ", who(x.claimedBy))
          : h("span", { class: "muted small" }, "available")),
        h("td", { class: "when" }, age(x.at)));
    });
    const pages = Math.max(1, Math.ceil(e.total / e.pageSize));
    out.push(h("h2", {}, name + ": " + e.total + " available " + (e.total === 1 ? "entry" : "entries")),
      h("p", { class: "muted" }, "Newest first. An entry a member holds a claim on shows who holds it and until when; it is available again if the claim lapses."),
      table([["Entry"], ["State"], ["Written"]], rows),
      pages > 1 ? h("div", { class: "row" },
        page > 0 ? h("a", { href: link("/spaces", { group: key, space: name, page: page - 1 }) }, "Newer") : null,
        h("span", { class: "muted" }, "Page " + (page + 1) + " of " + pages),
        page + 1 < pages ? h("a", { href: link("/spaces", { group: key, space: name, page: page + 1 }) }, "Older") : null) : null);
    void groups;
    return out;
  },

  async "/activity"({ q }) {
    const { key, picker } = await groupPicker(q, "/activity");
    if (!key) return [h("h1", {}, "Activity"), h("p", { class: "muted" }, "No group yet.")];
    const a = await api("groups/" + key + "/activity");
    const c = a.counts;
    const stat = (n, label) => h("div", { class: "stat" }, h("b", {}, String(n)), h("small", {}, label));
    const head = [h("p", { class: "eyebrow" }, "Live, from every space"), h("h1", {}, "Activity"),
      h("p", { class: "lede" }, "What the coding agents, notebooks, and other members are doing in this group's spaces: "
        + "who is working, the tasks and reviews in flight, what is reserved, and each space's newest entries."),
      h("form", { class: "filters" }, picker),
      h("div", { class: "stats" }, stat(c.sessions, "sessions"), stat(c.openTasks, "open tasks"),
        stat(c.claimedTasks, "tasks in progress"), stat(c.openReviews, "review requests"),
        stat(c.reservations, "reservations"), stat(a.spaces.length, "spaces"))];

    const sessions = a.sessions.length ? h("div", { class: "tiles" }, a.sessions.map((x) => h("article", { class: "box tile" },
      h("div", { class: "tile-head" }, h("span", { class: "chip" }, HARNESS_TITLE[x.harness] || x.harness), h("b", { title: x.repo || "" }, x.repo || x.session)),
      h("p", { class: "muted small" }, "Session " + short(x.session) + " on " + (x.host || "this machine") + ", since ", age(x.since)),
      x.checkpoint ? h("p", { class: "clip" }, x.checkpoint) : h("p", { class: "muted small" }, "No checkpoint yet."))))
      : h("p", { class: "empty" }, "No coding session is here. Start one with the AgentSpaces plugin installed.");

    const work = (rows, empty, review) => rows.length ? table([["State"], [review ? "Request" : "Task"], ["When"]],
      rows.map((t) => h("tr", {},
        h("td", { class: "state" }, statusChip(t.status, t.status === "progress" && t.percent >= 0 ? t.percent + "%" : "")),
        h("td", {}, h("div", { class: "clip2", title: t.title }, t.title),
          h("div", { class: "muted small" }, [t.space, who(t.by), t.claimedBy ? "claimed by " + who(t.claimedBy) : "",
            t.requestedBy ? "asked by a " + t.requestedBy + " session" : ""].filter(Boolean).join(" · ")),
          t.note ? h("div", { class: "muted small" }, t.note) : null),
        h("td", { class: "when" }, age(t.at)))))
      : h("p", { class: "empty" }, empty);

    // Biddable tasks (srad/harness-task-bidding.md): the window, the bids, the winner, and whether a reviewer of
    // another harness confirmed the work.
    const bidState = (t) => t.state === "bidding" ? "bidding until " + new Date(t.closes).toLocaleTimeString()
      : t.state === "awarded" ? "awarded to " + who(t.winner)
      : t.summary ? "done by " + who(t.winner) + ": " + t.summary : t.state;
    const bids = (a.bids || []).length ? table([["State"], ["Task"], ["Bids"], ["When"]], a.bids.map((t) => h("tr", {},
      h("td", { class: "state" }, statusChip(t.state, "")),
      h("td", {}, h("div", { class: "clip2", title: t.title }, t.title),
        h("div", { class: "muted small" }, [bidState(t), t.summary ? "" : who(t.by), t.round && t.round !== "1" ? "round " + t.round : ""]
          .filter(Boolean).join(" · "))),
      h("td", {}, t.bids.length ? h("ul", { class: "plain" }, t.bids.map((b) => h("li", { class: "small" },
        h("b", {}, HARNESS_TITLE[b.harness] || b.harness || "a session"), ": " + b.confidence + "% sure, " + b.estimate + " min",
        b.approach ? h("div", { class: "muted small clip", title: b.approach }, b.approach) : null)))
        : h("span", { class: "muted small" }, t.state === "bidding" ? "no bids yet" : "")),
      h("td", { class: "when" }, age(t.at)))))
      : h("p", { class: "empty" }, "No requests. Issue one from the Inbox page, with agentspaces ask, or task_publish with bidding: true.");

    const live = a.live.length ? h("ol", { class: "feed" }, a.live.map((x) => h("li", {},
      h("span", { class: "chip" }, x.kind), h("span", { class: "feed-text" }, h("b", {}, who(null, x.harness)), ": ", x.text || (x.steps || []).join(" → ") || x.paths.join("  ")),
      h("span", { class: "muted small" }, age(x.at)))))
      : h("p", { class: "empty" }, "No live work: live sharing is off (agentspaces live on), or nobody is working.");

    const spaces = a.spaces.map((sp) => h("article", { class: "box space" },
      h("div", { class: "tile-head" },
        h("a", { class: "space-name", href: link("/spaces", { group: key, space: sp.name }) }, sp.name),
        h("span", { class: "chip kind-" + sp.kind }, sp.kind),
        h("span", { class: "spacer" }),
        h("span", { class: "muted small" }, sp.entries + (sp.entries === 1 ? " entry" : " entries")
          + (sp.claimed ? ", " + sp.claimed + " claimed" : ""))),
      sp.purpose ? h("p", { class: "muted small" }, sp.purpose) : null,
      sp.recent.length ? h("ul", { class: "recent" }, sp.recent.map((e) => h("li", {},
        h("span", { class: "recent-type mono" }, e.kind || typeName(e.type)),
        h("span", { class: "recent-text", title: e.summary }, h("b", { title: e.by }, who(e.by)), ": ", e.summary),
        h("span", { class: "muted small" }, age(e.at)))))
        : h("p", { class: "muted small" }, "Empty.")));

    // The metrics space (srad/harness-task-bidding.md §3.5): the counts every tool posts, by source.
    const metrics = (a.metrics || []).length ? table([["Source"], ["Metric"], ["Today", "num"], ["7 days", "num"]],
      a.metrics.map((m) => h("tr", {},
        h("td", { class: "small", title: m.source }, who(m.source)),
        h("td", { class: "mono small" }, m.name),
        h("td", { class: "num" }, String(m.today)),
        h("td", { class: "num" }, String(m.week)))))
      : h("p", { class: "empty" }, "No metrics yet. Tools post Metric records to the metrics space.");

    const reservations = a.reservations.length ? h("ul", { class: "plain" }, a.reservations.map((r) => h("li", {},
      h("div", { class: "mono small" }, r.resource), h("div", { class: "muted small" }, (r.purpose ? r.purpose + " · " : "") + who(r.by)
        + (r.expires ? " · until " + new Date(r.expires).toLocaleTimeString() : "")))))
      : h("p", { class: "empty" }, "Nothing reserved.");

    const notes = a.notes.length ? h("ul", { class: "plain" }, a.notes.map((n) => h("li", {},
      h("details", {}, h("summary", {}, h("b", {}, who(n.by)), ": ", n.title), h("pre", {}, n.text)),
      h("div", { class: "muted small" }, (n.tags.length ? n.tags.join(", ") + " · " : "") + who(n.by) + " · ", age(n.at)))))
      : h("p", { class: "empty" }, "No notes yet.");

    return [head, h("div", { class: "split" },
      h("div", { class: "col" },
        h("h2", {}, "Sessions"), sessions,
        h("h2", {}, "Tasks"), work(a.tasks, "No tasks. Agents publish them with task_publish.", false),
        h("h2", {}, "Review requests"), work(a.reviews, "No review requests.", true),
        h("h2", {}, h("a", { href: link("/inbox", { group: key }) }, "Inbox")), bids,
        h("h2", {}, "Live work"), live),
      h("div", { class: "col" },
        h("h2", {}, "Spaces"), h("p", { class: "muted small" }, "Most recently written first. Open a space for all its entries."), spaces,
        h("h2", {}, "Reservations"), reservations,
        h("h2", {}, "Notes"), notes,
        h("h2", {}, "Metrics"), metrics))];
  },

  async "/sessions"({ q }) {
    const { key, picker } = await groupPicker(q, "/sessions");
    if (!key) return [h("h1", {}, "Sessions"), h("p", { class: "muted" }, "No group yet.")];
    const s = await api("groups/" + key + "/sessions");
    const out = [h("h1", {}, "Sessions"),
      h("p", { class: "lede" }, "Claude Code and Codex sessions in this group, what they are working on, and the notes they shared."),
      h("form", { class: "filters" }, picker)];
    const r = s.resident;
    out.push(h("p", { class: r && r.inThisGroup ? "" : "muted" }, !r
      ? "No harness resident runs on this machine. The first Claude Code or Codex hook starts one (agentspaces resident)."
      : r.inThisGroup ? "This machine's harness resident (pid " + r.pid + ") is in this group, joined through " + r.through + ", since " + when(r.started) + "."
      : "This machine's harness resident (pid " + r.pid + ") is in group " + r.group + ", not this one; it joined through " + r.through + "."));
    if (!s.sessions.length) out.push(h("p", { class: "muted" }, "No coding session is here. Start one with the AgentSpaces plugin installed."));
    for (const x of s.sessions) {
      out.push(h("section", { class: "card session" },
        h("h2", {}, (HARNESS_TITLE[x.harness] || x.harness) + " · " + (x.repo || x.cwd || x.session)),
        h("p", { class: "muted" }, "Session " + short(x.session) + " on " + (x.host || "this machine") + ", since " + when(x.since)
          + (x.lastActivity ? ", last active " + when(x.lastActivity) : "")
          + (x.attestation === "AGENT_ATTESTED" ? ", signed by its own agent" : "")),
        x.activity.length ? table([["When"], ["Kind"], ["What"]], x.activity.map((a) => h("tr", {},
          h("td", {}, when(a.at)), h("td", {}, h("span", { class: "pill" }, a.kind)),
          h("td", {}, a.text ? h("div", { class: "clip" }, a.text) : null,
            a.steps.length ? h("ul", {}, a.steps.map((st) => h("li", {}, st))) : null,
            a.paths.length ? h("div", { class: "id" }, a.paths.join("  ")) : null))))
          : h("p", { class: "muted" }, "No live activity: live sharing is off, or the session has not worked yet.")));
    }
    out.push(h("h2", {}, "Notes"),
      table([["Note"], ["Repository"], ["Tags"]], s.notes.map((n) => h("tr", {},
        h("td", {}, h("details", {}, h("summary", {}, h("b", { title: n.writer }, who(n.writer, n.harness)), ": ", n.title), h("pre", {}, n.text))),
        h("td", {}, n.repo), h("td", {}, (n.tags || []).map((t) => h("span", { class: "chip" }, t)))))));
    return out;
  },

  // The group's inbox and outbox (srad/developer-tools/pws-inbox.md): issue a request to every harness, follow its
  // bids, winner and review, and read the answer.
  async "/inbox"({ q }) {
    const { key, picker } = await groupPicker(q, "/inbox");
    if (!key) return [h("h1", {}, "Inbox"), h("p", { class: "muted" }, "No group yet.")];
    const { requests } = await api("groups/" + key + "/inbox");
    const field = (id, label, el) => h("label", { for: id }, label, el);
    const title = h("input", { id: "req-title", required: true, maxlength: 200 });
    const brief = h("textarea", { id: "req-brief", rows: 4 });
    const acceptance = h("textarea", { id: "req-acceptance", rows: 2, required: true });
    const kind = h("select", { id: "req-kind" }, h("option", { value: "answer" }, "An answer or report"),
      h("option", { value: "change" }, "A change in a repository"));
    const repo = h("input", { id: "req-repo", placeholder: "git@github.com:acme/app.git" });
    const window_ = h("input", { id: "req-window", type: "number", min: 1, max: 60, value: 10 });
    const form = h("form", { class: "request-form", on: { submit: async (e) => {
      e.preventDefault();
      try {
        const made = await change("POST", "groups/" + key + "/inbox", { title: title.value, brief: brief.value,
          acceptance: acceptance.value, kind: kind.value, repo: repo.value, windowMinutes: Number(window_.value) });
        say("Issued \u201c" + made.title + "\u201d: bids close at " + new Date(made.closes).toLocaleTimeString() + ".");
        render();
      } catch (err) { say(err.message); }
    } } },
      field("req-title", "Title", title), field("req-brief", "Brief", brief),
      field("req-acceptance", "Acceptance criteria", acceptance),
      h("div", { class: "row" }, field("req-kind", "Kind", kind), field("req-repo", "Repository", repo),
        field("req-window", "Bidding window, minutes", window_)),
      h("button", { type: "submit" }, "Issue to the group"));
    const answer = (a) => a ? h("div", { class: "answer" },
      a.text ? h("pre", { class: "answer-text" }, a.text) : null,
      (a.artifacts || []).length ? h("div", { class: "small" }, "Artifacts: ", a.artifacts.map((r) => h("code", { title: r }, short(r))))
        : null,
      (a.commits || []).length ? h("div", { class: "small" }, "Commits: ", a.commits.join(", ")) : null,
      a.decidedBy ? h("div", { class: "muted small" }, "Decided by " + a.decidedBy + (a.verdict ? ": " + a.verdict : ""))
        : a.reviewer ? h("div", { class: "muted small" }, "Reviewed by " + who(a.reviewer) + (a.verdict ? ": " + a.verdict : "")) : null)
      : null;
    // The owner's actions (srad/developer-tools/pws-inbox.md §3.8): each writes an order, which a resident carries out.
    const ACTION_TITLE = { extend: "Extend", cancel: "Cancel", release: "Release", reopen: "Reopen", accept: "Accept", reject: "Reject" };
    const act = async (r, action) => {
      const body = {};
      if (action === "extend" || action === "reopen") {
        const minutes = prompt("Bidding window, minutes (1 to 60)", "10");
        if (minutes === null) return;
        body.minutes = Number(minutes);
      } else if (action !== "accept") {
        const reason = prompt("Reason (optional)", "");
        if (reason === null) return;
        body.reason = reason;
      }
      try {
        await change("POST", "groups/" + key + "/inbox/" + encodeURIComponent(r.id) + "/" + action, body);
        say(ACTION_TITLE[action] + " sent. A resident carries it out in a few seconds.");
        render();
      } catch (err) { say(err.message); }
    };
    const actions = (r) => (r.orders || []).length
      ? h("div", { class: "muted small" }, r.orders.map((o) => o.action + " asked by " + o.from + ", waiting for a resident").join("; "))
      : (r.actions || []).length ? h("div", { class: "request-actions" }, r.actions.map((a) =>
        h("button", { type: "button", class: "quiet", on: { click: () => act(r, a) } }, ACTION_TITLE[a] || a))) : null;
    const card = (r) => h("article", { class: "box request" },
      h("div", { class: "tile-head" }, statusChip(r.state, ""), h("strong", {}, r.title), h("span", { class: "spacer" }),
        h("span", { class: "muted small" }, age(r.at))),
      h("div", { class: "muted small" }, [r.kind, r.from ? "from " + r.from : "", r.repo,
        r.state === "bidding" ? "bids close " + new Date(r.closes).toLocaleTimeString() : "",
        r.round && r.round !== "1" ? "round " + r.round : "", r.reopens ? "reopens " + short(r.reopens) : "",
        r.winner ? "winner " + who(r.winner) : ""].filter(Boolean).join(" · ")),
      (r.bids || []).length ? h("ul", { class: "plain" }, r.bids.map((b) => h("li", { class: "small" },
        h("b", {}, HARNESS_TITLE[b.harness] || b.harness || "a session"), ": " + b.confidence + "% sure, " + b.estimate + " min",
        b.approach ? h("span", { class: "muted" }, " · " + b.approach) : null))) : null,
      answer(r.answer), actions(r));
    return [h("h1", {}, "Inbox"),
      h("p", { class: "lede" }, "Requests to every harness in this group. They bid, the best bid does the work, a reviewer of another harness checks it, and the answer comes back here."),
      h("form", { class: "filters" }, picker),
      form,
      h("h2", {}, "Requests"),
      requests.length ? requests.map(card) : h("p", { class: "empty" }, "No requests yet.")];
  },

  async "/files"({ q }) {
    const { key, picker } = await groupPicker(q, "/files");
    if (!key) return [h("h1", {}, "Files"), h("p", { class: "muted" }, "No group yet.")];
    const files = await api("groups/" + key + "/files");
    const input = h("input", { id: "share-file", type: "file", required: true });
    const share = h("form", { class: "filters", on: { submit: async (e) => {
      e.preventDefault();
      const file = input.files[0];
      if (!file) return;
      if (file.size > 64 * 1024 * 1024) { say("A shared file is at most 64 MiB."); return; }
      const res = await fetch(API + "groups/" + key + "/files", { method: "POST", credentials: "same-origin",
        headers: { "X-PWS-Upload": "1", "X-File-Name": encodeURIComponent(file.name), "Content-Type": file.type || "application/octet-stream" },
        body: file });
      const json = await res.json().catch(() => ({}));
      if (res.ok) { say("Shared " + json.name + "."); render(); } else { say(json.error || res.statusText); }
    } } }, h("label", { for: "share-file" }, "File, at most 64 MiB", input), h("button", { type: "submit" }, "Share with the group"));
    return [h("h1", {}, "Files"),
      h("p", { class: "lede" }, "The files coding sessions work on, with their history, and the files members shared. Every member that fetches a file also serves it."),
      h("form", { class: "filters" }, picker),
      ...await repoSections(key, q),
      h("h2", {}, "Shared files"),
      h("p", { class: "muted" }, "The group's file-share map, which Desktop, the Groovy console, and Rust peers share into. Files travel unsealed: every member can read them."),
      share,
      files.sharedError ? h("p", { class: "muted" }, files.sharedError) : null,
      table([["File"], ["Space"], ["Size", "num"], ["Type"], ["Holders", "num"], ["Publisher"], ["Held by this PWS"], [h("span", { class: "visually-hidden" }, "Download")]],
        files.shared.map((f) => h("tr", {},
          h("td", {}, h("strong", {}, f.name), h("div", { class: "id muted" }, short(f.root))),
          h("td", {}, f.space), h("td", { class: "num" }, bytes(f.bytes)), h("td", {}, f.mediaType),
          h("td", { class: "num" }, f.completeHolders == null ? "" : String(f.completeHolders) + (f.partialHolders ? " + " + f.partialHolders + " partial" : "")),
          h("td", {}, f.publisher ? person(f.publisher) : h("span", { class: "muted" }, "not in the swarm")),
          h("td", {}, f.heldHere ? "yes" : "no"),
          h("td", {}, h("a", { href: API + "groups/" + key + "/files/content?key=" + encodeURIComponent(f.key) }, "Download"))))),
      ...swarmSections(files.swarm)];
  },

  async "/peers"({ q }) {
    const { key, picker } = await groupPicker(q, "/peers");
    if (!key) return [h("h1", {}, "Peers"), h("p", { class: "muted" }, "No group yet.")];
    const [members, cards, sessions] = await Promise.all([api("groups/" + key + "/members"), api("groups/" + key + "/cards"),
      api("groups/" + key + "/sessions").catch(() => ({}))]);
    // The members this PWS can name: itself, and this machine's harness resident (from its address file).
    const resident = sessions.resident && sessions.resident.peer;
    const memberName = (m) => m.self ? "This PWS" : m.peer === resident ? "Your harness resident" : "Peer";
    return [h("h1", {}, "Peers"), h("form", { class: "filters" }, picker),
      h("h2", {}, "Members"),
      table([["Peer"], ["Roles"], ["Endpoints"], ["Channel"], ["State"]], members.map((m) => h("tr", {},
        h("td", {}, h("b", {}, memberName(m)), h("div", { class: "id muted" }, m.peer)),
        h("td", {}, (m.roles || []).join(", ")),
        h("td", { class: "id" }, (m.endpoints || []).join(" ")),
        h("td", {}, m.self ? "" : (m.channel || "") + (m.transport ? " over " + m.transport : "")),
        h("td", {}, m.self ? "here" : m.suspect ? h("span", { class: "pill bad" }, "suspect") : "alive")))),
      h("h2", {}, "Agents"),
      table([["Agent"], ["Description"], ["Consumes"], ["Produces"], ["Card expires"]], cards.map((c) => h("tr", {},
        h("td", {}, h("b", { title: c.agent }, who(c.agent)),
          h("div", { class: "muted small" }, sessionOf(c.agent) ? "session " + sessionOf(c.agent) : localOf(c.agent) || short(c.agent))),
        h("td", {}, c.description),
        h("td", {}, (c.consumes || []).map(typeName).join(", ")), h("td", {}, (c.produces || []).map(typeName).join(", ")),
        h("td", { class: "when" }, until(c.expires)))))];
  },

  async "/access"() {
    const [access, groups, requests] = await Promise.all([api("access"), api("groups"), api("join-requests")]);
    const e = access.exposure;
    const mode = h("select", { id: "exp-mode" },
      h("option", { value: "loopback", selected: e.mode === "loopback" }, "loopback: this machine only"),
      h("option", { value: "network", selected: e.mode === "network" }, "network: this machine and allowed ranges"));
    const address = h("input", { id: "exp-address", value: e.address, placeholder: "en0, or 192.168.1.20; blank picks one" });
    const allow = h("input", { id: "exp-allow", value: (e.allow || []).join(", "), placeholder: "192.168.1.0/24; blank is the subnet" });
    const openGroups = groups.filter((g) => g.admission === "open").map((g) => g.name);
    const exposure = h("form", { class: "filters", on: { submit: async (ev) => {
      ev.preventDefault();
      if (mode.value === "network" && openGroups.length
        && !confirm("Anyone in the allowed ranges can join your open groups (" + openGroups.join(", ") + "). Go on?")) return;
      try {
        await change("POST", "exposure", { mode: mode.value, address: address.value.trim(),
          allow: allow.value.split(",").map((x) => x.trim()).filter(Boolean) });
        await afterRestart("Exposure " + mode.value);
      } catch (err) { say(err.message); }
    } } }, h("label", { for: "exp-mode" }, "Exposure", mode), h("label", { for: "exp-address" }, "Address", address),
      h("label", { for: "exp-allow" }, "Allowed ranges", allow), h("button", { type: "submit" }, "Apply"));

    const act = (id, verb, body) => async () => {
      try { await change("POST", "join-requests/" + id + "/" + verb, body); say("Done."); render(); } catch (err) { say(err.message); }
    };
    const reqRows = requests.slice().reverse().map((r) => h("tr", {},
      h("td", {}, h("strong", {}, r.name || "unnamed"), r.note ? h("div", { class: "muted" }, r.note) : null),
      h("td", {}, r.group), h("td", { class: "mono" }, h("strong", {}, r.code)), h("td", { class: "id" }, short(r.peer)),
      h("td", { class: "id" }, r.source), h("td", {}, when(r.created)), h("td", {}, h("span", { class: "pill" }, r.status)),
      h("td", {}, r.status === "pending" ? h("div", { class: "row" },
          h("button", { type: "button", on: { click: act(r.id, "approve") } }, "Approve"),
          h("button", { type: "button", class: "quiet", on: { click: act(r.id, "deny", { reason: "" }) } }, "Deny"))
        : r.status === "approved" ? h("button", { type: "button", class: "quiet", on: { click: async () => {
          if (confirm("Revoke the approval of " + (r.name || short(r.peer)) + "? It leaves the group now.")) await act(r.id, "revoke")();
        } } }, "Revoke") : null)));

    const inviteGroups = groups.filter((g) => g.admission === "invite" && g.founded);
    const inviteSections = [];
    for (const g of inviteGroups) {
      const list = await api("groups/" + g.key + "/invites");
      const label = h("input", { id: "inv-label-" + g.key, placeholder: "who it is for", maxlength: 64 });
      const days = h("input", { id: "inv-days-" + g.key, type: "number", min: 1, max: 90, value: 7 });
      const mint = h("form", { class: "filters", on: { submit: async (ev) => {
        ev.preventDefault();
        try { await change("POST", "groups/" + g.key + "/invites", { label: label.value, days: Number(days.value) }); say("Invite made."); render(); }
        catch (err) { say(err.message); }
      } } }, h("label", { for: "inv-label-" + g.key }, "Label", label), h("label", { for: "inv-days-" + g.key }, "Days", days),
        h("button", { type: "submit" }, "Make an invite"));
      inviteSections.push(h("h3", {}, g.name), mint,
        table([["Label"], ["Expires"], ["Status"], ["Key"]], list.slice().reverse().map((i) => h("tr", {},
          h("td", {}, i.label), h("td", {}, when(i.notAfter)),
          h("td", {}, h("span", { class: "pill" + (i.live ? "" : " bad") }, i.revoked ? "revoked" : i.live ? "live" : "expired")),
          h("td", {}, i.live ? h("div", { class: "row" }, copyButton(i.key, "Copy key"), copyButton(i.url, "Copy link"),
            i.local ? h("span", { class: "muted" }, "used by this machine's clients")
              : h("button", { type: "button", class: "quiet", on: { click: async () => {
                if (!confirm("Revoke \"" + i.label + "\"? Peers that joined with it leave the group now.")) return;
                try { await change("DELETE", "invites/" + i.code); say("Revoked."); render(); } catch (err) { say(err.message); }
              } } }, "Revoke")) : null)))));
    }

    return [h("h1", {}, "Access"),
      h("p", { class: "lede" }, "Who reaches this PWS, and who may join its invite groups."),
      h("h2", {}, "Exposure"),
      h("p", { class: "muted" }, e.mode === "network"
        ? "Listening on " + e.bound + " for " + (e.allowed || []).join(", ") + ". Network peers use TLS; the web UI stays on this machine. Beacon: " + e.beacon
        : "Only programs on this machine reach the PWS."),
      exposure,
      h("h2", {}, "Join requests"),
      h("p", { class: "muted" }, "Approve a request only when the code matches the one the requester sees."),
      table([["From"], ["Group"], ["Code"], ["Peer"], ["Address"], ["Asked"], ["Status"], [h("span", { class: "visually-hidden" }, "Actions")]], reqRows),
      h("h2", {}, "Invites"),
      inviteGroups.length ? inviteSections : h("p", { class: "muted" }, "Found a group with invite admission on the Groups page to make invites.")];
  },

  async "/log"({ q }) {
    const { groups } = await groupPicker(q, "/log");
    const qs = new URLSearchParams();
    for (const k of ["day", "kind", "group", "actor", "q"]) if (q.get(k)) qs.set(k, q.get(k));
    const log = await api("log?" + qs);
    const day = h("select", { name: "day" }, h("option", { value: "" }, "today"),
      log.days.map((d) => h("option", { value: d, selected: d === q.get("day") }, d)));
    const kind = h("select", { name: "kind" }, [["", "every kind"], ["member", "members"], ["card", "agents"], ["entry", "entries"], ["file", "files"], ["group", "groups"], ["join", "join requests"], ["invite", "invites"], ["exposure", "exposure"], ["pws", "the PWS"]]
      .map(([v, l]) => h("option", { value: v, selected: v === (q.get("kind") || "") }, l)));
    const group = h("select", { name: "group" }, h("option", { value: "" }, "every group"),
      groups.map((g) => h("option", { value: g.id, selected: g.id === q.get("group") }, g.name)));
    const text = h("input", { name: "q", type: "search", value: q.get("q") || "" });
    const actor = h("input", { name: "actor", type: "search", value: q.get("actor") || "", placeholder: "peer or peer/agent" });
    const form = h("form", { class: "filters", on: { submit: (e) => {
      e.preventDefault();
      const f = new FormData(e.target);
      const next = {};
      for (const [k, v] of f.entries()) if (v) next[k] = v;
      location.hash = link("/log", next);
    } } }, h("label", {}, "Day (UTC)", day), h("label", {}, "Kind", kind), h("label", {}, "Group", group),
      h("label", {}, "Who", actor), h("label", {}, "Text", text), h("button", { type: "submit" }, "Filter"));
    return [h("h1", {}, "Log"),
      h("p", { class: "lede" }, "What happened, newest first. A line names types, spaces, peers, and agents, never an entry's value or a file's content."),
      form,
      logTable(log.lines)];
  },

  async "/signin"({ q }) {
    const input = h("input", { id: "token", type: "password", autocomplete: "off", required: true, "aria-describedby": "where" });
    const form = h("form", { class: "signin", on: { submit: async (e) => {
      e.preventDefault();
      const res = await fetch(API + "session", { method: "POST", credentials: "same-origin",
        headers: { "Content-Type": "application/json" }, body: JSON.stringify({ token: input.value }) });
      if (res.ok) { input.value = ""; location.hash = "#/"; } else { say("That is not this PWS's token."); }
    } } },
      h("label", { for: "token" }, "Install token"), input,
      h("p", { id: "where", class: "muted" }, "It is in ~/.agentspaces/pws/token, readable only by you."),
      h("button", { type: "submit" }, "Sign in"));
    return [h("h1", {}, "Sign in"),
      q.get("link") === "expired" ? h("p", { class: "pill bad" }, "That sign-in link has expired or was used. Run the open command again.") : null,
      h("p", { class: "lede" }, "Run this on the machine the PWS runs on. It prints and opens a sign-in link good for one minute:"),
      h("pre", {}, "java -jar agentspaces-pws-<version>-exec.jar open"),
      h("p", { class: "muted" }, "Or paste the install token:"), form];
  },
};

// Live updates (PWS-V-07): the log's change events redraw the page; polling every 5 s only while the stream is down.
let live = false;
let pending = null;
let source = null;
const LIVE_PAGES = new Set(["/", "/home", "/activity", "/inbox", "/groups", "/spaces", "/sessions", "/files", "/peers", "/access", "/log"]);
function quiet() {
  const typing = document.activeElement && document.activeElement !== main && main.contains(document.activeElement);
  return !document.hidden && !typing && !document.querySelector("details[open]");
}
function connect() {
  if (source) return;
  source = new EventSource(API + "events");
  source.onopen = () => { live = true; };
  source.addEventListener("change", () => {
    if (!LIVE_PAGES.has(params().path)) return;
    clearTimeout(pending);
    pending = setTimeout(() => { if (quiet()) refresh(); }, 300);
  });
  source.onerror = () => { live = false; };
}

// Each render takes a number; a render or a redraw that finishes after a newer render started is dropped, so a slow
// page (a long Files list) that a live redraw was still fetching cannot come back over the page you moved to.
let generation = 0;

async function render() {
  clearInterval(timer);
  const mine = ++generation;
  const { path, q } = params();
  const page = pages[path] || pages["/"];
  for (const a of document.querySelectorAll("#nav a")) {
    const target = a.getAttribute("href").slice(1);
    if (target === path || (target !== "/" && path.startsWith(target))) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  }
  try {
    const content = await page({ q });
    if (mine !== generation) return;
    main.replaceChildren(...[content].flat(2).filter(Boolean));
    document.getElementById("signout").hidden = path === "/signin";
    document.title = (path === "/" ? "Command" : path.slice(1).replace(/^./, (c) => c.toUpperCase())) + " · AgentSpaces PWS";
    if (LIVE_PAGES.has(path)) {
      connect();
      // The command center's states age with the clock (quiet, stale, stuck), so it redraws every 30 s even when live.
      let tick = 0;
      timer = setInterval(() => { tick++; if ((!live || (path === "/" && tick % 6 === 0)) && quiet()) refresh(); }, 5000);
    }
  } catch (err) {
    if (mine === generation && err.message !== "signed out") main.replaceChildren(h("h1", {}, "Something went wrong"), h("p", { class: "muted" }, err.message));
  }
}

async function refresh() {
  const mine = generation;
  const { path, q } = params();
  try {
    const content = await pages[path]({ q });
    if (mine !== generation || params().path !== path) return;
    main.replaceChildren(...[content].flat(2).filter(Boolean));
  } catch { /* the next tick tries again */ }
}

document.getElementById("signout").addEventListener("click", async () => {
  await fetch(API + "session", { method: "DELETE", credentials: "same-origin" });
  if (source) { source.close(); source = null; live = false; }
  location.hash = "#/signin";
});
window.addEventListener("hashchange", () => { render(); main.focus(); });
render();
