// Copyright 2026 Bad Monkey, Inc.
// Author: Al Baker
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     https://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! The `agentspaces` command (agentspaces-harness.md D2):
//!
//! ```text
//! agentspaces hook <harness> <event>   stdin: the harness's payload; stdout: its reply
//! agentspaces mcp [--harness h] [--project dir]   the stdio MCP server, bridged to the daemon
//! agentspaces note put|search|get ...  shared memory (D5)
//! agentspaces peers [--capability c] [--query q]   the group's agents
//! agentspaces live on|off|status|sessions|activity   sessions' intermediate output (D12)
//! agentspaces status [--json]          is the resident up, and what does it hold (`daemon status` too)
//! agentspaces token-file               where the command reads the token (`daemon token-file` too)
//! agentspaces resident                 run the resident
//! agentspaces usage [--days n]         what agents wrote to the group's spaces, by the hooks or by choice
//! agentspaces ask <title> --criteria c [--brief b] [--kind answer|change] [--window 10m] [--from name]
//!                                      issue a request to the group's inbox
//! agentspaces inbox [--json]           the open requests and the latest answers
//! agentspaces inbox cancel|extend|release|reopen|accept|reject <id> [--reason r] [--minutes n] [--from name]
//!                                      an owner's action on a request, which a resident carries out
//! agentspaces workers [enable <harness> [--repo dir]... [--max n] [--allow cmd]... | disable <harness>]
//!                                      headless workers for the inbox's requests (off by default)
//! agentspaces join-request [<pws-url>] --group <id>   ask a personal workspace to admit this resident
//! agentspaces --version | help
//! ```
//!
//! A hook always exits 0, so it never fails its harness. Other commands exit 0 on success, 1 when the
//! daemon refuses or cannot be reached, and 2 on a usage error.

use std::io::{IsTerminal, Read, Write};
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::client::{Answer, HarnessClient};
use crate::config::{Env, endpoint};
use crate::hook::{MAX_PAYLOAD, run_hook};
use crate::js;
use crate::mcp_bridge::{bridge_options, flag, parent_pid, run_bridge};

/// The usage text.
pub const USAGE: &str = "usage:
  agentspaces hook <harness> <event>   run a native hook: claude-code, codex, antigravity or grok
  agentspaces mcp [--harness h] [--project dir]   the stdio MCP server, bridged to the daemon
  agentspaces note put --title t [--text x] [--tags a,b] [--session s | --harness h]
  agentspaces note search [query] [--tags a,b] [--repo r] [--limit n]
  agentspaces note get <id>
  agentspaces note withdraw <id>       withdraw a note this machine wrote
  agentspaces peers [--capability c] [--query q]
  agentspaces live on|off|status       share sessions' plans, turns, prompts, and edit notes (off by default)
  agentspaces live sessions [--repo r] | activity [--session s] [--kind k] [--limit n]
  agentspaces status [--json]          show the resident, its group, and its sessions
  agentspaces grok install|uninstall|status [--dry-run]
                                       native first-party Grok components
  agentspaces antigravity install|uninstall|status [--dry-run]
                                       native Antigravity package (requires agy, except dry-run)
  agentspaces codex install|uninstall|status [--dry-run]
                                       wire the Codex CLI to the resident: hooks, MCP server, skills
  agentspaces usage [--days n] [--json]   what agents wrote to the group's spaces: by the hooks, or by choice
  agentspaces ask <title> --criteria c [--brief b] [--kind answer|change] [--window 10m] [--from name]
                                       issue a request to the group: the harnesses bid, one works, another reviews
  agentspaces inbox [--json]           the group's open requests and the latest answers in its outbox
  agentspaces inbox cancel|extend|release|reopen|accept|reject <id> [--reason r] [--minutes n] [--from name]
                                       act on a request: a resident carries the order out, and the inbox shows it
  agentspaces workers [--json]         the headless workers: which harnesses run for the inbox, and what they do
  agentspaces workers enable <harness> [--repo dir]... [--max n] [--allow cmd]...
                                       let a harness bid on, work on and review the inbox's requests headless,
                                       in the shared tree (the current directory by default)
  agentspaces workers disable <harness>   stop starting its runs
  agentspaces token-file               print the token file the command reads for a loopback URL
  agentspaces resident                 run the resident: the fleet member hooks and the MCP server talk to
  agentspaces join-request [<pws-url>] --group <id> [--name n] [--note x] [--wait seconds]
                                       ask a personal workspace to admit this resident to an invite group
  agentspaces --version";

/// This build's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where a command writes.
pub struct Io<'a> {
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

/// The hook's payload: stdin, or nothing when stdin is a terminal or holds more than [`MAX_PAYLOAD`].
fn read_stdin() -> String {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return String::new();
    }
    let mut bytes = Vec::new();
    if stdin.lock().take(MAX_PAYLOAD as u64 + 1).read_to_end(&mut bytes).is_err() || bytes.len() > MAX_PAYLOAD {
        return String::new();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Runs the command over its arguments (without the program name) and returns its exit code.
pub async fn main(argv: &[String], env: &Env) -> i32 {
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    let mut io = Io { out: &mut out, err: &mut err };
    let code = run(argv, env, &mut io).await;
    let _ = io.out.flush();
    code
}

/// Runs one command, writing to `io`.
pub async fn run(argv: &[String], env: &Env, io: &mut Io<'_>) -> i32 {
    let command = argv.first().map(String::as_str);
    let rest = argv.get(1..).unwrap_or_default();
    match command {
        Some("hook") => {
            let (Some(harness), Some(event)) = (rest.first(), rest.get(1)) else {
                let _ = writeln!(io.err, "{USAGE}");
                return 0;
            };
            let out = run_hook(harness, event, &read_stdin(), env).await;
            if !out.is_empty() {
                let _ = writeln!(io.out, "{out}");
            }
            0
        }
        Some("mcp") => {
            match run_bridge(env, &bridge_options(rest, env), tokio::io::stdin(), tokio::io::stdout()).await {
                Ok(()) => 0,
                Err(e) => {
                    let _ = writeln!(io.err, "agentspaces: {e}");
                    1
                }
            }
        }
        Some("note") => note(rest, env, io).await,
        Some("live") => {
            let client = HarnessClient::new(endpoint(env), Duration::from_secs(10));
            match rest.first().map(String::as_str) {
                Some(on @ ("on" | "off")) => print(client.live(Some(on == "on")).await, io),
                Some("status") | None => print(client.live(None).await, io),
                Some("sessions") => print(client.live_view("sessions", &[("repo", flag(rest, "--repo"))]).await, io),
                Some("activity") => print(
                    client
                        .live_view("activity", &[
                            ("session", flag(rest, "--session")),
                            ("repo", flag(rest, "--repo")),
                            ("kind", flag(rest, "--kind")),
                            ("limit", flag(rest, "--limit")),
                        ])
                        .await,
                    io,
                ),
                Some(_) => usage(io, 2),
            }
        }
        Some("peers") => {
            let client = HarnessClient::new(endpoint(env), Duration::from_secs(10));
            print(client.peers(flag(rest, "--capability"), flag(rest, "--query")).await, io)
        }
        Some("usage") => {
            let client = HarnessClient::new(endpoint(env), Duration::from_secs(20));
            if rest.iter().any(|a| a == "--json") {
                print(client.usage(flag(rest, "--days")).await, io)
            } else {
                usage_table(client.usage(flag(rest, "--days")).await, io)
            }
        }
        Some("ask") => {
            let Some(title) = rest.first().filter(|t| !t.starts_with("--")) else { return usage(io, 2) };
            let project = std::env::current_dir().ok().map(|d| d.to_string_lossy().into_owned());
            let body = serde_json::json!({"title": title, "brief": flag(rest, "--brief"),
                "acceptance": flag(rest, "--criteria"), "kind": flag(rest, "--kind"), "window": flag(rest, "--window"),
                "from": flag(rest, "--from"), "project": project});
            let client = HarnessClient::new(endpoint(env), Duration::from_secs(20));
            print(client.ask(&body).await, io)
        }
        Some("inbox") if rest.first().is_some_and(|a| crate::records::Order::ACTIONS.contains(&a.as_str())) => {
            let Some(id) = rest.get(1).filter(|t| !t.starts_with("--")) else { return usage(io, 2) };
            let minutes = match flag(rest, "--minutes").map(|m| m.parse::<i32>()) {
                None => 0,
                Some(Ok(m)) => m,
                Some(Err(_)) => return usage(io, 2),
            };
            let body = serde_json::json!({"reason": flag(rest, "--reason"), "minutes": minutes, "from": flag(rest, "--from")});
            let client = HarnessClient::new(endpoint(env), Duration::from_secs(20));
            print(client.order(id, &rest[0], &body).await, io)
        }
        Some("inbox") => {
            let client = HarnessClient::new(endpoint(env), Duration::from_secs(20));
            if rest.iter().any(|a| a == "--json") { print(client.inbox().await, io) } else { inbox_table(client.inbox().await, io) }
        }
        Some("workers") => workers(rest, env, io).await,
        Some("status") => daemon_status(rest.iter().any(|a| a == "--json"), env, io).await,
        Some("token-file") => {
            let _ = writeln!(io.out, "{}", endpoint(env).token_file);
            0
        }
        // The Java daemon's names, kept for scripts written against it.
        Some("daemon") => match rest.first().map(String::as_str) {
            Some("status") => daemon_status(rest.iter().any(|a| a == "--json"), env, io).await,
            Some("token-file") => {
                let _ = writeln!(io.out, "{}", endpoint(env).token_file);
                0
            }
            _ => usage(io, 2),
        },
        Some("resident") => crate::resident::serve::run(env).await,
        Some("join-request") => join_request(rest, env, io).await,
        Some("codex") => codex(rest, env, io),
        Some("grok") => match crate::grok::setup(rest, env) {
            Ok(lines) => { for line in lines { let _ = writeln!(io.out,"{line}"); } 0 }
            Err(e) => { let usage=e.starts_with("usage:"); let _ = writeln!(io.err,"{e}"); if usage {2}else{1} }
        },
        Some("antigravity") => antigravity(rest, env, io),
        Some("--version" | "version") => {
            let _ = writeln!(io.out, "{VERSION}");
            0
        }
        None | Some("help" | "--help") => usage(io, 0),
        Some(_) => usage(io, 2),
    }
}

fn usage(io: &mut Io<'_>, code: i32) -> i32 {
    let _ = writeln!(io.err, "{USAGE}");
    code
}

/// Prints a 2xx answer's body as indented JSON, or the refusal on stderr.
fn print(answer: Answer, io: &mut Io<'_>) -> i32 {
    match answer {
        Answer::Ok { body, .. } => {
            let text = serde_json::to_string_pretty(&body.unwrap_or(Value::Null)).unwrap_or_default();
            let _ = writeln!(io.out, "{text}");
            0
        }
        Answer::Err { error, .. } => {
            let _ = writeln!(io.err, "agentspaces: {error}");
            1
        }
    }
}

/// Every value of a repeated flag.
fn flags(args: &[String], name: &str) -> Vec<String> {
    args.windows(2).filter(|w| w[0] == name).map(|w| w[1].clone()).collect()
}

/// `agentspaces workers`: lists the headless workers, or enables or disables one (srad/developer-tools/pws-inbox.md).
/// The settings live in `<home>/workers.json`, which the resident reads on each tick.
async fn workers(rest: &[String], env: &Env, io: &mut Io<'_>) -> i32 {
    use crate::resident::workers::{self as w, HARNESSES};
    let home = crate::config::home(env);
    match rest.first().map(String::as_str) {
        Some(verb @ ("enable" | "disable")) => {
            let Some(harness) = rest.get(1).filter(|h| HARNESSES.contains(&h.as_str())) else {
                let _ = writeln!(io.err, "agentspaces: name a harness: {}", HARNESSES.join(", "));
                return 2;
            };
            let mut config = w::read_config(&home);
            let worker = config.harnesses.entry(harness.clone()).or_default();
            worker.enabled = verb == "enable";
            if verb == "enable" {
                let mut repos = flags(rest, "--repo");
                if repos.is_empty() && worker.repos.is_empty() {
                    repos.push(std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default());
                }
                for r in repos {
                    let full = std::fs::canonicalize(&r).map(|p| p.display().to_string()).unwrap_or(r);
                    if !worker.repos.contains(&full) {
                        worker.repos.push(full);
                    }
                }
                if let Some(max) = flag(rest, "--max").and_then(|m| m.parse::<usize>().ok()) {
                    worker.max = max.clamp(1, 4);
                }
                for a in flags(rest, "--allow") {
                    if !worker.allow.contains(&a) {
                        worker.allow.push(a);
                    }
                }
                if worker.max == 0 {
                    worker.max = 1;
                }
            }
            if let Err(e) = w::write_config(&home, &config) {
                let _ = writeln!(io.err, "agentspaces: could not write {}: {e}", home.join(w::FILE).display());
                return 1;
            }
            let worker = &config.harnesses[harness];
            let _ = writeln!(io.out, "{harness} worker {}: repos {}; at most {} at a time; allowed commands: {}",
                if worker.enabled { "on" } else { "off" }, worker.repos.join(", "), worker.max,
                if worker.allow.is_empty() { "read-only git".into() } else { format!("read-only git, {}", worker.allow.join(", ")) });
            0
        }
        _ => {
            let client = HarnessClient::new(endpoint(env), Duration::from_secs(10));
            let answer = client.workers().await;
            if rest.iter().any(|a| a == "--json") {
                return print(answer, io);
            }
            let body = match answer {
                Answer::Ok { body, .. } => body.unwrap_or(Value::Null),
                Answer::Err { .. } => json!({"workers": w::read_config(&home).harnesses.iter().map(|(h, x)| json!({
                    "harness": h, "enabled": x.enabled, "repos": x.repos, "max": x.max, "running": 0, "runsToday": 0}))
                    .collect::<Vec<_>>()}),
            };
            let list = body["workers"].as_array().cloned().unwrap_or_default();
            if list.is_empty() {
                let _ = writeln!(io.out, "No headless workers. Enable one with agentspaces workers enable <harness>.");
                return 0;
            }
            for x in list {
                let _ = writeln!(io.out, "{:<12} {:<4} running {}  runs today {}  {}", x["harness"].as_str().unwrap_or(""),
                    if x["enabled"] == true { "on" } else { "off" }, x["running"], x["runsToday"],
                    x["repos"].as_array().map(|r| r.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default());
            }
            0
        }
    }
}

/// `agentspaces inbox`: one line per open request, then one per answer, newest first.
fn inbox_table(answer: Answer, io: &mut Io<'_>) -> i32 {
    let body = match answer {
        Answer::Ok { body, .. } => body.unwrap_or(Value::Null),
        Answer::Err { error, .. } => {
            let _ = writeln!(io.err, "agentspaces: {error}");
            return 1;
        }
    };
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let requests = body["requests"].as_array().cloned().unwrap_or_default();
    let responses = body["responses"].as_array().cloned().unwrap_or_default();
    if requests.is_empty() && responses.is_empty() {
        let _ = writeln!(io.out, "The inbox is empty. Issue a request with agentspaces ask, or from the PWS Inbox page.");
        return 0;
    }
    if !requests.is_empty() {
        let _ = writeln!(io.out, "open requests");
        for r in &requests {
            let _ = writeln!(io.out, "  {:<10} {:<2} bids  {}  ({})", s(&r["state"]),
                r["bids"].as_array().map_or(0, Vec::len), s(&r["title"]), s(&r["id"]));
        }
    }
    if !responses.is_empty() {
        let _ = writeln!(io.out, "answers");
        for r in &responses {
            let _ = writeln!(io.out, "  {:<10} {}  by {}  ({})", s(&r["state"]), s(&r["title"]), s(&r["by"]), s(&r["request"]));
            if let Some(text) = r["answer"].as_str() {
                let first: String = text.lines().next().unwrap_or("").chars().take(160).collect();
                let _ = writeln!(io.out, "             {first}");
            }
        }
    }
    0
}

async fn daemon_status(as_json: bool, env: &Env, io: &mut Io<'_>) -> i32 {
    let target = endpoint(env);
    let answer = HarnessClient::new(target.clone(), Duration::from_secs(5)).status().await;
    let body = match answer {
        Answer::Ok { body, .. } => body.unwrap_or_else(|| json!({})),
        Answer::Err { error, .. } => {
            let _ = writeln!(io.err, "agentspaces: the resident at {} is not answering: {error}", target.display());
            return 1;
        }
    };
    if as_json {
        let _ = writeln!(io.out, "{body}");
        return 0;
    }
    let sessions: &[Value] = body.get("sessions").and_then(Value::as_array).map_or(&[], Vec::as_slice);
    let _ = write!(
        io.out,
        "resident {}\npeer     {}\ngroup    {} ({} other members)\nsessions {}\n",
        target.display(),
        js::string(body.get("peer")),
        js::string(body.get("group")),
        js::string(body.get("members")),
        sessions.len()
    );
    for s in sessions {
        let repo = if js::truthy(s.get("repo")) { format!(" in {}", js::string(s.get("repo"))) } else { String::new() };
        let _ = writeln!(
            io.out,
            "  {} {} as {}{repo}",
            js::string(s.get("harness")),
            js::string(s.get("sessionId")),
            js::string(s.get("agent"))
        );
    }
    0
}

async fn note(rest: &[String], env: &Env, io: &mut Io<'_>) -> i32 {
    let client = HarnessClient::new(endpoint(env), Duration::from_secs(10));
    let sub = rest.first().map(String::as_str);
    let args = rest.get(1..).unwrap_or_default();
    let positional = args
        .iter()
        .enumerate()
        .find(|(i, a)| !a.starts_with("--") && (*i == 0 || !args[i - 1].starts_with("--")))
        .map(|(_, a)| a.as_str());
    match sub {
        Some("put") => {
            let Some(title) = flag(args, "--title") else {
                let _ = writeln!(io.err, "agentspaces note put: --title is required");
                return 2;
            };
            let session = flag(args, "--session").or_else(|| env.get("AGENTSPACES_SESSION"));
            let mut body = Map::new();
            body.insert("title".into(), json!(title));
            body.insert("text".into(), json!(flag(args, "--text")));
            let tags: Vec<&str> = flag(args, "--tags").map(|t| t.split(',').collect()).unwrap_or_default();
            body.insert("tags".into(), json!(tags));
            body.insert("ttl".into(), json!(flag(args, "--ttl")));
            body.insert("path".into(), json!(flag(args, "--path")));
            match session {
                Some(session) => {
                    body.insert("session".into(), json!(session));
                }
                None => {
                    body.insert("harness".into(), json!(flag(args, "--harness").unwrap_or("cli")));
                    let cwd = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
                    body.insert("project".into(), json!(cwd));
                    body.insert("client".into(), json!(parent_pid()));
                }
            }
            print(client.put_note(&Value::Object(body)).await, io)
        }
        Some("search") => print(
            client
                .search_notes(positional, flag(args, "--tags"), flag(args, "--repo"), flag(args, "--limit"))
                .await,
            io,
        ),
        Some("withdraw") => match positional {
            Some(id) => print(client.withdraw_note(id).await, io),
            None => {
                let _ = writeln!(io.err, "agentspaces note withdraw: name the note's id");
                2
            }
        },
        Some("get") => match positional {
            Some(id) => print(client.get_note(id).await, io),
            None => {
                let _ = writeln!(io.err, "agentspaces note get: name the note's id");
                2
            }
        },
        _ => usage(io, 2),
    }
}

/// `agentspaces join-request`: asks a personal workspace (the URL given, else this machine's) to admit
/// this resident's peer to an invite group, prints the verification code the owner compares, waits for
/// the owner, and keeps the credential in the resident's keystore, which presents it when it joins that
/// group. This speaks HTTP to the workspace, not the wire, and not the resident's API.
async fn join_request(rest: &[String], env: &Env, io: &mut Io<'_>) -> i32 {
    use agentspaces_bootstrap::join_request::{self as request, Outcome};
    let Some(group) = flag(rest, "--group").filter(|g| !g.trim().is_empty()) else {
        let _ = writeln!(io.err, "agentspaces join-request: give the group, --group aspace://<id>");
        return 2;
    };
    let mut skip = false;
    let mut positional = None;
    for arg in rest {
        if skip {
            skip = false;
        } else if arg.starts_with("--") {
            skip = true;
        } else if positional.is_none() {
            positional = Some(arg.clone());
        }
    }
    let Some(url) = positional.or_else(|| crate::resident::join::pws_target(env).map(|t| t.url)) else {
        let _ = writeln!(io.err, "agentspaces join-request: give the workspace's URL; this machine runs none");
        return 2;
    };
    let wait = match flag(rest, "--wait").map(str::parse::<u64>) {
        None => Duration::from_secs(600),
        Some(Ok(seconds)) => Duration::from_secs(seconds),
        Some(Err(_)) => {
            let _ = writeln!(io.err, "agentspaces join-request: --wait is a number of seconds");
            return 2;
        }
    };
    let Some(home) = crate::resident::serve::home_of(env) else {
        let _ = writeln!(io.err, "agentspaces join-request: the resident's settings do not parse");
        return 2;
    };
    let keystore = std::path::PathBuf::from(crate::resident::join::keystore_dir(&home, env));
    let identity = match agentspaces::keystore::load_or_create(&keystore) {
        Ok(identity) => identity,
        Err(e) => {
            let _ = writeln!(io.err, "agentspaces join-request: {e}");
            return 1;
        }
    };
    let host = std::process::Command::new("hostname").output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default();
    let name = flag(rest, "--name").map(str::to_owned)
        .unwrap_or_else(|| format!("agentspaces resident{}", if host.is_empty() { String::new() } else { format!(" on {host}") }));
    let note = flag(rest, "--note").unwrap_or_default();
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(client) => client,
        Err(e) => {
            let _ = writeln!(io.err, "agentspaces join-request: {e}");
            return 1;
        }
    };
    let pending = match request::post(&client, &url, group, &identity, &name, note).await {
        Ok(pending) => pending,
        Err(e) => {
            let _ = writeln!(io.err, "agentspaces join-request: {e}");
            return 1;
        }
    };
    let _ = writeln!(
        io.out,
        "Asked {url} to admit peer {} to {}.\nVerification code: {}\nThe owner sees this code beside the request; they approve it only when the codes match.\nWaiting up to {} s for the owner (request {}).",
        identity.peer_id(), pending.group, pending.code, wait.as_secs(), pending.id
    );
    let _ = io.out.flush();
    match request::wait(&client, &url, &pending.id, wait, Duration::from_secs(2)).await {
        Ok(Outcome::Approved(credential)) => match agentspaces::keystore::save_credential(&keystore, &pending.group, &credential) {
            Ok(path) => {
                let _ = writeln!(
                    io.out,
                    "Approved. The credential is in {}; the resident presents it when it joins {}.",
                    path.display(), pending.group
                );
                0
            }
            Err(e) => {
                let _ = writeln!(io.err, "agentspaces join-request: approved, but the credential was not kept: {e}");
                1
            }
        },
        Ok(Outcome::Denied(reason)) => {
            let _ = writeln!(io.err, "The owner denied the request{}.", reason.map(|r| format!(": {r}")).unwrap_or_default());
            1
        }
        Ok(Outcome::Ended(status)) => {
            let _ = writeln!(io.err, "The request ended: {status}.");
            1
        }
        Err(e) => {
            let _ = writeln!(io.err, "agentspaces join-request: {e}");
            1
        }
    }
}

/// `agentspaces usage` as a table: one row per agent, what the model chose to write and what the hooks did.
fn usage_table(answer: Answer, io: &mut Io<'_>) -> i32 {
    let body = match answer {
        Answer::Ok { body: Some(body), .. } => body,
        other => return print(other, io),
    };
    let _ = writeln!(io.out, "the last {} day(s): what each agent wrote to the group's spaces, and read from them", body["days"]);
    let _ = writeln!(io.out, "{:<34} {:>8} {:>8} {:>8}  by the model", "agent", "model", "hooks", "reads");
    for a in body["agents"].as_array().into_iter().flatten() {
        let chosen: Vec<String> = a["records"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, c)| c["byModel"].as_u64().unwrap_or(0) > 0)
            .map(|(r, c)| format!("{r} {}", c["byModel"]))
            .collect();
        let _ = writeln!(io.out, "{:<34} {:>8} {:>8} {:>8}  {}", a["agent"].as_str().unwrap_or(""), a["byModel"].as_u64().unwrap_or(0),
                         a["byHooks"].as_u64().unwrap_or(0), a["reads"].as_u64().unwrap_or(0),
                         if chosen.is_empty() { "-".to_string() } else { chosen.join(", ") });
    }
    0
}

/// `agentspaces codex install|uninstall|status [--dry-run]`.
fn codex(rest: &[String], env: &Env, io: &mut Io<'_>) -> i32 {
    let Some(paths) = crate::codex_setup::Paths::of(env) else {
        let _ = writeln!(io.err, "agentspaces codex: HOME is not set");
        return 2;
    };
    let dry = rest.iter().any(|a| a == "--dry-run");
    match rest.first().map(String::as_str) {
        Some(action @ ("install" | "uninstall")) => match crate::codex_setup::apply(&paths, action == "uninstall", dry) {
            Ok(done) => {
                for line in done {
                    let _ = writeln!(io.out, "{line}");
                }
                if action == "install" && !dry {
                    let _ = writeln!(io.out, "Next: start Codex, open /hooks, and trust the AgentSpaces hooks; Codex runs a \
new hook only once you trust it. A file changed here was copied to <file>.agentspaces-backup first.");
                }
                0
            }
            Err(e) => {
                let _ = writeln!(io.err, "agentspaces codex {action}: {e}");
                1
            }
        },
        Some("status") => {
            let all = crate::codex_setup::status(&paths);
            for (what, ok) in &all {
                let _ = writeln!(io.out, "{} {what}", if *ok { "yes" } else { "no " });
            }
            if all.iter().all(|(_, ok)| *ok) { 0 } else { 1 }
        }
        _ => usage(io, 2),
    }
}

/// Native installation is scoped to Antigravity; the package implementation lives in ../antigravity.
fn antigravity(rest: &[String], env: &Env, io: &mut Io<'_>) -> i32 {
    let dry = rest.iter().any(|a| a == "--dry-run");
    if rest.iter().skip(1).any(|a| a != "--dry-run") { return usage(io, 2); }
    let home = crate::config::home(env);
    let result = match rest.first().map(String::as_str) {
        Some("install") => agentspaces_antigravity::setup::install(&home,&crate::config::binary(env),dry,&mut crate::antigravity::command),
        Some("uninstall") => agentspaces_antigravity::setup::uninstall(&home,dry,&mut crate::antigravity::command),
        Some("status") => {
            for line in agentspaces_antigravity::setup::status(&home,&crate::config::binary(env)) {let _ = writeln!(io.out,"{line}");}
            match crate::antigravity::command(&["--version".into()]) {
                Ok(version) => {let _ = writeln!(io.out,"Antigravity CLI: {}",version.trim());}
                Err(e) => {let _ = writeln!(io.err,"{e}");return 1;}
            }
            match crate::antigravity::command(&["plugin".into(),"list".into(),"--json".into()])
                .and_then(|list| agentspaces_antigravity::setup::installed(&list)) {
                Ok(true) => {let _ = writeln!(io.out,"native plugin present (enablement and /mcp must be checked in client)");return 0;}
                Ok(false) => {let _ = writeln!(io.out,"native plugin absent");return 1;}
                Err(e) => Err(e),
            }
        }
        _ => return usage(io, 2),
    };
    match result {
        Ok(lines) => {for line in lines {let _ = writeln!(io.out,"{line}");}0}
        Err(e) => {let _ = writeln!(io.err,"agentspaces antigravity: {e}");1}
    }
}
