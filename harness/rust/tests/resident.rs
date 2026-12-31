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

//! The resident end to end, as the Java end-to-end suite drives the Java daemon: the `agentspaces`
//! binary runs a resident in a scratch home (a group of its own on loopback, no PWS), and the same binary
//! runs the hooks and the MCP bridge against it over its socket. Then a hook with no resident starts one
//! (PWS-H-02). Loopback only, no model.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const BIN: &str = env!("CARGO_BIN_EXE_agentspaces");

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("agentspaces-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::write(dir.join("repo/.git/config"), "[remote \"origin\"]\n\turl = git@github.com:acme/app.git\n").unwrap();
        Scratch { dir: dir.canonicalize().unwrap() }
    }

    fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    fn repo(&self) -> String {
        self.dir.join("repo").to_string_lossy().into_owned()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", &self.dir)
            .env("USER", "tester")
            .env("AGENTSPACES_HOME", self.home())
            .env("AGENTSPACES_PWS", "off")
            .env("AGENTSPACES_RESIDENT_PORT", "off")
            .env("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")
            .env("AGENTSPACES_LIVE_DEFAULT", "on");
        command
    }

    fn run(&self, args: &[&str], stdin: &str) -> (i32, String) {
        let mut child = self.command(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    }

    fn hook(&self, harness: &str, event: &str, payload: Value) -> String {
        self.run(&["hook", harness, event], &payload.to_string()).1
    }

    fn socket(&self) -> PathBuf {
        agentspaces_harness::resident::socket_path(&self.home())
    }

    fn wait_for_socket(&self, within: Duration) -> Duration {
        let started = Instant::now();
        while !self.socket().exists() {
            assert!(started.elapsed() < within, "no resident socket within {within:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
        started.elapsed()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn stop(mut child: Child) {
    let _ = Command::new("kill").args(["-TERM", &child.id().to_string()]).status();
    let _ = child.wait();
}

fn context_of(reply: &str) -> String {
    let value: Value = serde_json::from_str(reply).unwrap_or_else(|_| panic!("not JSON: {reply:?}"));
    value["hookSpecificOutput"]["additionalContext"].as_str().unwrap().to_string()
}

#[test]
fn two_harnesses_share_sessions_notes_and_live_work_through_the_resident() {
    let s = Scratch::new("resident-e2e");
    let resident = s.command(&["resident"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let up = s.wait_for_socket(Duration::from_secs(30));
    eprintln!("measured: resident with a group of its own answered on its socket in {} ms", up.as_millis());
    let repo = s.repo();

    // SessionStart: the second session's context names the first.
    let claude = context_of(&s.hook("claude-code", "SessionStart",
        json!({"session_id": "6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d", "cwd": repo, "source": "startup"})));
    assert!(claude.contains("AgentSpaces fleet context (group harness)"));
    assert!(claude.contains("harness-claude-code-6f1c2a9e"));
    let started = Instant::now();
    let codex = context_of(&s.hook("codex", "SessionStart", json!({"session_id": "thr_123", "cwd": repo, "source": "startup"})));
    eprintln!("measured: a SessionStart hook through the socket took {} ms", started.elapsed().as_millis());
    assert!(codex.contains("harness-codex-thr123"));
    assert!(codex.contains("Other sessions in this repository (1):"));
    assert!(codex.contains("claude-code session 6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d"));

    // Live work: Codex plans, patches, and concludes; Claude Code edits the same file and is warned.
    s.hook("codex", "PostToolUse", json!({"session_id": "thr_123", "cwd": repo, "tool_name": "update_plan",
        "tool_input": {"plan": [{"step": "Write a failing test", "status": "completed"},
                                {"step": "Add a lock", "status": "in_progress"}]}}));
    s.hook("codex", "PreToolUse", json!({"session_id": "thr_123", "cwd": repo, "tool_name": "apply_patch",
        "tool_input": {"command": "*** Begin Patch\n*** Update File: src/Upload.java\n+lock\n*** End Patch"}}));
    // It patched a file and left nothing for the group: its first stop is held back (Codex continues with
    // the reason as its prompt); the continued turn's stop passes.
    let held: Value = serde_json::from_str(&s.hook("codex", "Stop", json!({"session_id": "thr_123", "cwd": repo,
        "last_assistant_message": "Added a lock around the upload counter."}))).unwrap();
    assert_eq!(held["decision"], "block");
    assert!(held["reason"].as_str().unwrap().contains("space_put"), "{held}");
    assert_eq!(s.hook("codex", "Stop", json!({"session_id": "thr_123", "cwd": repo, "stop_hook_active": true,
        "last_assistant_message": "Added a lock around the upload counter."})), "{}");
    let warning = context_of(&s.hook("claude-code", "PreToolUse", json!({"session_id": "6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d",
        "cwd": repo, "tool_name": "Edit", "tool_input": {"file_path": format!("{repo}/src/Upload.java"),
        "old_string": "a", "new_string": "b"}})));
    assert!(warning.contains("src/Upload.java is also being edited by codex session thr_123"), "{warning}");
    let digest = context_of(&s.hook("claude-code", "UserPromptSubmit", json!({"session_id": "6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d",
        "cwd": repo, "prompt": "go on"})));
    assert!(digest.contains("since your last prompt"));
    assert!(digest.contains("codex harness-codex-thr123 concluded: Added a lock around the upload counter."), "{digest}");

    // The MCP bridge: Codex shares a note, which Claude Code's next context lists.
    let messages = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18",
               "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 9, "method": 5}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "space_put", "arguments": {
               "title": "UploadTest is flaky in parallel", "text": "It shares a counter. Key AKIAABCDEFGHIJKLMNOP leaked.",
               "tags": ["gotcha", "tests"]}}}),
    ];
    let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
    let (code, out) = s.run(&["mcp", "--harness", "codex", "--project", &repo], &input);
    assert_eq!(code, 0);
    let answers: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(answers.len(), 4, "no answer to the notification, one to every request: {out}");
    let bad_method = answers.iter().find(|a| a["id"] == 9).unwrap();
    assert_eq!(bad_method["error"]["code"], -32600, "a non-string method is answered");
    let answers: Vec<Value> = answers.into_iter().filter(|a| a["id"] != 9).collect();
    assert_eq!(answers[0]["result"]["serverInfo"]["name"], "agentspaces-harness");
    let tools: Vec<&str> = answers[1]["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(["space_put", "space_search", "space_get", "peer_discover"].iter().all(|t| tools.contains(t)));
    let put: Value = serde_json::from_str(answers[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(put["agent"], "harness-codex-thr123");
    assert_eq!(put["repo"], "git@github.com:acme/app.git");
    assert_eq!(put["redactions"], 1);
    assert_eq!(put["attestation"], "AGENT_ATTESTED");
    let again = context_of(&s.hook("claude-code", "SessionStart",
        json!({"session_id": "6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d", "cwd": repo, "source": "resume"})));
    assert!(again.contains("Notes for this repository, newest first (1):"));
    assert!(again.contains("[gotcha, tests] UploadTest is flaky in parallel"));
    assert!(again.contains("codex, agent harness-codex-thr123"));
    let (_, found) = s.run(&["note", "search", "flaky upload"], "");
    let found: Value = serde_json::from_str(&found).unwrap();
    assert_eq!(found["notes"][0]["title"], "UploadTest is flaky in parallel");
    assert!(found["notes"][0]["text"].as_str().unwrap().contains("[REDACTED:aws-access-key]"));

    // The live view, and the end of a session.
    let (_, live) = s.run(&["live", "sessions", "--repo", "git@github.com:acme/app.git"], "");
    let live: Value = serde_json::from_str(&live).unwrap();
    let codex_view = live["sessions"].as_array().unwrap().iter().find(|v| v["session"] == "thr_123").unwrap();
    assert_eq!(codex_view["lastTurn"], "Added a lock around the upload counter.");
    assert_eq!(codex_view["plan"]["steps"], json!(["completed: Write a failing test", "in_progress: Add a lock"]));
    assert_eq!(s.hook("codex", "SessionEnd", json!({"session_id": "thr_123"})), "");
    let (code, status) = s.run(&["status"], "");
    assert_eq!(code, 0);
    assert!(status.contains("sessions 1") && status.contains("harness-claude-code-6f1c2a9e"), "{status}");
    assert!(status.starts_with("resident unix:"), "{status}");
    assert!(s.socket().starts_with("/tmp/"), "this scratch home is too long for a socket inside it");
    stop(resident);
    assert!(!s.socket().exists(), "a stopped resident removes its socket");
}

#[test]
fn a_hook_that_finds_no_resident_starts_one_and_goes_on() {
    let s = Scratch::new("resident-autostart");
    s.run(&["--version"], ""); // the first launch in a test process is slow on macOS; measure the second
    let started = Instant::now();
    let out = s.hook("claude-code", "SessionStart", json!({"session_id": "s-1", "cwd": s.repo(), "source": "startup"}));
    let hook_took = started.elapsed();
    assert_eq!(out, "", "the first hook fails open");
    eprintln!("measured: the hook that started a resident returned in {} ms", hook_took.as_millis());
    // Goal: the hook does not wait for the resident; typical 5 to 15 ms (2026-11-26); out of bounds past 1 s.
    assert!(hook_took < Duration::from_secs(1), "the hook did not wait for the resident: {hook_took:?}");
    let up = s.wait_for_socket(Duration::from_secs(30));
    eprintln!("measured: the started resident answered {} ms after the hook returned", up.as_millis());
    let context = context_of(&s.hook("claude-code", "SessionStart", json!({"session_id": "s-1", "cwd": s.repo(), "source": "resume"})));
    assert!(context.contains("This session is fleet agent harness-claude-code-s1."));
    assert!(context.contains("7. Sign what you write: start every note, task brief, task update, review request and verdict \
with \"From harness-claude-code-s1: \""), "the checklist names the session's own id to sign with");
    // A resident a hook started has no terminal: its log goes to a file under its home, rolled at 10 MB.
    assert!(s.home().join("logs").join("resident.log").exists(), "the resident writes its log file");
    assert!(s.home().join("logs").join("resident.out").exists(), "its raw output has a file of its own");
    assert!(!s.home().join("resident.log").exists(), "no log outside the rolled one grows");
    let address: Value = serde_json::from_str(&std::fs::read_to_string(s.home().join("resident.json")).unwrap()).unwrap();
    let pid = address["pid"].as_u64().unwrap().to_string();
    let _ = Command::new("kill").args(["-TERM", &pid]).status();
    let gone = Instant::now();
    while s.socket().exists() && gone.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!s.socket().exists());
    let _ = Path::new(&pid);
}

/// PWS-H-07: a resident that started without a personal workspace moves to the group one offers later,
/// keeping its sessions (ids, start times), with their presence in the new group and agent-attested. The
/// two groups here are founded on loopback; the run in tools/conformance/pws (`late`) moves to a real PWS.
#[tokio::test(flavor = "multi_thread")]
async fn a_resident_moves_to_a_new_group_keeping_its_sessions() {
    use agentspaces::space::Template;
    use agentspaces_harness::Env;
    use agentspaces_harness::records::Presence;
    use agentspaces_harness::resident::{join, Resident, SessionRequest, Settings};

    let base = Scratch::new("resident-move");
    let env = |user: &str| {
        Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", user), ("AGENTSPACES_PWS", "off"),
                 ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")])
    };
    let (home_a, home_b) = (base.dir.join("a"), base.dir.join("b"));
    let a = join::join(&home_a, &env("alice"), Duration::from_secs(30)).await.unwrap();
    let b = join::join(&home_b, &env("bob"), Duration::from_secs(30)).await.unwrap();
    let group_b = b.fleet.peer().group_id().to_string();
    let resident = Resident::new(a.fleet.clone(), a.group_name.clone(), a.source.clone(), Settings::new(home_a)).unwrap();
    for (harness, id) in [("claude-code", "6f1c2a9e-0b3d"), ("codex", "thr_123")] {
        resident.register(SessionRequest { harness: harness.into(), session_id: id.into(), cwd: Some(base.repo()),
            repo: Some("git@github.com:acme/app.git".into()), capabilities: vec!["java".into()], ..Default::default() })
            .await.unwrap();
    }
    let before = resident.sessions().await;
    let group_a = resident.fleet().peer().group_id().to_string();

    let started = Instant::now();
    let old = resident.move_to(b).await;
    eprintln!("measured: two sessions moved to another group in {} ms", started.elapsed().as_millis());
    old.close().await.unwrap();

    assert_eq!(resident.fleet().peer().group_id(), group_b);
    assert_ne!(group_a, group_b);
    let after = resident.sessions().await;
    assert_eq!(after.iter().map(|s| &s.session_id).collect::<Vec<_>>(), before.iter().map(|s| &s.session_id).collect::<Vec<_>>());
    assert_eq!(after.iter().map(|s| s.registered).collect::<Vec<_>>(), before.iter().map(|s| s.registered).collect::<Vec<_>>(),
               "each session keeps its start");
    let presence = resident.fleet().space("harness-presence")
        .read_all_typed::<Presence>(&Template::of::<Presence>(), 16).await.unwrap();
    let mut sessions: Vec<String> = presence.iter().map(|p| p.value().session.clone()).collect();
    sessions.sort();
    assert_eq!(sessions, ["6f1c2a9e-0b3d", "thr_123"], "presence written in the new group");
    assert!(presence.iter().all(|p| p.view().attestation().as_str() == "AGENT_ATTESTED"));
    for p in &presence {
        let original = before.iter().find(|s| s.session_id == p.value().session).unwrap();
        assert_eq!(p.value().since, original.registered, "the presence keeps the session's start");
        assert_eq!(p.value().capabilities, ["java"]);
    }
    resident.close().await;
    let _ = resident.fleet().close().await;
}

/// A large cached file goes to the content swarm with the cache's lease, marked `harness.kind=data`; once no live
/// cache entry names it, the sweep releases it, while a copy a live entry names stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_cache_copy_on_the_swarm_is_released_once_no_entry_names_it() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{cache, join, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-cache-sweep");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "sweep"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let resident = Resident::new(joined.fleet.clone(), joined.group_name, joined.source, Settings::new(base.dir.join("h"))).unwrap();
    let (session, _) = resident.register(SessionRequest { harness: "claude-code".into(), session_id: "c1".into(),
        cwd: Some(base.repo()), ..Default::default() }).await.unwrap();
    assert_eq!(cache::sweep_older_than(&resident, 0).await, 0, "nothing to do before the swarm starts");

    let big = |seed: &str| format!("{seed}\n{}", "fn line() {}\n".repeat(2_000));
    let gone = cache::cache_derived(&resident, &session, "summary:big-a.rs", &big("a"), None, None, None).await.unwrap();
    let kept = cache::cache_derived(&resident, &session, "summary:big-b.rs", &big("b"), None, None, None).await.unwrap();
    let (gone_root, kept_root) = (gone["root"].as_str().unwrap().to_string(), kept["root"].as_str().unwrap().to_string());
    assert_eq!(gone["inline"], false, "over 16,384 characters goes to the swarm");
    let content = resident.content_if_started().await.expect("publishing started the swarm");
    let held = |root: &str| content.artifacts().iter().any(|a| a.manifest.root == root
        && a.manifest.attrs.iter().flatten().any(|(k, v)| k == "harness.kind" && v == "data"));
    assert!(held(&gone_root) && held(&kept_root));

    // The first entry lapses (withdrawn here, as its lease would end); the sweep releases its copy only.
    resident.cancel_as("harness-claude-code-c1", "data", &gone["id"].as_str().unwrap().into()).await.unwrap();
    assert_eq!(cache::sweep_older_than(&resident, 0).await, 1);
    assert!(!held(&gone_root), "the copy no entry names is released");
    assert!(held(&kept_root), "the copy a live entry names stays");
    assert_eq!(cache::sweep_older_than(&resident, 0).await, 0, "nothing more to release");
    assert_eq!(cache::sweep(&resident).await, 0, "with the grace, a young copy is left alone");
    resident.close().await;
    let _ = resident.fleet().close().await;
}

/// The file history (srad/developer-tools/harness-file-history.md): each file read or edited is the current entry of
/// its path in the repository's tree; a file's history lists every content it had, and any version reads back;
/// writes to several files coalesce into one version; a path another session holds reserved stays as that session
/// wrote it; text is redacted; collection keeps what retention keeps.
#[tokio::test(flavor = "multi_thread")]
async fn a_repository_tree_keeps_the_current_file_and_its_history() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{cache, coord, files, join, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-file-history");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "history"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let mut settings = Settings::new(base.dir.join("h"));
    settings.redact_patterns = vec!["SECRET-[0-9]+".into()];
    let resident = Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap();
    let repo = base.repo();
    let (one, _) = resident.register(SessionRequest { harness: "claude-code".into(), session_id: "h1".into(),
        cwd: Some(repo.clone()), repo: Some(repo.clone()), ..Default::default() }).await.unwrap();
    let (two, _) = resident.register(SessionRequest { harness: "codex".into(), session_id: "h2".into(),
        cwd: Some(repo.clone()), repo: Some(repo.clone()), ..Default::default() }).await.unwrap();
    std::fs::create_dir_all(format!("{repo}/src")).unwrap();
    let file = format!("{repo}/src/Big.java");
    let body = |n: usize| format!("{}{}", "class Big { int field; }\n".repeat(1_500), "// change\n".repeat(n));

    // Eleven contents of one file, each a version; the bytes the node store grew by.
    std::fs::write(&file, body(0)).unwrap();
    cache::cache_file(&resident, &one, &file, "source", true).await.unwrap();
    files::flush(&resident, true).await;
    let (_, nodes) = resident.pdt_if_started().await.expect("the trees started");
    let after_one = nodes.total_bytes();
    for n in 1..=10 {
        std::fs::write(&file, body(n)).unwrap();
        let done = cache::cache_file(&resident, &one, &file, "edited", true).await.unwrap();
        assert_eq!(done["tree"].as_str().map(|t| t.starts_with("harness-files/")), Some(true), "{done}");
        files::flush(&resident, true).await;
    }
    let size = body(0).len() as u64;
    let grew = nodes.total_bytes() - after_one;
    println!("measured: one copy {size} bytes; 10 more versions grew the node store by {grew} bytes ({:.1} copies)",
             grew as f64 / size as f64);

    // The current file is one read; the history lists every content, newest first; any version reads back.
    let got = cache::get(&resident, &one, &file, 100_000).await.unwrap();
    assert_eq!(got["current"]["kind"], "edited", "{got}");
    assert_eq!(got["current"]["matchesDisk"], true);
    assert!(got["text"].as_str().unwrap().ends_with("// change\n".repeat(10).as_str()));
    let history = files::history(&resident, &one, "src/Big.java", 50).await.unwrap();
    assert_eq!(history.len(), 11, "every content a version: {history:?}");
    assert_eq!(history[10]["kind"], "source");
    let oldest = history[10]["version"].as_str().unwrap().to_string();
    let first = cache::get_version(&resident, &one, &file, Some(&oldest), 100_000).await.unwrap();
    assert_eq!(first["text"], body(0), "the first version reads back as it was");

    // Two files written within the window land as one version.
    std::fs::write(format!("{repo}/src/a.txt"), "a\n").unwrap();
    std::fs::write(format!("{repo}/src/b.txt"), "b\n").unwrap();
    let pdt = resident.pdt().await.unwrap();
    let name = files::ref_name(one.repo.as_deref().unwrap());
    let before = pdt.map_ref(&name).unwrap().history(1_000).await.unwrap().len();
    cache::cache_file(&resident, &one, &format!("{repo}/src/a.txt"), "source", true).await.unwrap();
    cache::cache_file(&resident, &one, &format!("{repo}/src/b.txt"), "source", true).await.unwrap();
    assert_eq!(files::flush(&resident, true).await, 1, "one version for both files");
    assert_eq!(pdt.map_ref(&name).unwrap().history(1_000).await.unwrap().len(), before + 1);

    // A path another session holds reserved stays as that session wrote it.
    std::fs::write(format!("{repo}/src/a.txt"), "a by codex\n").unwrap();
    cache::cache_file(&resident, &two, &format!("{repo}/src/a.txt"), "edited", true).await.unwrap();
    files::flush(&resident, true).await;
    coord::reserve(&resident, &two, "src/a.txt", None, None).await.unwrap();
    std::fs::write(format!("{repo}/src/a.txt"), "a by claude\n").unwrap();
    cache::cache_file(&resident, &one, &format!("{repo}/src/a.txt"), "edited", true).await.unwrap();
    files::flush(&resident, true).await;
    let a = cache::get(&resident, &one, &format!("{repo}/src/a.txt"), 1_000).await.unwrap();
    assert_eq!(a["text"], "a by codex\n", "the reservation holder's copy stays current: {a}");
    assert_eq!(a["current"]["harness"], "codex");

    // Redaction applies before anything is written.
    std::fs::write(format!("{repo}/src/c.txt"), "key SECRET-12345 here\n").unwrap();
    let c = cache::cache_file(&resident, &one, &format!("{repo}/src/c.txt"), "source", true).await.unwrap();
    assert_eq!(c["redacted"], true, "{c}");
    files::flush(&resident, true).await;
    let c = cache::get(&resident, &one, &format!("{repo}/src/c.txt"), 1_000).await.unwrap();
    assert!(!c["text"].as_str().unwrap().contains("SECRET-12345"), "{c}");

    // Collection keeps what retention keeps: with only the current version retained, the old ones go.
    // Collection keeps what retention keeps: with only the current version retained, the old ones go once their
    // superseded heads are withdrawn (each carries its tree inline for its 2 s grace, and the ticker withdraws it).
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let (mut deleted, mut bytes) = (0, 0);
    let mut after = Vec::new();
    while std::time::Instant::now() < deadline {
        let (d, b) = files::collect_with(&resident, 0, Duration::ZERO).await;
        deleted += d;
        bytes += b;
        after = files::history(&resident, &one, "src/Big.java", 50).await.unwrap();
        if after.len() <= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    println!("measured: collection deleted {deleted} nodes, {bytes} bytes");
    assert!(deleted > 0 && bytes > 0);
    assert!(after.len() <= 1, "older versions are gone: {after:?}");
    let now = cache::get(&resident, &one, &file, 100_000).await.unwrap();
    assert!(now["text"].as_str().unwrap().ends_with("// change\n".repeat(10).as_str()), "the current file still reads");
    resident.close().await;
    let _ = resident.fleet().close().await;
}

/// DS-06 (srad/durable-spaces.md section 3.3): a resident restarted on the same home, with nobody else in its
/// group to pull from, comes back with what it held; `AGENTSPACES_DURABLE=0` (`durable: false`) turns that off.
#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_resident_comes_back_with_its_spaces() {
    use agentspaces::space::{Lease, Template};
    use agentspaces::wire::cbor::{Map, Value as Cbor};
    use agentspaces::wire::cbor_map;
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{join, store, Resident, Settings};

    let base = Scratch::new("resident-durable");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "keeper"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let home = base.dir.join("h");
    let start = |durable: bool| {
        let (home, env) = (home.clone(), env.clone());
        async move {
            let joined = join::join(&home, &env, Duration::from_secs(30)).await.unwrap();
            let mut settings = Settings::new(home);
            settings.durable = durable;
            Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap()
        }
    };
    let held = |resident: &Resident| {
        let space = resident.fleet().space("data");
        async move {
            space.read_all(&Template::new("com.acme.Kept#v1"), 10).await.unwrap().iter()
                .filter_map(|v| v.payload().get("topic").and_then(Cbor::as_str).map(str::to_string))
                .collect::<Vec<_>>()
        }
    };

    let first = start(true).await;
    let group = first.fleet().peer().group_id().to_string();
    first.fleet().space("data").write_value("com.acme.Kept#v1", cbor_map! { "topic" => "kept-through-restart" },
                                             Lease::parse("10m").unwrap(), Map::new()).await.unwrap();
    assert!(first.flush_spaces().await >= 1, "the changed space is written");
    assert_eq!(first.flush_spaces().await, 0, "nothing written while nothing changed");
    let file = store::Store::group_dir(&home, &group).unwrap().join(format!("data{}", store::SUFFIX));
    assert!(file.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    first.close().await;
    let _ = first.fleet().close().await;

    let off = start(false).await;
    assert_eq!(off.fleet().peer().group_id(), group, "the same group on the same home");
    assert_eq!(off.restore_spaces().await, 0, "off: nothing restored");
    assert!(held(&off).await.is_empty());
    off.close().await;
    let _ = off.fleet().close().await;

    let again = start(true).await;
    assert_eq!(again.restore_spaces().await, 1);
    assert_eq!(held(&again).await, ["kept-through-restart"]);
    again.close().await;
    let _ = again.fleet().close().await;
}

/// A resident restarted on the same home, with no other member to pull from, still has its file history
/// (harness-file-history §10.5): the ref space is on disk, so it knows its heads at once. And when the heads are
/// gone (the ref space lost, or every head lapsed while it was away), collection deletes nothing, and the resident
/// writes back the heads it last saw live, so every version reads again.
#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_resident_keeps_its_file_history() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{cache, files, join, store, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-history-restart");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "restart"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let home = base.dir.join("h");
    let repo = base.repo();
    let start = || {
        let (home, env, repo) = (home.clone(), env.clone(), repo.clone());
        async move {
            let joined = join::join(&home, &env, Duration::from_secs(30)).await.unwrap();
            let resident = Resident::new(joined.fleet.clone(), joined.group_name, joined.source, Settings::new(home)).unwrap();
            let (session, _) = resident.register(SessionRequest { harness: "claude-code".into(), session_id: "r1".into(),
                cwd: Some(repo.clone()), repo: Some(repo), ..Default::default() }).await.unwrap();
            (resident, session)
        }
    };
    let file = format!("{repo}/notes.md");

    let (first, session) = start().await;
    for text in ["one\n", "two\n"] {
        std::fs::write(&file, text).unwrap();
        cache::cache_file(&first, &session, &file, "edited", true).await.unwrap();
        files::flush(&first, true).await;
    }
    assert!(files::hold_current(&first).await > 0, "the heads and blobs are held, and the heads remembered");
    let group = first.fleet().peer().group_id().to_string();
    first.flush_spaces().await;
    let saved = store::Store::group_dir(&home, &group).unwrap().join(format!("{}{}", files::REF_SPACE, store::SUFFIX));
    assert!(saved.is_file(), "the ref space is on disk");
    first.close().await;
    let _ = first.fleet().close().await;

    // Restarted: the heads come from disk, so the history and every version read at once.
    let (again, session) = start().await;
    again.restore_spaces().await;
    let history = files::history(&again, &session, "notes.md", 10).await.unwrap();
    assert_eq!(history.len(), 2, "both versions: {history:?}");
    let got = cache::get(&again, &session, &file, 1_000).await.unwrap();
    assert_eq!(got["text"], "two\n", "{got}");
    again.close().await;
    let _ = again.fleet().close().await;

    // The ref space lost: no live head. Collection deletes nothing, and the remembered heads come back.
    std::fs::remove_file(&saved).unwrap();
    let (third, session) = start().await;
    third.restore_spaces().await;
    let pdt = third.pdt().await.unwrap();
    let name = files::ref_name(&repo);
    assert!(pdt.map_ref(&name).unwrap().heads().await.unwrap().is_empty(), "no head known");
    assert_eq!(files::collect(&third).await, (0, 0), "nothing collected while a ref shows no head");
    files::hold_current(&third).await;
    let heads = pdt.map_ref(&name).unwrap().heads().await.unwrap();
    assert_eq!(heads.len(), 1, "the remembered head written back: {heads:?}");
    assert_eq!(pdt.map_ref(&name).unwrap().stats().await.heads_rewritten, 1);
    let history = files::history(&third, &session, "notes.md", 10).await.unwrap();
    assert_eq!(history.len(), 2, "both versions again: {history:?}");
    let oldest = history[1]["version"].as_str().unwrap().to_string();
    let first_text = cache::get_version(&third, &session, &file, Some(&oldest), 1_000).await.unwrap();
    assert_eq!(first_text["text"], "one\n", "the first version's blob was kept: {first_text}");
    third.close().await;
    let _ = third.fleet().close().await;
}

/// One `operationId`, two writes at once: one note, the second answer marked a duplicate (the Java
/// OperationLog is synchronized around the write; the adversarial review found the Rust check-then-act).
#[tokio::test(flavor = "multi_thread")]
async fn concurrent_writes_of_one_operation_make_one_note() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{join, notes, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-opid");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "op"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let resident = std::sync::Arc::new(
        Resident::new(joined.fleet.clone(), joined.group_name, joined.source, Settings::new(base.dir.join("h"))).unwrap());
    let (session, _) = resident.register(SessionRequest { harness: "codex".into(), session_id: "s1".into(), ..Default::default() })
        .await.unwrap();
    let put = || notes::Put { title: Some("once".into()), operation_id: Some("op-1".into()), ..Default::default() };
    let (a, b) = tokio::join!(notes::put(&resident, &session, put()), notes::put(&resident, &session, put()));
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a.0.note["id"], b.0.note["id"], "both answer the same note");
    assert!(a.1 != b.1, "exactly one is the duplicate");
    assert_eq!(notes::search(&resident, None, &[], None, 10).await.len(), 1);
    resident.close().await;
    let _ = resident.fleet().close().await;
}

/// D6, D7, D11 through the tools' code: two residents in one group. Session A publishes a task with an input
/// artifact; session B, on the other resident, sees it as another machine's, claims it (a second claim is
/// refused), fetches the input under its directory, reports progress, and completes it with an artifact of
/// its own; A's inbox has the result, and A reads B's artifact, every piece verified. A reservation refuses a
/// second session, and files outside a session's directory are never shared.
#[tokio::test(flavor = "multi_thread")]
async fn two_residents_hand_off_a_task_with_artifacts() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{content, coord, join, Resident, SessionRequest, Settings};

    let base = Scratch::new("resident-tasks");
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let env_a = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "alice"), ("AGENTSPACES_PWS", "off"),
                         ("AGENTSPACES_RESIDENT_LISTEN", &format!("tcp://127.0.0.1:{port}"))]);
    let (home_a, home_b) = (base.dir.join("a"), base.dir.join("b"));
    let a = join::join(&home_a, &env_a, Duration::from_secs(30)).await.unwrap();
    let env_b = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "bob"), ("AGENTSPACES_PWS", "off"),
                         ("ASPACE_GROUP", "agentspaces-harness/alice"), ("ASPACE_SEEDS", &format!("tcp://127.0.0.1:{port}")),
                         ("ASPACE_PROFILE", "dev-local")]);
    let b = join::join(&home_b, &env_b, Duration::from_secs(30)).await.unwrap();
    assert_eq!(a.fleet.peer().group_id(), b.fleet.peer().group_id(), "one group");
    let ra = Resident::new(a.fleet.clone(), a.group_name.clone(), a.source.clone(), Settings::new(home_a)).unwrap();
    let rb = Resident::new(b.fleet.clone(), b.group_name.clone(), b.source.clone(), Settings::new(home_b)).unwrap();
    let (dir_a, dir_b) = (base.dir.join("work-a"), base.dir.join("work-b"));
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    let repo = "git@github.com:acme/app.git";
    let session = |dir: &std::path::Path, id: &str| SessionRequest { harness: "claude-code".into(), session_id: id.into(),
        cwd: Some(dir.to_string_lossy().into_owned()), repo: Some(repo.into()), ..Default::default() };
    let (sa, _) = ra.register(session(&dir_a, "sess-a")).await.unwrap();
    let (sb, _) = rb.register(session(&dir_b, "sess-b")).await.unwrap();
    let (sb2, _) = rb.register(session(&dir_b, "sess-b2")).await.unwrap();

    // A shares an input and hands off the work.
    std::fs::write(dir_a.join("failing.log"), "upload retry: expected 3 attempts, got 1\n".repeat(200)).unwrap();
    let input = content::publish(&ra, &sa, "failing.log", None, None, Some("log".into())).await.unwrap();
    let root_in = input["root"].as_str().unwrap().to_string();
    assert!(content::publish(&ra, &sa, "/etc/hosts", None, None, None).await.is_err(), "nothing outside the directory");
    let task = coord::publish(&ra, &sa, coord::Publish { title: "Fix the upload retry".into(),
        brief: Some("Retries stop after one attempt; see the log.".into()), acceptance: Some("UploadTest passes".into()),
        inputs: vec![root_in.clone()], ..Default::default() }).await.unwrap();
    let id = task["id"].as_str().unwrap().to_string();
    assert_eq!(task["fromThisMachine"], true);

    // B sees it as another machine's task, claims it, and a second claim is refused.
    let started = Instant::now();
    let seen = loop {
        let listed = coord::list(&rb, None, None, Some(repo), 10).await.unwrap();
        if let Some(t) = listed["tasks"].as_array().unwrap().iter().find(|t| t["id"] == id.as_str()) {
            break t.clone();
        }
        assert!(started.elapsed() < Duration::from_secs(20), "the task reaches the other resident");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    eprintln!("measured: a task reached the other resident in {} ms", started.elapsed().as_millis());
    assert_eq!(seen["fromThisMachine"], false);
    assert!(seen["trust"].as_str().unwrap().contains("ask before acting"));
    let claimed = coord::claim(&rb, &sb, None, &id, None).await.unwrap();
    assert_eq!(claimed["claimed"], true);
    assert!(coord::claim(&rb, &sb2, None, &id, None).await.is_err(), "one claimant");

    // B fetches the input, works, and finishes with its own artifact.
    let fetched = content::fetch(&rb, &sb, &root_in, Some("input.log"), false).await.unwrap();
    assert_eq!(std::fs::read_to_string(dir_b.join("input.log")).unwrap(), std::fs::read_to_string(dir_a.join("failing.log")).unwrap());
    assert!(fetched["bytes"].as_u64().unwrap() > 0);
    assert!(content::fetch(&rb, &sb, &root_in, Some("input.log"), false).await.is_err(), "no silent overwrite");
    assert!(content::fetch(&rb, &sb, &root_in, Some("../escape.log"), false).await.is_err(), "nothing saved outside");
    coord::update(&rb, &sb, None, &id, coord::Update { status: "progress".into(), note: Some("found it".into()), percent: Some(50),
        ..Default::default() }).await.unwrap();
    std::fs::write(dir_b.join("fix.diff"), "- attempts = 1\n+ attempts = 3\n").unwrap();
    let out = content::publish(&rb, &sb, "fix.diff", None, Some(id.clone()), Some("diff".into())).await.unwrap();
    let root_out = out["root"].as_str().unwrap().to_string();
    let done = coord::update(&rb, &sb, None, &id, coord::Update { status: "completed".into(), note: Some("retry count fixed".into()),
        artifacts: vec![root_out.clone()], tests: Some("UploadTest 4/4".into()), ..Default::default() }).await.unwrap();
    assert_eq!(done["status"], "completed");
    assert!(coord::update(&rb, &sb, None, &id, coord::Update { status: "progress".into(), ..Default::default() }).await.is_err(),
            "a finished task is no longer held");

    // A's inbox has the result; A reads B's artifact.
    let started = Instant::now();
    let result = loop {
        let inbox = coord::inbox(&ra, &sa, None, true).await.unwrap();
        if let Some(r) = inbox["results"].as_array().unwrap().first() {
            break r.clone();
        }
        assert!(started.elapsed() < Duration::from_secs(20), "the result reaches the publisher");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert_eq!(result["task"], id.as_str());
    assert_eq!(result["status"], "completed");
    assert_eq!(result["artifacts"][0], root_out.as_str());
    assert_eq!(result["attestation"], "AGENT_ATTESTED");
    let open = coord::list(&ra, None, None, Some(repo), 10).await.unwrap();
    assert!(open["tasks"].as_array().unwrap().iter().all(|t| t["id"] != id.as_str()), "the task retired with its result");
    let read = content::read(&ra, &root_out, 100, 0).await.unwrap();
    assert_eq!(read["text"], "- attempts = 1\n+ attempts = 3\n");
    let listed = content::list(&ra, Some(&id), Some("diff"), None, 10).await.unwrap();
    assert_eq!(listed["artifacts"].as_array().unwrap().len(), 1, "the artifact names its task and kind");

    // A reservation refuses a second session, until released.
    let held = coord::reserve(&ra, &sa, "src/upload.rs", Some("retry fix".into()), None).await.unwrap();
    let started = Instant::now();
    loop {
        if coord::reserve(&rb, &sb, &format!("{}/src/upload.rs", dir_a.display()), None, None).await.is_err() {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "the reservation reaches the other resident");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    coord::release(&ra, &sa, held["id"].as_str(), None).await.unwrap();

    // D13: A creates a space for the work; B finds it, and both use it for tasks and notes.
    use agentspaces_harness::resident::{created, notes};
    let made = created::create(&ra, &sa, "team-upload-retry", "The upload retry work", vec![]).await.unwrap();
    assert_eq!(made["created"], true);
    assert_eq!(created::create(&ra, &sa, "team-upload-retry", "again", vec![]).await.unwrap()["created"], false,
               "an existing name answers the existing space");
    assert!(created::create(&ra, &sa, "harness-notes", "shadow", vec![]).await.is_err(), "only team- names");
    let started = Instant::now();
    loop {
        let listed = created::list(&rb).await.unwrap();
        if listed["spaces"].as_array().unwrap().iter().any(|s| s["name"] == "team-upload-retry") {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "the created space reaches the other resident");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let in_team = coord::publish(&rb, &sb, coord::Publish { title: "Add a backoff test".into(), brief: Some("b".into()),
        space: Some("team-upload-retry".into()), ..Default::default() }).await.unwrap();
    assert!(coord::publish(&rb, &sb, coord::Publish { title: "x".into(), space: Some("team-nope".into()),
        ..Default::default() }).await.is_err(), "a space must be created first");
    let (note, _) = notes::put(&rb, &sb, notes::Put { title: Some("Backoff is exponential".into()),
        space: Some("team-upload-retry".into()), ..Default::default() }).await.unwrap();
    let started = Instant::now();
    loop {
        let tasks = coord::list(&ra, Some("team-upload-retry"), None, None, 10).await.unwrap();
        let found = notes::search_in(&ra, "team-upload-retry", None, &[], None, 10).await;
        if tasks["tasks"].as_array().unwrap().iter().any(|t| t["id"] == in_team["id"]) && found.iter().any(|n| n["id"] == note.note["id"]) {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "the created space's task and note reach the other resident");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let default_tasks = coord::list(&ra, None, None, None, 50).await.unwrap();
    assert!(default_tasks["tasks"].as_array().unwrap().iter().all(|t| t["id"] != in_team["id"]), "kept apart from the task space");

    for r in [&ra, &rb] {
        r.close().await;
        let _ = r.fleet().close().await;
    }
}

/// Every prompt is told what the group holds for it: a note that bears on the prompt (ranked by meaning,
/// above the floor), the open tasks, and the habit; an unrelated prompt gets the habit without the note.
#[tokio::test(flavor = "multi_thread")]
async fn each_prompt_is_told_the_notes_that_bear_on_it_and_the_habit() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{context, coord, join, notes, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-nudge");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "nudge"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let resident = Resident::new(joined.fleet.clone(), joined.group_name, joined.source, Settings::new(base.dir.join("h"))).unwrap();
    let repo = "git@github.com:acme/app.git";
    let (session, _) = resident.register(SessionRequest { harness: "claude-code".into(), session_id: "s1".into(),
        cwd: Some(base.repo()), repo: Some(repo.into()), ..Default::default() }).await.unwrap();
    notes::put(&resident, &session, notes::Put { title: Some("UploadTest is flaky in parallel".into()),
        text: Some("It shares a temp directory; run it with forkCount=1.".into()), ..Default::default() }).await.unwrap();
    coord::publish(&resident, &session, coord::Publish { title: "Split UploadTest".into(), brief: Some("b".into()),
        ..Default::default() }).await.unwrap();

    let started = Instant::now();
    let related = context::prompt_nudge(&resident, &session, Some("why does the upload test fail in parallel?")).await;
    eprintln!("measured: the prompt block took {} ms", started.elapsed().as_millis());
    assert!(related.contains("UploadTest is flaky in parallel"), "{related}");
    assert!(related.contains("Work in the open"), "the habit rides on every prompt: {related}");
    // An open task that bears on the prompt is offered to claim, with its id.
    let parallel = coord::publish(&resident, &session, coord::Publish { title: "Make UploadTest pass in parallel".into(),
        brief: Some("UploadTest fails when tests run in parallel; give each run its own temp directory.".into()),
        ..Default::default() }).await.unwrap();
    let offered = context::prompt_nudge(&resident, &session, Some("why does the upload test fail in parallel?")).await;
    assert!(offered.contains("Open tasks that may be this work") && offered.contains(parallel["id"].as_str().unwrap()),
            "{offered}");
    assert!(offered.contains("claim it (task_claim)"), "{offered}");
    let unrelated = context::prompt_nudge(&resident, &session, Some("rename the logging module")).await;
    assert!(!unrelated.contains("UploadTest is flaky"), "an unrelated prompt gets no note: {unrelated}");
    assert!(unrelated.contains("space_put notes"));
    assert!(!unrelated.contains("Open tasks that may be this work"), "{unrelated}");
    resident.close().await;
    let _ = resident.fleet().close().await;
}

/// Review requests (harness-reviews): another harness gets the first refusal for the grace, the requester's
/// own harness waits it out, one agent takes each request, the verdict reaches the requester's inbox, and a
/// request no other harness took is reviewed by its requester after the grace.
#[tokio::test(flavor = "multi_thread")]
async fn harnesses_review_each_others_work_first() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{context, coord, join, reviews, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-reviews");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "review"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let mut settings = Settings::new(base.dir.join("h"));
    let grace = Duration::from_secs(3);
    settings.review_grace = grace;
    let resident = Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap();
    let repo = "git@github.com:acme/app.git";
    let session = |harness: &str, id: &str| SessionRequest { harness: harness.into(), session_id: id.into(),
        cwd: Some(base.repo()), repo: Some(repo.into()), ..Default::default() };
    let (claude, _) = resident.register(session("claude-code", "c1")).await.unwrap();
    let (claude2, _) = resident.register(session("claude-code", "c2")).await.unwrap();
    let (codex, _) = resident.register(session("codex", "x1")).await.unwrap();

    let asked = reviews::request(&resident, &claude, reviews::Request { title: "Retry uploads three times".into(),
        brief: "UploadClient.retry now tries three times; run UploadTest.".into(),
        criteria: Some("three attempts, backoff doubles".into()), commits: vec!["abc123".into()], ..Default::default() })
        .await.unwrap();
    let id = asked["id"].as_str().unwrap().to_string();
    assert_eq!(asked["yours"], true);
    assert!(asked["claimable"].as_str().unwrap().starts_with("after"), "{asked}");

    // Within the grace: the requester and its harness wait; the other harness is offered it and may take it.
    let same = reviews::claim(&resident, &claude2, &id).await.unwrap_err();
    assert!(same.message.contains("another harness"), "{}", same.message);
    assert!(reviews::claim(&resident, &claude, &id).await.is_err(), "the requester waits too");
    assert!(reviews::claimable(&resident, &claude2).await.is_empty());
    let offered = context::prompt_nudge(&resident, &codex, Some("anything")).await;
    assert!(offered.contains("Review requests you may take") && offered.contains(&id), "{offered}");
    let listed = reviews::list(&resident, &codex, Some(repo)).await.unwrap();
    assert_eq!(listed["requests"][0]["claimable"], "now");
    assert_eq!(listed["requests"][0]["requestedBy"], "claude-code");
    let taken = reviews::claim(&resident, &codex, &id).await.unwrap();
    assert_eq!(taken["claimed"], true);
    assert!(taken.get("selfReview").is_none());

    // One reviewer; only the holder gives the verdict, and only a known one.
    assert!(reviews::complete(&resident, &claude2, &id, "approve", "ok", vec![]).await.is_err(), "not its review");
    assert!(reviews::complete(&resident, &codex, &id, "lgtm", "ok", vec![]).await.is_err(), "verdicts are fixed");
    let done = reviews::complete(&resident, &codex, &id, "changes", "Backoff does not double; see retry().", vec![])
        .await.unwrap();
    assert_eq!(done["verdict"], "changes");
    let inbox = coord::inbox(&resident, &claude, None, false).await.unwrap();
    let verdict = &inbox["reviews"][0];
    assert_eq!(verdict["task"], id.as_str());
    assert_eq!(verdict["review"], "changes");
    assert_eq!(verdict["new"], true);
    assert!(context::prompt_nudge(&resident, &claude, None).await.contains("1 new review verdict(s)"));
    // Reading the inbox marks the verdict seen, on disk too: it stays in the space, and prompts stop mentioning it.
    let read = coord::inbox(&resident, &claude, None, true).await.unwrap();
    assert_eq!(read["reviews"][0]["new"], true, "the read that shows it still calls it new");
    let again = coord::inbox(&resident, &claude, None, false).await.unwrap();
    assert_eq!(again["reviews"][0]["new"], false);
    assert!(!context::prompt_nudge(&resident, &claude, None).await.contains("review verdict"));
    let seen = std::fs::read_to_string(base.dir.join("h/seen.json")).unwrap();
    assert!(seen.contains(verdict["id"].as_str().unwrap()), "{seen}");
    // A changes verdict stays open on every prompt, seen or not, until the requester asks for a review again.
    let open = context::prompt_nudge(&resident, &claude, None).await;
    assert!(open.contains("asked for changes") && open.contains(&id), "{open}");
    // The Stop gate holds the requester back once for that verdict.
    let held = reviews::stop_reason(&resident, &claude).await.expect("held back for the changes");
    assert!(held.contains("review_request the fix") && held.contains(&id), "{held}");
    assert!(reviews::stop_reason(&resident, &claude).await.is_none(), "once per verdict");
    assert!(reviews::stop_reason(&resident, &codex).await.is_none(), "only the requester");
    assert!(reviews::list(&resident, &codex, None).await.unwrap()["requests"].as_array().unwrap().is_empty(),
            "a finished review leaves the list");

    // A request no other harness takes: after the grace its requester reviews it, as a self-review.
    let second = reviews::request(&resident, &claude, reviews::Request { title: "Rename the logger".into(),
        brief: "Renamed Log to AuditLog.".into(), ..Default::default() }).await.unwrap();
    let second = second["id"].as_str().unwrap().to_string();
    assert!(!context::prompt_nudge(&resident, &claude, None).await.contains("asked for changes"), "asked again");
    let started = Instant::now();
    tokio::time::sleep(grace).await;
    let own = context::prompt_nudge(&resident, &claude, None).await;
    assert!(own.contains("review it yourself") && own.contains(&second), "{own}");
    let mine = reviews::claim(&resident, &claude, &second).await.unwrap();
    eprintln!("measured: a self-review was claimed {} ms after the request", started.elapsed().as_millis());
    assert_eq!(mine["selfReview"], true);
    reviews::complete(&resident, &claude, &second, "approve", "Renamed everywhere; tests pass.", vec![]).await.unwrap();
    resident.close().await;
    let _ = resident.fleet().close().await;
}

/// The open data space: a session shares a note there, another client's record of its own type is read back
/// as JSON with its writer, a tag narrows it, a large value comes back cut, and an unknown space is refused.
#[tokio::test(flavor = "multi_thread")]
async fn the_data_space_is_shared_with_every_client() {
    use agentspaces::space::Lease;
    use agentspaces::wire::cbor::{Map, Value as Cbor};
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{created, data, join, notes, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-data");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "data"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let resident = Resident::new(joined.fleet.clone(), joined.group_name, joined.source, Settings::new(base.dir.join("h"))).unwrap();
    let (session, _) = resident.register(SessionRequest { harness: "codex".into(), session_id: "x1".into(),
        cwd: Some(base.repo()), ..Default::default() }).await.unwrap();

    // A session shares a note in the data space; the default notes space does not have it.
    let space = created::resolve(&resident, Some("data"), "harness-notes").await.unwrap();
    assert_eq!(space, "data");
    assert!(created::resolve(&resident, Some("results"), "harness-notes").await.is_err(), "only data and team-* spaces");
    notes::put(&resident, &session, notes::Put { title: Some("Q3 order counts".into()),
        text: Some("{\"north\": 120, \"south\": 87}".into()), space: Some(space), ..Default::default() }).await.unwrap();
    let shared = data::read(&resident, "aspace:harness/Note@1", &[], 10).await.unwrap();
    assert_eq!(shared["entries"][0]["value"]["title"], "Q3 order counts", "{shared}");
    assert_eq!(shared["entries"][0]["by"], "harness-codex-x1");
    assert!(notes::search(&resident, None, &[], None, 10).await.iter().all(|n| n["title"] != "Q3 order counts"));
    // A note shared in the data space is withdrawn as one in the notes space is.
    let id = shared["entries"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(notes::withdraw(&resident, &id).await.unwrap()["withdrawn"], true);
    assert!(data::read(&resident, "aspace:harness/Note@1", &[], 10).await.unwrap()["entries"].as_array().unwrap().is_empty());

    // Another client writes a record of its own type, as the Groovy console's recipes do.
    let console = resident.fleet().space("data");
    let map = |pairs: Vec<(&str, Cbor)>| {
        let mut m = Map::new();
        for (k, v) in pairs {
            m.insert(Cbor::Text(k.into()), v);
        }
        m
    };
    let row = |region: &str, n: i128| Cbor::Map(map(vec![("region", Cbor::Text(region.into())), ("orders", Cbor::Int(n))]));
    let tagged = |run: &str| map(vec![("run", Cbor::Text(run.into()))]);
    let schema = "com.acme.OrderCount#v1";
    console.write_value(schema, row("north", 120), Lease::from_millis(600_000).unwrap(), tagged("r1")).await.unwrap();
    console.write_value(schema, row("south", 87), Lease::from_millis(600_000).unwrap(), tagged("r2")).await.unwrap();
    let rows = data::read(&resident, schema, &[], 10).await.unwrap();
    assert_eq!(rows["entries"].as_array().unwrap().len(), 2, "{rows}");
    assert_eq!(rows["entries"][0]["value"]["region"], "south", "newest first");
    assert_eq!(rows["entries"][0]["tags"]["run"], "r2");
    let one = data::read(&resident, schema, &[("run".into(), "r1".into())], 10).await.unwrap();
    assert_eq!(one["entries"].as_array().unwrap().len(), 1);
    assert_eq!(one["entries"][0]["value"]["orders"], 120);

    // A large value comes back cut; a missing schema is refused.
    let big = Cbor::Map(map(vec![("blob", Cbor::Text("x".repeat(20_000)))]));
    console.write_value("com.acme.Blob#v1", big, Lease::from_millis(600_000).unwrap(), Map::new()).await.unwrap();
    let cut = data::read(&resident, "com.acme.Blob#v1", &[], 1).await.unwrap();
    assert_eq!(cut["entries"][0]["truncated"], true);
    assert_eq!(cut["entries"][0]["value"].as_str().unwrap().chars().count(), data::VALUE_MAX_CHARS);
    assert!(data::read(&resident, " ", &[], 1).await.is_err());
    resident.close().await;
    let _ = resident.fleet().close().await;
}

/// An MCP call speaks for the session whose harness launched its bridge, even beside a busier session in the
/// same directory; else for the latest session in its project, through a link too; and never for another
/// session when nothing tells them apart (a live run credited a busy session elsewhere on the machine).
#[tokio::test(flavor = "multi_thread")]
async fn an_mcp_call_is_attributed_to_the_session_that_launched_it() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{join, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-attribute");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "attr"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let resident = Resident::new(joined.fleet.clone(), joined.group_name, joined.source, Settings::new(base.dir.join("h"))).unwrap();
    let (a, b) = (base.dir.join("proj-a"), base.dir.join("proj-b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let link = base.dir.join("link-b");
    std::os::unix::fs::symlink(&b, &link).unwrap();
    let dir = |p: &std::path::Path| p.to_string_lossy().into_owned();
    let session = |id: &str, cwd: &std::path::Path, pids: Vec<u32>| SessionRequest { harness: "claude-code".into(),
        session_id: id.into(), cwd: Some(dir(cwd)), pids, ..Default::default() };
    resident.register(session("quiet", &a, vec![4101, 4100])).await.unwrap();
    resident.register(session("elsewhere", &b, vec![4200])).await.unwrap();
    resident.register(session("busy", &a, vec![4300])).await.unwrap();
    let who = |project: Option<String>, client: Option<&'static str>| {
        let resident = &resident;
        async move { resident.attribute(None, Some("claude-code"), project.as_deref(), client).await.unwrap().session_id }
    };

    // A call heartbeats the session it is attributed to, so the plain project match goes first.
    assert_eq!(who(Some(dir(&a)), Some("9999")).await, "busy", "unknown process: the latest in the project");
    assert_eq!(who(Some(dir(&a)), Some("4101")).await, "quiet", "the launching harness wins over the busier session");
    assert_eq!(who(None, Some("4200")).await, "elsewhere", "no project needed");
    assert_eq!(who(Some(dir(&link)), None).await, "elsewhere", "a project named through a link");
    let unknown = who(None, None).await;
    assert!(unknown.starts_with("implicit-claude-code"), "several sessions, nothing to tell them apart: {unknown}");
    let codex = resident.attribute(None, Some("codex"), None, None).await.unwrap().session_id;
    assert!(codex.starts_with("implicit-codex"), "{codex}");
    resident.register(SessionRequest { harness: "codex".into(), session_id: "only".into(), cwd: Some(dir(&b)),
        ..Default::default() }).await.unwrap();
    // The implicit codex session counts as one too, so a lone real session is told apart only by its project.
    assert_eq!(resident.attribute(None, Some("codex"), Some(&dir(&b)), None).await.unwrap().session_id, "only");
    resident.close().await;
    let _ = resident.fleet().close().await;
}

/// The hooks' own writes (D7) and the file context: an edit reserves the file for its session and warns
/// another; a note about the file is offered before the edit; each session keeps one checkpoint, which it gets
/// back on resume and others in the repository see; a decision note lasts 180 days; and the usage report
/// tells what the hooks wrote from what the model chose to.
#[tokio::test(flavor = "multi_thread")]
async fn hooks_reserve_edited_files_offer_their_notes_and_keep_one_checkpoint() {
    use agentspaces::space::Template;
    use agentspaces_harness::Env;
    use agentspaces_harness::records::{Checkpoint, Reservation};
    use agentspaces_harness::resident::{checkpoint, context, coord, join, notes, usage, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-hooks");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "hooks"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let resident = Resident::new(joined.fleet.clone(), joined.group_name, joined.source, Settings::new(base.dir.join("h"))).unwrap();
    let work = base.dir.join("work");
    std::fs::create_dir_all(work.join(".git")).unwrap();
    std::fs::create_dir_all(work.join("src")).unwrap();
    let repo = work.to_string_lossy().into_owned(); // a repository with no origin is named by its path
    let register = |id: &str| SessionRequest { harness: "claude-code".into(), session_id: id.into(),
        cwd: Some(repo.clone()), repo: Some(repo.clone()), ..Default::default() };
    let (a, _) = resident.register(register("sess-a")).await.unwrap();
    let (b, _) = resident.register(register("sess-b")).await.unwrap();

    // A note about the file, and a decision that lasts.
    let (note, _) = notes::put(&resident, &a, notes::Put { title: Some("Upload retries are capped at 3".into()),
        path: Some("src/upload.rs".into()), tags: vec!["decision".into()], ..Default::default() }).await.unwrap();
    let id = note.note["id"].as_str().unwrap().to_string();
    let lasting = resident.fleet().space("harness-notes").get(&agentspaces::space::EntryId::new(&id)).await.unwrap().unwrap();
    let days = (lasting.expires_at_millis() - agentspaces_harness::resident::support::now_millis()) / 86_400_000;
    assert!((178..=180).contains(&days), "a decision lasts about 180 days: {days}");

    // A edits the file: it is reserved automatically, once; B editing it is warned; both see the note.
    let path = format!("{repo}/src/upload.rs");
    assert!(coord::auto_reserve(&resident, &a, &path).await.is_none());
    assert!(coord::auto_reserve(&resident, &a, &path).await.is_none(), "already held: no second reservation");
    let held = resident.fleet().space("harness-reservations")
        .read_all_typed::<Reservation>(&Template::of::<Reservation>(), 50).await.unwrap();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].view().tag(coord::AUTO), Some("1"));
    let warned = coord::auto_reserve(&resident, &b, &path).await.expect("B is warned");
    assert!(warned.contains("sess-a"), "{warned}");
    let offered = coord::file_notes(&resident, &b, &path, 3).await;
    assert!(offered.iter().any(|n| n.contains("Upload retries are capped at 3")), "{offered:?}");

    // Checkpoints: one per session, replaced; own on resume, others' for the repository.
    let w = resident.note_work("sess-a", Some("Capped retries; tests pass.".into()), std::slice::from_ref(&path)).await;
    checkpoint::write(&resident, &a, &w).await.unwrap().expect("written");
    let w = resident.note_work("sess-a", Some("Also documented the cap.".into()), &[]).await;
    checkpoint::write(&resident, &a, &w).await.unwrap().expect("written again");
    let all = resident.fleet().space("harness-checkpoints")
        .read_all_typed::<Checkpoint>(&Template::of::<Checkpoint>(), 50).await.unwrap();
    assert_eq!(all.len(), 1, "the second replaced the first");
    assert_eq!(all[0].value().summary.as_deref(), Some("Also documented the cap."));
    assert_eq!(all[0].value().files, std::slice::from_ref(&path));
    let (own, others) = checkpoint::context_lines(&resident, Some("sess-a"), Some(&repo), 3).await;
    assert!(own.unwrap().contains("Also documented the cap."));
    assert!(others.is_empty());
    let (_, others) = checkpoint::context_lines(&resident, Some("sess-b"), Some(&repo), 3).await;
    assert!(others[0].contains("Also documented the cap."), "{others:?}");
    let opening = context::context_for(&resident, &context::Request { session_id: Some("sess-b".into()), agent: None,
        cwd: Some(repo.clone()), repo: Some(repo.clone()) }).await;
    assert!(opening.contains("Latest checkpoints of other sessions in this repository"), "{opening}");

    // The Stop gate: A edited a file and left nothing since, so its stop is held back once; a second stop
    // with no new edit passes; a note clears it; a new edit after the note holds the next stop again.
    let reason = resident.stop_gate("sess-a").await.expect("held back once");
    assert!(reason.contains("space_put") && reason.contains("upload.rs"), "{reason}");
    assert!(reason.contains("agentspaces note put --session sess-a"), "a session without the tools can still comply: {reason}");
    assert!(resident.stop_gate("sess-a").await.is_none(), "once per batch of edits");
    notes::put(&resident, &a, notes::Put { title: Some("Retry cap documented".into()), ..Default::default() }).await.unwrap();
    resident.note_work("sess-a", None, std::slice::from_ref(&path)).await;
    assert!(resident.stop_gate("sess-a").await.is_some(), "a new edit after the note holds the next stop");
    assert!(resident.stop_gate("sess-b").await.is_none(), "a session that edited nothing is never held");

    // The first edit of a session holding no task is asked, once, to work through one; a held task is named
    // at the stop, and a progress report clears the gate.
    assert!(resident.task_nudge("sess-b").await, "asked once");
    assert!(!resident.task_nudge("sess-b").await, "only once");
    let t = coord::publish(&resident, &b, coord::Publish { title: "Cap the retries".into(), brief: Some("b".into()),
        ..Default::default() }).await.unwrap();
    let tid = t["id"].as_str().unwrap().to_string();
    coord::claim(&resident, &b, None, &tid, None).await.unwrap();
    resident.note_work("sess-b", None, std::slice::from_ref(&path)).await;
    let held = resident.stop_gate("sess-b").await.expect("edited since its last report");
    assert!(held.contains(&tid) && held.contains("task_update"), "{held}");
    resident.note_work("sess-b", None, std::slice::from_ref(&path)).await;
    coord::update(&resident, &b, None, &tid, coord::Update { status: "progress".into(), note: Some("half".into()),
        ..Default::default() }).await.unwrap();
    assert!(resident.stop_gate("sess-b").await.is_none(), "a progress report counts as sharing");

    // Usage: the note is the model's; the reservation (auto), the checkpoint, and presence are the hooks'.
    let report = usage::report(&resident, 1).await;
    let a_row = report["agents"].as_array().unwrap().iter().find(|r| r["agent"] == a.agent.as_str())
        .unwrap_or_else(|| panic!("{report}"));
    assert_eq!(a_row["records"]["Note"]["byModel"], 2, "{a_row}"); // the decision, and the note that cleared the gate
    assert_eq!(a_row["records"]["Reservation"]["byHooks"], 1, "{a_row}");
    assert_eq!(a_row["records"]["Checkpoint"]["byHooks"], 1, "{a_row}");
    resident.close().await;
    let _ = resident.fleet().close().await;
}

/// `note withdraw`: a note written on this machine is withdrawn as the agent that wrote it, by its running
/// session or, after the session ended, by an agent bound again under its name, and the other members drop
/// it too; a note from another machine is refused. Also: a withdrawn note is no longer read by `get`.
#[tokio::test(flavor = "multi_thread")]
async fn a_note_written_here_is_withdrawn_everywhere_and_another_machines_is_refused() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{join, notes, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-withdraw");
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let env_a = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "wa"), ("AGENTSPACES_PWS", "off"),
                         ("AGENTSPACES_RESIDENT_LISTEN", &format!("tcp://127.0.0.1:{port}"))]);
    let a = join::join(&base.dir.join("a"), &env_a, Duration::from_secs(30)).await.unwrap();
    let env_b = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "wb"), ("AGENTSPACES_PWS", "off"),
                         ("ASPACE_GROUP", "agentspaces-harness/wa"), ("ASPACE_SEEDS", &format!("tcp://127.0.0.1:{port}")),
                         ("ASPACE_PROFILE", "dev-local")]);
    let b = join::join(&base.dir.join("b"), &env_b, Duration::from_secs(30)).await.unwrap();
    let ra = Resident::new(a.fleet.clone(), a.group_name.clone(), a.source.clone(), Settings::new(base.dir.join("a"))).unwrap();
    let rb = Resident::new(b.fleet.clone(), b.group_name.clone(), b.source.clone(), Settings::new(base.dir.join("b"))).unwrap();
    let request = |id: &str| SessionRequest { harness: "claude-code".into(), session_id: id.into(), ..Default::default() };
    let (sa, _) = ra.register(request("gone-soon")).await.unwrap();
    let (sb, _) = rb.register(request("on-b")).await.unwrap();
    let (n, _) = notes::put(&ra, &sa, notes::Put { title: Some("test note to withdraw".into()), ..Default::default() }).await.unwrap();
    let id = n.note["id"].as_str().unwrap().to_string();
    let (other, _) = notes::put(&rb, &sb, notes::Put { title: Some("B's note".into()), ..Default::default() }).await.unwrap();
    let other_id = other.note["id"].as_str().unwrap().to_string();
    wait_note(&rb, &id, true).await;
    wait_note(&ra, &other_id, true).await;

    // While its session runs, its agent withdraws the note, and the other members drop it too.
    let out = notes::withdraw(&ra, &id).await.unwrap();
    assert_eq!(out["withdrawn"], true);
    wait_note(&ra, &id, false).await;
    let started = Instant::now();
    wait_note(&rb, &id, false).await;
    eprintln!("measured: a withdrawn note left the other resident {} ms after", started.elapsed().as_millis());

    // Once its session has ended, an agent bound again under the same name withdraws it, everywhere.
    let (late, _) = notes::put(&ra, &sa, notes::Put { title: Some("outlives its session".into()), ..Default::default() }).await.unwrap();
    let late_id = late.note["id"].as_str().unwrap().to_string();
    wait_note(&rb, &late_id, true).await;
    ra.end("gone-soon").await;
    assert_eq!(notes::withdraw(&ra, &late_id).await.unwrap()["withdrawn"], true);
    wait_note(&ra, &late_id, false).await;
    wait_note(&rb, &late_id, false).await;

    let refused = notes::withdraw(&ra, &other_id).await.unwrap_err();
    assert!(refused.message.contains("another machine"), "{}", refused.message);
    assert!(notes::get(&ra, &other_id).await.is_some(), "B's note stays");
    for r in [&ra, &rb] {
        r.close().await;
        let _ = r.fleet().close().await;
    }
}

/// Waits until `note` is (or is no longer) readable on `r`, within 20 s.
async fn wait_note(r: &agentspaces_harness::resident::Resident, note: &str, present: bool) {
    let started = Instant::now();
    while agentspaces_harness::resident::notes::get(r, note).await.is_some() != present {
        assert!(started.elapsed() < Duration::from_secs(20), "note {note} present={present} in time");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Ambiguous GUI/shared-process attribution is explicit, not a mutation credited to the last heartbeat.
#[tokio::test(flavor = "multi_thread")]
async fn antigravity_attribution_is_unique_or_bridge_scoped_and_context_is_deduplicated() {
    use agentspaces_harness::{Env,resident::{join,Resident,SessionRequest,Settings}};
    let base=Scratch::new("antigravity-attribution");
    let env=Env::of([("HOME",base.dir.to_str().unwrap()),("USER","ag"),("AGENTSPACES_PWS","off"),("AGENTSPACES_RESIDENT_LISTEN","tcp://127.0.0.1:0")]);
    let joined=join::join(&base.dir.join("h"),&env,Duration::from_secs(30)).await.unwrap();
    let resident=Resident::new(joined.fleet.clone(),joined.group_name,joined.source,Settings::new(base.dir.join("h"))).unwrap();
    let repo=base.repo();
    for (id,pids) in [("antigravity-one",vec![101,100]),("antigravity-two",vec![102,100])] {
        resident.register(SessionRequest {harness:"antigravity".into(),session_id:id.into(),cwd:Some(repo.clone()),pids,..Default::default()}).await.unwrap();
    }
    assert_eq!(resident.attribute(None,Some("antigravity"),Some(&repo),Some("101")).await.unwrap().session_id,"antigravity-one");
    let shared=resident.attribute(None,Some("antigravity"),Some(&repo),Some("100")).await.unwrap();
    assert!(shared.session_id.starts_with("implicit-antigravity-100-"));
    let unknown=resident.attribute(None,Some("antigravity"),Some(&repo),None).await.unwrap();
    assert!(unknown.session_id.starts_with("implicit-antigravity-"));
    assert_eq!(resident.attribute(None,Some("antigravity"),Some(&repo),Some("100")).await.unwrap().session_id,shared.session_id);
    assert!(resident.context_changed("antigravity-one","same fleet context",false).await);
    assert!(!resident.context_changed("antigravity-one","same fleet context",false).await);
    assert!(resident.context_changed("antigravity-one","new note",false).await);
    assert!(resident.context_changed("antigravity-one","new note",true).await);
    assert!(resident.context_changed("antigravity-two","new note",false).await);
    resident.close().await;let _=resident.fleet().close().await;
}

#[test]
fn antigravity_hooks_use_the_real_resident_without_fabricating_turns() {
    let s=Scratch::new("antigravity-real-hooks");
    let resident=s.command(&["resident"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    s.wait_for_socket(Duration::from_secs(30));
    let repo=s.repo();
    s.hook("claude-code","SessionStart",json!({"session_id":"claude-neighbor","cwd":repo}));
    let p=json!({"conversationId":"real-conversation","cwd":repo});
    let output=s.hook("antigravity","SessionStart",p.clone());
    let context:Value=serde_json::from_str(&output).unwrap();
    let text=context["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap();
    assert!(text.contains("claude-code session claude-neighbor"),"{text}");
    assert!(text.contains("antigravity"));
    assert_eq!(s.hook("antigravity","PreInvocation",p.clone()),"{}");
    // A turn's first model call carries the prompt (observed agy 1.5.30): the group's digest for it comes back.
    let mut turn=p.clone();turn["invocationNum"]=json!(0);turn["lastUserInput"]=json!("refactor the parser");
    let digest:Value=serde_json::from_str(&s.hook("antigravity","PreInvocation",turn.clone())).unwrap();
    assert!(digest["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap().contains("your group's shared spaces"),"{digest}");
    turn["invocationNum"]=json!(1);assert_eq!(s.hook("antigravity","PreInvocation",turn),"{}");
    let mut edit=p.clone();edit["toolCall"]=json!({"id":"e1","name":"edit_file","args":{"Path":format!("{repo}/src/file.rs"),"Target":"old","Replacement":"private new"}});
    let result:Value=serde_json::from_str(&s.hook("antigravity","PreToolUse",edit)).unwrap();assert_eq!(result["decision"],"allow");
    let mut cancelled=p.clone();cancelled["fullyIdle"]=json!(true);cancelled["continuationActive"]=json!(false);cancelled["terminationReason"]=json!("USER_CANCELED");
    assert_eq!(s.hook("antigravity","Stop",cancelled),r#"{"decision":"stop"}"#);
    let mut end=p.clone();end["fullyIdle"]=json!(true);end["continuationActive"]=json!(false);end["terminationReason"]=json!("NO_TOOL_CALL");
    let held:Value=serde_json::from_str(&s.hook("antigravity","Stop",end.clone())).unwrap();assert_eq!(held["decision"],"continue");
    end["continuationActive"]=json!(true);assert_eq!(s.hook("antigravity","Stop",end),r#"{"decision":"stop"}"#);
    let after:Value=serde_json::from_str(&s.hook("antigravity","SessionStart",p)).unwrap();
    assert!(after["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap().contains("checkpoint"));
    let (_,work)=s.run(&["live","activity","--kind","turn"],"");assert!(!work.contains("private new"));
    stop(resident);
}

/// Grok's model reads context through MCP; reading it never acknowledges someone else's result.
#[tokio::test(flavor="multi_thread")]
async fn grok_context_tasks_artifacts_reviews_and_attribution_share_the_resident() {
    use agentspaces_harness::{Env,resident::{join,mcp,coord,Resident,SessionRequest,Settings}};
    async fn call(r:&Resident,c:&mcp::Caller,name:&str,args:Value)->Value {
        let answer=mcp::handle(r,c,&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}})).await.unwrap();
        assert_ne!(answer["result"]["isError"],true,"{answer}");assert!(answer.get("error").is_none(),"{answer}");
        serde_json::from_str(answer["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }
    let base=Scratch::new("grok-context");let repo=base.repo();
    let env=Env::of([("HOME",base.dir.to_str().unwrap()),("USER","grok"),("AGENTSPACES_PWS","off"),("AGENTSPACES_RESIDENT_LISTEN","tcp://127.0.0.1:0")]);
    let joined=join::join(&base.dir.join("h"),&env,Duration::from_secs(30)).await.unwrap();
    let r=Resident::new(joined.fleet.clone(),joined.group_name,joined.source,Settings::new(base.dir.join("h"))).unwrap();
    let mut grok=None;
    for (h,id,pids) in [("grok","grok-one",vec![101,100]),("codex","codex-one",vec![201]),("claude-code","claude-one",vec![301])] {
        let (s,_)=r.register(SessionRequest{harness:h.into(),session_id:id.into(),cwd:Some(repo.clone()),pids,..Default::default()}).await.unwrap();if h=="grok"{grok=Some(s);}
    }
    let caller=|h:&str,pid:&str|mcp::Caller{harness:Some(h.into()),project:Some(repo.clone()),client:Some(pid.into()),..Default::default()};
    let g=caller("grok","101");let c=caller("codex","201");let claude=caller("claude-code","301");let grok=grok.unwrap();
    let context=call(&r,&g,"session_context",json!({})).await;
    assert_eq!(context["session"],"grok-one");assert_eq!(context["capabilities"]["completionReminder"],"native-hook-dependent");assert!(context["context"].as_str().unwrap().contains("codex-one"));
    let task=call(&r,&g,"task_publish",json!({"title":"Grok native integration","brief":"Verify shared tasks"})).await;let id=task["id"].as_str().unwrap();
    call(&r,&c,"task_claim",json!({"id":id})).await;
    call(&r,&c,"task_update",json!({"id":id,"status":"completed","note":"Verified"})).await;
    let asked=call(&r,&g,"review_request",json!({"title":"Grok native work","brief":"Review shared behavior","task":id})).await;let review=asked["id"].as_str().unwrap();
    call(&r,&claude,"review_claim",json!({"id":review})).await;
    call(&r,&claude,"review_complete",json!({"id":review,"verdict":"approve","summary":"Behavior checked"})).await;
    let before=coord::inbox(&r,&grok,None,false).await.unwrap();
    for _ in 0..2 {let context=call(&r,&g,"session_context",json!({})).await;assert!(context["coordination"].as_str().unwrap().contains("new"));assert!(context["context"].as_str().unwrap().chars().count()<=12_000);}
    let after=coord::inbox(&r,&grok,None,false).await.unwrap();assert_eq!(before,after,"context must not acknowledge results/verdicts");
    assert!(after["results"].as_array().unwrap().iter().any(|r|r["new"]==true));assert!(after["reviews"].as_array().unwrap().iter().any(|r|r["new"]==true));
    std::fs::write(base.dir.join("repo/evidence.txt"),"native-grok-artifact").unwrap();
    let artifact=call(&r,&g,"publish_content",json!({"path":"evidence.txt","kind":"data","task":id})).await;
    let root=artifact["root"].as_str().unwrap();let read=call(&r,&claude,"read_content",json!({"root":root})).await;assert!(read.to_string().contains("native-grok-artifact"));
    r.register(SessionRequest{harness:"grok".into(),session_id:"grok-two".into(),cwd:Some(repo.clone()),pids:vec![102,100],..Default::default()}).await.unwrap();
    let ambiguous=call(&r,&caller("grok","100"),"session_context",json!({})).await;assert_eq!(ambiguous["attribution"],"bridge-scoped");assert!(ambiguous["session"].as_str().unwrap().starts_with("implicit-grok-100-"));
    assert_eq!(call(&r,&g,"session_context",json!({})).await["session"],"grok-one");
    assert_eq!(call(&r,&caller("grok","9999"),"session_context",json!({})).await["attribution"],"bridge-scoped");
    let reverse=call(&r,&c,"publish_content",json!({"path":"evidence.txt","kind":"data"})).await;
    assert!(call(&r,&g,"read_content",json!({"root":reverse["root"]})).await.to_string().contains("native-grok-artifact"));
    r.close().await;let _=r.fleet().close().await;
}

#[test]
fn grok_native_hooks_snapshot_edit_outcomes_gate_the_stop_and_retire() {
    let s=Scratch::new("grok-real-hooks");let resident=s.command(&["resident"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();s.wait_for_socket(Duration::from_secs(30));
    let repo=s.repo();let p=json!({"sessionId":"native-one","cwd":repo,"workspaceRoot":repo});
    assert_eq!(s.hook("grok","SessionStart",p.clone()),"");
    // search_replace is Grok's edit tool (observed, grok 2.0.15). The model reads the PreToolUse context.
    let mut edit=p.clone();edit["toolName"]=json!("search_replace");edit["toolInput"]=json!({"file_path":"src/native.rs","old_string":"old","new_string":"private replacement"});
    let before:Value=serde_json::from_str(&s.hook("grok","PreToolUse",edit.clone())).unwrap();
    assert_eq!(before["decision"],"allow");
    assert!(before["hookSpecificOutput"]["additionalContext"].as_str().unwrap().contains("task_list"),"{before}");
    assert_eq!(s.hook("grok","PostToolUseFailure",edit.clone()),"");
    let (_,activity)=s.run(&["live","activity"],"");assert!(activity.contains("failed (Grok)"),"{activity}");assert!(!activity.contains("private replacement"));
    // A denied edit reserves nothing: another session can still reserve that file.
    let mut denied=p.clone();denied["toolName"]=json!("write");denied["toolInput"]=json!({"file_path":"src/denied.rs","content":"x"});
    assert_eq!(s.hook("grok","PermissionDenied",denied),"");
    s.hook("claude-code","SessionStart",json!({"session_id":"claude-peer","cwd":repo}));
    let reserve=json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"reserve","arguments":{"path":"src/denied.rs"}}});
    let (_,held)=s.run(&["mcp","--harness","claude-code","--project",&repo],&format!("{reserve}\n"));assert!(!held.contains("reserved by"),"{held}");
    assert_eq!(s.hook("grok","PreCompact",p.clone()),"");
    let request=json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"session_context","arguments":{}}});
    let (_,output)=s.run(&["mcp","--harness","grok","--project",&repo],&format!("{request}\n"));assert!(output.contains("checkpoint"),"{output}");
    // The first Stop after edits with nothing left for the group is held once, as Claude Code's is.
    let mut turn=p.clone();turn["reason"]=json!("end_turn");turn["stopHookActive"]=json!(false);
    let held:Value=serde_json::from_str(&s.hook("grok","Stop",turn.clone())).unwrap();assert_eq!(held["decision"],"block","{held}");
    turn["stopHookActive"]=json!(true);assert_eq!(s.hook("grok","Stop",turn),"");
    let mut ended=p.clone();ended["reason"]=json!("end_turn");ended["lastAssistantMessage"]=json!("A genuine final message");assert_eq!(s.hook("grok","Stop",ended),"");
    let (_,turns)=s.run(&["live","activity","--kind","turn"],"");assert!(turns.contains("A genuine final message"));
    let mut cmd=s.command(&["hook","grok","PostToolUse"]);cmd.env("AGENTSPACES_LIVE","0").stdin(Stdio::piped()).stdout(Stdio::piped());let mut child=cmd.spawn().unwrap();child.stdin.take().unwrap().write_all(edit.to_string().as_bytes()).unwrap();assert!(child.wait_with_output().unwrap().status.success());
    let (_,activity)=s.run(&["live","activity"],"");assert!(!activity.contains("completed (Grok)"));
    assert_eq!(s.hook("grok","SessionEnd",p.clone()),"");
    // Grok's session-end Stop arrives beside SessionEnd; it must not register the ended session again.
    let mut closing=p.clone();closing["reason"]=json!("shutdown");assert_eq!(s.hook("grok","Stop",closing),"");
    let (_,status)=s.run(&["status","--json"],"");assert!(!status.contains("grok-native-one"),"{status}");
    stop(resident);
}

/// The data cache (D14): files the hooks see read and edited land in `data` with their text; `cache_get` answers
/// the current copy and whether it matches the disk; secret files never land; a note about a file points at its copy.
#[test]
fn the_data_cache_holds_what_sessions_read_and_edit() {
    let s = Scratch::new("data-cache");
    let resident = s.command(&["resident"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    s.wait_for_socket(Duration::from_secs(30));
    let repo = s.repo();
    std::fs::create_dir_all(format!("{repo}/src")).unwrap();
    std::fs::write(format!("{repo}/src/app.py"), "def app():\n    return 1\n").unwrap();
    std::fs::write(format!("{repo}/.env"), "TOKEN=abc\n").unwrap();
    s.hook("claude-code", "SessionStart", json!({"session_id": "cache-one", "cwd": repo}));
    let tool = |name: &str, path: &str| json!({"session_id": "cache-one", "cwd": repo, "tool_name": name,
        "tool_input": {"file_path": format!("{repo}/{path}"), "old_string": "1", "new_string": "2"}});
    let call = |name: &str, args: Value| {
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}});
        let (_, out) = s.run(&["mcp", "--harness", "claude-code", "--project", &repo], &format!("{request}\n"));
        let answer: Value = serde_json::from_str(&out).unwrap();
        serde_json::from_str::<Value>(answer["result"]["content"][0]["text"].as_str().unwrap()).unwrap_or(json!({}))
    };
    // A read caches the file as source.
    s.hook("claude-code", "PostToolUse", tool("Read", "src/app.py"));
    let got = call("cache_get", json!({"path": "src/app.py"}));
    assert_eq!(got["found"], true, "{got}");
    assert_eq!(got["current"]["kind"], "source");
    assert_eq!(got["text"], "def app():\n    return 1\n");
    assert_eq!(got["current"]["matchesDisk"], true);
    // An edit: source before, edited after; the disk changed, and the newest copy matches it.
    s.hook("claude-code", "PreToolUse", tool("Edit", "src/app.py"));
    std::fs::write(format!("{repo}/src/app.py"), "def app():\n    return 2\n").unwrap();
    s.hook("claude-code", "PostToolUse", tool("Edit", "src/app.py"));
    let got = call("cache_get", json!({"path": "src/app.py"}));
    assert_eq!(got["current"]["kind"], "edited", "{got}");
    assert_eq!(got["current"]["matchesDisk"], true);
    assert!(got["text"].as_str().unwrap().contains("return 2"));
    // The copy before the edit is a version of its own in the repository's tree (harness-file-history), once.
    assert!(got["tree"].as_str().unwrap().starts_with("harness-files/"), "{got}");
    let sources = got["versions"].as_array().unwrap().iter().filter(|v| v["kind"] == "source").count();
    assert_eq!(sources, 1, "{got}");
    // A secret file is never cached, even when read.
    s.hook("claude-code", "PostToolUse", tool("Read", ".env"));
    assert_eq!(call("cache_get", json!({"path": ".env"}))["found"], false);
    // Derived data, and a note about the file that points at its current copy.
    let put = call("cache_put", json!({"path": "summary:src/app.py", "text": "app() returns 2", "of": "src/app.py"}));
    assert_eq!(put["cached"], true, "{put}");
    assert_eq!(call("cache_get", json!({"path": "summary:src/app.py"}))["text"], "app() returns 2");
    let note = call("space_put", json!({"title": "app returns 2 now", "text": "changed on purpose", "path": "src/app.py"}));
    assert!(note.to_string().contains("file:harness-files/"), "a note points at the file's tree: {note}");
    // Derived text stays in the data space, as typed entries other clients read; file text is in the tree.
    let read = call("data_read", json!({"schema": "aspace:harness/Data@1"}));
    assert!(!read["entries"].as_array().unwrap().is_empty(), "{read}");
    stop(resident);
}

/// Biddable tasks (srad/harness-task-bidding.md): two sessions of different harnesses bid; when the window closes the
/// better bid (higher confidence, then lower estimate) gets the task, claimed for its session; finishing it writes its
/// review request, which the winner's session may never take and the other harness takes at once; a reject returns
/// the task to bidding for one more window. Reads are counted per agent and posted to the metrics space.
#[tokio::test(flavor = "multi_thread")]
async fn a_biddable_task_goes_to_the_better_bid_and_its_work_is_reviewed_by_another_harness() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{bids, coord, join, metrics, outbox, reviews, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-bids");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "bids"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let mut settings = Settings::new(base.dir.join("h"));
    settings.bid_settle = Duration::from_secs(1);
    let resident = std::sync::Arc::new(Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap());
    let repo = base.repo();
    let (claude, _) = resident.register(SessionRequest { harness: "claude-code".into(), session_id: "b1".into(),
        cwd: Some(repo.clone()), repo: Some(repo.clone()), ..Default::default() }).await.unwrap();
    let (codex, _) = resident.register(SessionRequest { harness: "codex".into(), session_id: "b2".into(),
        cwd: Some(repo.clone()), repo: Some(repo.clone()), ..Default::default() }).await.unwrap();

    let p = coord::Publish { title: "Add retry".into(), brief: Some("Retry 5xx with backoff".into()),
        acceptance: Some("a test shows three retries".into()), ..Default::default() };
    let no_criteria = coord::Publish { title: "No criteria".into(), ..Default::default() };
    let request = || bids::Request::of(&claude, None, Some("the owner".into())).unwrap();
    assert!(bids::publish(&resident, &claude, no_criteria, Duration::from_secs(1), 1, request()).await.is_err(), "acceptance is required");
    assert!(bids::Request::of(&claude, Some("poem".into()), None).is_err(), "kind is answer or change");
    let task = bids::publish(&resident, &claude, p, Duration::from_secs(1), 1, request()).await.unwrap();
    let id = task["id"].as_str().unwrap().to_string();
    let offer = |estimate, confidence| bids::Offer { estimate, confidence, approach: Some("backoff in Upload".into()), withdraw: false };
    bids::bid(&resident, &claude, &id, offer(10, 60)).await.unwrap();
    bids::bid(&resident, &codex, &id, offer(30, 90)).await.unwrap();
    assert!(bids::bid(&resident, &codex, &id, offer(5, 99)).await.is_err(), "one bid per session");
    let listed = bids::list(&resident, &claude, Some(&repo)).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["bids"].as_array().unwrap().len(), 2);
    assert_eq!(listed[0]["kind"], "change", "a request from a repository is a change by default");
    assert_eq!(listed[0]["from"], "the owner");

    tokio::time::sleep(Duration::from_millis(1_200)).await; // the window closes
    bids::award_due(&resident).await;
    let mut won = Vec::new();
    for _ in 0..100 {
        won = resident.claims_of("b2").await;
        if !won.is_empty() && resident.claims_of("b1").await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_millis(1_500)).await; // both takes judged
    assert_eq!(resident.claims_of("b2").await.len(), 1, "the better bid (codex: 90 confident) holds the task");
    assert!(resident.claims_of("b1").await.is_empty(), "the worse bid holds nothing");
    assert_eq!(won[0].id, id);
    assert_eq!(resident.take_bids_won("b2").await.len(), 1, "the winner is told on its next prompt");

    // The winner finishes it: the review request comes with it, and the winner may never take it.
    let done = coord::update(&resident, &codex, None, &id, coord::Update { status: "completed".into(),
        note: Some("retry added".into()), tests: Some("3 passed".into()), ..Default::default() }).await.unwrap();
    let review = done["review"].as_str().expect("a review request").to_string();
    // Its answer is in the outbox at once, written by the resident, unverified until the verdict.
    let answers = outbox::read(&resident, Some(&id), 10).await.unwrap();
    let answer = &answers["responses"][0];
    assert_eq!(answer["state"], "unverified", "{answers}");
    assert_eq!(answer["answer"], "retry added");
    assert_eq!(answer["by"], codex.agent.as_str());
    assert!(reviews::claim(&resident, &codex, &review).await.is_err(), "the winner never reviews its own bid task");
    reviews::claim(&resident, &claude, &review).await.expect("another harness takes it at once");
    let verdict = reviews::complete(&resident, &claude, &review, "reject", "no test of the retries", Vec::new()).await.unwrap();
    let again = verdict["returnedToBidding"].as_str().expect("back to bidding").to_string();
    let reopened = bids::list(&resident, &claude, Some(&repo)).await;
    assert!(reopened.iter().any(|t| t["id"] == again.as_str() && t["round"] == 2 && t["from"] == "the owner"),
        "round 2 keeps who asked: {reopened:?}");
    // The verdict replaced the answer: one answer per request, rejected, with the reviewer and its reason.
    let answers = outbox::read(&resident, Some(&id), 10).await.unwrap();
    assert_eq!(answers["responses"].as_array().unwrap().len(), 1, "{answers}");
    assert_eq!(answers["responses"][0]["state"], "rejected");
    assert_eq!(answers["responses"][0]["reviewer"], claude.agent.as_str());
    assert_eq!(answers["responses"][0]["verdict"], "no test of the retries");
    let posted = resident.fleet().space("outbox")
        .read_all_typed::<agentspaces_harness::records::Response>(&agentspaces::space::Template::of::<agentspaces_harness::records::Response>(), 100)
        .await.unwrap();
    assert_eq!(posted.len(), 1, "the older answer was cancelled: {posted:?}");

    // Reads are posted to the metrics space, where every tool posts its counts; a new count replaces the one before.
    resident.count_read(&codex.agent, "cache_get").await;
    resident.count_read(&codex.agent, "space_put").await; // not a read
    metrics::post_reads(&resident).await;
    let reads = metrics::reads_since(&resident, 1).await;
    assert_eq!(reads.get(&codex.agent).and_then(|t| t.get("cache_get")), Some(&1));
    assert!(reads.get(&codex.agent).is_some_and(|t| !t.contains_key("space_put")));
    resident.count_read(&codex.agent, "cache_get").await;
    metrics::post_reads(&resident).await;
    let reads = metrics::reads_since(&resident, 1).await;
    assert_eq!(reads.get(&codex.agent).and_then(|t| t.get("cache_get")), Some(&2));
    let posted = resident.fleet().space("metrics")
        .read_all_typed::<agentspaces_harness::records::Metric>(&agentspaces::space::Template::of::<agentspaces_harness::records::Metric>(), 100)
        .await.unwrap();
    let cache_gets: Vec<_> = posted.iter().filter(|m| m.value().source == codex.agent && m.value().name == "reads.cache_get").collect();
    assert_eq!(cache_gets.len(), 1, "the newer count replaced the older: {posted:?}");
    assert_eq!(cache_gets[0].value().day, metrics::day_text(agentspaces_harness::resident::support::now_millis() / 86_400_000));
    let report = agentspaces_harness::resident::usage::report(&resident, 1).await;
    let row = report["agents"].as_array().unwrap().iter().find(|a| a["agent"] == codex.agent.as_str()).cloned().unwrap();
    assert_eq!(row["reads"], 2, "{row}");
    resident.close().await;
}

/// TB-07: a winner that never reports loses the task when its claim lapses, and the next bid takes it; the first
/// winner never takes it back. The winner's claim is shortened to 30 seconds for the test (`bid_claim_lease`).
#[tokio::test(flavor = "multi_thread")]
async fn a_bid_winner_that_never_starts_loses_the_task_to_the_next_bid() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{bids, coord, join, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-bids-lapse");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "lapse"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let mut settings = Settings::new(base.dir.join("h"));
    settings.bid_settle = Duration::from_secs(1);
    settings.bid_claim_lease = Duration::from_secs(30);
    let resident = std::sync::Arc::new(Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap());
    let repo = base.repo();
    let register = |harness: &str, id: &str| {
        let (resident, repo, harness, id) = (resident.clone(), repo.clone(), harness.to_string(), id.to_string());
        async move {
            resident.register(SessionRequest { harness, session_id: id, cwd: Some(repo.clone()), repo: Some(repo),
                ..Default::default() }).await.unwrap().0
        }
    };
    let (publisher, best, next) = (register("claude-code", "l1").await, register("codex", "l2").await, register("grok", "l3").await);
    let task = bids::publish(&resident, &publisher, coord::Publish { title: "Lapse".into(), acceptance: Some("done".into()),
        ..Default::default() }, Duration::from_secs(1), 1, bids::Request::of(&publisher, None, None).unwrap()).await.unwrap();
    let id = task["id"].as_str().unwrap().to_string();
    let offer = |estimate, confidence| bids::Offer { estimate, confidence, approach: None, withdraw: false };
    bids::bid(&resident, &best, &id, offer(10, 90)).await.unwrap();
    bids::bid(&resident, &next, &id, offer(10, 50)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1_200)).await;

    let holds = |session: &'static str| {
        let resident = resident.clone();
        async move {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
            resident.claims_of(session).await.iter().any(|c| c.expires > now)
        }
    };
    // The award: the best bid holds it.
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !holds("l2").await && std::time::Instant::now() < deadline {
        bids::award_due(&resident).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert!(holds("l2").await, "the best bid won");
    assert!(!holds("l3").await);

    // The winner never reports. Its claim lapses after 30 s, and the next bid takes the task on a later tick.
    let started = std::time::Instant::now();
    let deadline = started + Duration::from_secs(60);
    while !holds("l3").await && std::time::Instant::now() < deadline {
        bids::award_due(&resident).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    println!("measured: the next bid took the task {} s after the award", started.elapsed().as_secs());
    assert!(holds("l3").await, "the next bid holds the task once the winner's claim lapsed");
    assert!(started.elapsed() >= Duration::from_secs(25), "not before the winner's claim lapsed");
    assert!(!holds("l2").await, "the first winner does not take it back");
    resident.close().await;
}

/// The outbox (srad/developer-tools/pws-inbox.md IO-05, IO-16): every request ends with its answer there, written by
/// the resident. An `answer` request approved by another harness reads verified, with the reviewer; one whose winner
/// fails reads failed, with what the winner reported.
#[tokio::test(flavor = "multi_thread")]
async fn every_request_ends_with_its_answer_in_the_outbox() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{bids, coord, join, outbox, reviews, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-outbox");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "outbox"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let mut settings = Settings::new(base.dir.join("h"));
    settings.bid_settle = Duration::from_secs(1);
    let resident = std::sync::Arc::new(Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap());
    let (cli, _) = resident.register(SessionRequest { harness: "cli".into(), session_id: "o0".into(), ..Default::default() })
        .await.unwrap();
    let (codex, _) = resident.register(SessionRequest { harness: "codex".into(), session_id: "o1".into(), ..Default::default() })
        .await.unwrap();
    let (claude, _) = resident.register(SessionRequest { harness: "claude-code".into(), session_id: "o2".into(),
        ..Default::default() }).await.unwrap();

    // One request at a time: codex alone bids, and the award gives it the task.
    let won = |title: &'static str| {
        let (resident, cli, codex) = (resident.clone(), cli.clone(), codex.clone());
        async move {
            let request = bids::Request::of(&cli, None, Some("the owner".into())).unwrap();
            assert_eq!(request.kind, "answer", "a request from outside a repository asks for an answer");
            let task = bids::publish(&resident, &cli, coord::Publish { title: title.into(), brief: Some("Explain it".into()),
                acceptance: Some("names the cause".into()), ..Default::default() }, Duration::from_secs(1), 1, request)
                .await.unwrap();
            let id = task["id"].as_str().unwrap().to_string();
            bids::bid(&resident, &codex, &id, bids::Offer { estimate: 5, confidence: 80, approach: None, withdraw: false })
                .await.unwrap();
            tokio::time::sleep(Duration::from_millis(1_200)).await;
            for _ in 0..100 {
                bids::award_due(&resident).await;
                if resident.claims_of("o1").await.iter().any(|c| c.id == id) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            tokio::time::sleep(Duration::from_millis(1_500)).await; // the take judged
            assert!(resident.claims_of("o1").await.iter().any(|c| c.id == id), "codex holds {id}");
            id
        }
    };

    let id = won("Why does the upload stall").await;
    let done = coord::update(&resident, &codex, None, &id, coord::Update { status: "completed".into(),
        note: Some("The retry loop waits on a closed socket.".into()), artifacts: vec!["bafkreireport".into()],
        ..Default::default() }).await.unwrap();
    let review = done["review"].as_str().unwrap().to_string();
    reviews::claim(&resident, &claude, &review).await.unwrap();
    reviews::complete(&resident, &claude, &review, "approve", "The cause is right.", Vec::new()).await.unwrap();
    let answer = outbox::read(&resident, Some(&id), 10).await.unwrap()["responses"][0].clone();
    assert_eq!(answer["state"], "verified", "{answer}");
    assert_eq!(answer["answer"], "The retry loop waits on a closed socket.");
    assert_eq!(answer["artifacts"], serde_json::json!(["bafkreireport"]));
    assert_eq!(answer["by"], codex.agent.as_str());
    assert_eq!(answer["harness"], "codex");
    assert_eq!(answer["reviewer"], claude.agent.as_str());
    assert_eq!(answer["title"], "Why does the upload stall");
    let results = resident.fleet().space("inbox")
        .read_all_typed::<agentspaces_harness::records::Result>(
            &agentspaces::space::Template::of::<agentspaces_harness::records::Result>(), 100).await.unwrap();
    let result = results.iter().find(|r| r.value().task == id).expect("the winner's result");
    assert_eq!(result.view().tag("request.from"), Some("the owner"), "a finished request still says who asked");
    assert_eq!(result.view().tag("request.kind"), Some("answer"));

    // A part of the request, split off as a task with the request as its parent: its result names the parent, so a
    // reader keeps the finished part in the request's split.
    let part = coord::publish(&resident, &codex, coord::Publish { title: "Reproduce the stall".into(),
        parent: Some(id.clone()), ..Default::default() }).await.unwrap()["id"].as_str().unwrap().to_string();
    coord::claim(&resident, &claude, None, &part, None).await.unwrap();
    coord::update(&resident, &claude, None, &part, coord::Update { status: "completed".into(),
        note: Some("reproduced with a 2 GB file".into()), ..Default::default() }).await.unwrap();
    let results = resident.fleet().space("harness-tasks")
        .read_all_typed::<agentspaces_harness::records::Result>(
            &agentspaces::space::Template::of::<agentspaces_harness::records::Result>(), 100).await.unwrap();
    let finished = results.iter().find(|r| r.value().task == part).expect("the part's result");
    assert_eq!(finished.view().tag("task.parent"), Some(id.as_str()), "the result names its parent request");

    let failed = won("Port the parser").await;
    coord::update(&resident, &codex, None, &failed, coord::Update { status: "failed".into(),
        note: Some("The grammar file is missing.".into()), ..Default::default() }).await.unwrap();
    let answer = outbox::read(&resident, Some(&failed), 10).await.unwrap()["responses"][0].clone();
    assert_eq!(answer["state"], "failed", "{answer}");
    assert_eq!(answer["answer"], "The grammar file is missing.");
    let all = outbox::read(&resident, None, 10).await.unwrap();
    assert_eq!(all["responses"].as_array().unwrap().len(), 2, "one answer per request, newest first: {all}");
    assert_eq!(all["responses"][0]["request"], failed.as_str());
    resident.close().await;
}

/// The owner's actions (srad/developer-tools/pws-inbox.md §3.8, IO-17 to IO-19): each is an `Order` a resident carries
/// out once. Cancel ends an open or an awarded request with a cancelled answer; extend writes a request again with a new
/// window and keeps its bids; release lets the winner's claim lapse to the next bid while refusing the winner's
/// reports; accept and reject decide an answer for good, closing an open review and outranking a later verdict; reopen
/// starts a new round. An order the state does not allow is refused before it is written.
#[tokio::test(flavor = "multi_thread")]
async fn owner_orders_cancel_extend_release_decide_and_reopen_requests() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{bids, coord, join, orders, outbox, reviews, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-orders");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "orders"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let mut settings = Settings::new(base.dir.join("h"));
    settings.bid_settle = Duration::from_secs(1);
    settings.bid_claim_lease = Duration::from_secs(20);
    let resident = std::sync::Arc::new(Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap());
    let register = |harness: &str, id: &str| {
        let (resident, harness, id) = (resident.clone(), harness.to_string(), id.to_string());
        async move { resident.register(SessionRequest { harness, session_id: id, ..Default::default() }).await.unwrap().0 }
    };
    let (cli, codex, claude) = (register("cli", "q0").await, register("codex", "q1").await, register("claude-code", "q2").await);
    let ask = |action: &str, reason: Option<&str>, minutes: i32| orders::Ask {
        action: action.into(), from: "the owner".into(), reason: reason.map(str::to_string), minutes };
    let publish = |title: &'static str, window: Duration| {
        let (resident, cli) = (resident.clone(), cli.clone());
        async move {
            let request = bids::Request::of(&cli, None, Some("the owner".into())).unwrap();
            bids::publish(&resident, &cli, coord::Publish { title: title.into(), brief: Some("Explain it".into()),
                acceptance: Some("names the cause".into()), ..Default::default() }, window, 1, request)
                .await.unwrap()["id"].as_str().unwrap().to_string()
        }
    };
    let offer = |confidence| bids::Offer { estimate: 5, confidence, approach: None, withdraw: false };
    let holds = |session: &'static str, id: String| {
        let resident = resident.clone();
        async move {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
            resident.claims_of(session).await.iter().any(|c| c.id == id && c.expires > now)
        }
    };
    // A request codex wins (claude bids lower when `second` is set).
    let won = |title: &'static str, second: bool| {
        let (resident, codex, claude) = (resident.clone(), codex.clone(), claude.clone());
        async move {
            let id = publish(title, Duration::from_secs(1)).await;
            bids::bid(&resident, &codex, &id, offer(90)).await.unwrap();
            if second {
                bids::bid(&resident, &claude, &id, offer(50)).await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(1_200)).await;
            for _ in 0..100 {
                bids::award_due(&resident).await;
                if holds("q1", id.clone()).await {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            tokio::time::sleep(Duration::from_millis(1_500)).await; // the take judged
            assert!(holds("q1", id.clone()).await, "codex holds {id}");
            id
        }
    };
    let answer = |id: String| {
        let resident = resident.clone();
        async move { outbox::read(&resident, Some(&id), 10).await.unwrap()["responses"][0].clone() }
    };

    // Refusals: an unknown request, an unknown action, and an action the state does not allow.
    let open = publish("Why is the build slow", Duration::from_secs(60)).await;
    assert_eq!(orders::issue(&resident, &cli, "no-such-request", ask("cancel", None, 0)).await.unwrap_err().status, 404);
    assert_eq!(orders::issue(&resident, &cli, &open, ask("delete", None, 0)).await.unwrap_err().status, 400);
    let refused = orders::issue(&resident, &cli, &open, ask("accept", None, 0)).await.unwrap_err();
    assert_eq!(refused.status, 409);
    assert!(refused.message.contains("bidding allows extend, cancel"), "{}", refused.message);

    // Cancel while bidding: one order at a time, then a cancelled answer that names who asked.
    let order = orders::issue(&resident, &cli, &open, ask("cancel", Some("asked by mistake"), 0)).await.unwrap();
    assert_eq!(order["state"], "bidding");
    assert_eq!(orders::issue(&resident, &cli, &open, ask("cancel", None, 0)).await.unwrap_err().status, 409);
    assert_eq!(orders::pending(&resident, &open).await.len(), 1);
    orders::carry_out(&resident).await;
    let a = answer(open.clone()).await;
    assert_eq!(a["state"], "cancelled", "{a}");
    assert_eq!(a["answer"], "Cancelled by the owner: asked by mistake");
    assert!(orders::pending(&resident, &open).await.is_empty(), "the order is carried out once");
    assert!(bids::list(&resident, &cli, None).await.iter().all(|r| r["id"] != open.as_str()));

    // Extend while awarding: the request is written again with a new window, and the bid made still counts.
    let slow = publish("Why is the cache cold", Duration::from_secs(1)).await;
    bids::bid(&resident, &claude, &slow, offer(70)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    orders::issue(&resident, &cli, &slow, ask("extend", None, 5)).await.unwrap();
    orders::carry_out(&resident).await;
    let listed = bids::list(&resident, &cli, None).await;
    let again = listed.iter().find(|r| r["title"] == "Why is the cache cold").expect("the extended request").clone();
    assert_ne!(again["id"], slow.as_str(), "a new id");
    assert_eq!(again["state"], "bidding", "{again}");
    assert_eq!(again["from"], "the owner");
    assert_eq!(again["bids"].as_array().unwrap().len(), 1, "the bid made before still counts: {again}");
    let extended = again["id"].as_str().unwrap().to_string();
    orders::issue(&resident, &cli, &extended, ask("cancel", None, 0)).await.unwrap();
    orders::carry_out(&resident).await;

    // Cancel once awarded: the holder's resident ends it, the winner can no longer report, and a work run would stop.
    let held = won("Why does the upload stall", false).await;
    orders::issue(&resident, &cli, &held, ask("cancel", None, 0)).await.unwrap();
    orders::carry_out(&resident).await;
    assert!(!holds("q1", held.clone()).await, "the claim is gone");
    let a = answer(held.clone()).await;
    assert_eq!(a["state"], "cancelled", "{a}");
    assert_eq!(a["by"], codex.agent.as_str(), "the answer names the winner it was taken from");
    assert!(coord::update(&resident, &codex, None, &held, coord::Update { status: "completed".into(),
        ..Default::default() }).await.is_err(), "the winner no longer holds it");

    // Release: the winner's reports are refused, its claim lapses, and the next bid takes the request.
    let released = won("Port the parser", true).await;
    orders::issue(&resident, &cli, &released, ask("release", Some("stuck for an hour"), 0)).await.unwrap();
    orders::carry_out(&resident).await;
    let refused = coord::update(&resident, &codex, None, &released, coord::Update { status: "progress".into(),
        ..Default::default() }).await.unwrap_err();
    assert!(refused.message.contains("Released by the owner: stuck for an hour"), "{}", refused.message);
    let started = std::time::Instant::now();
    while !holds("q2", released.clone()).await && started.elapsed() < Duration::from_secs(60) {
        bids::award_due(&resident).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    println!("measured: the next bid took the released request {} s after the release", started.elapsed().as_secs());
    assert!(holds("q2", released.clone()).await, "the next bid holds it once the claim lapsed");
    assert!(!holds("q1", released.clone()).await, "the released winner does not take it back");

    // Accept: the answer turns verified for good, and the open review closes with it.
    let accepted = won("Why is the queue deep", false).await;
    let done = coord::update(&resident, &codex, None, &accepted, coord::Update { status: "completed".into(),
        note: Some("A consumer is stuck.".into()), ..Default::default() }).await.unwrap();
    let review = done["review"].as_str().unwrap().to_string();
    let refused = orders::issue(&resident, &cli, &accepted, ask("reopen", None, 0)).await.unwrap_err();
    assert!(refused.message.contains("unverified allows accept, reject"), "{}", refused.message);
    orders::issue(&resident, &cli, &accepted, ask("accept", Some("Matches what I saw."), 0)).await.unwrap();
    orders::carry_out(&resident).await;
    let a = answer(accepted.clone()).await;
    assert_eq!(a["state"], "verified", "{a}");
    assert_eq!(a["reviewer"], "the owner");
    assert_eq!(a["verdict"], "Accepted by the owner: Matches what I saw.");
    assert!(reviews::claim(&resident, &claude, &review).await.is_err(), "the open review closed");

    // Reject while a reviewer holds the review: the owner's verdict stands, and the reviewer's reject starts no round.
    let rejected = won("Why is the disk full", false).await;
    let done = coord::update(&resident, &codex, None, &rejected, coord::Update { status: "completed".into(),
        note: Some("Logs.".into()), ..Default::default() }).await.unwrap();
    let review = done["review"].as_str().unwrap().to_string();
    reviews::claim(&resident, &claude, &review).await.unwrap();
    orders::issue(&resident, &cli, &rejected, ask("reject", Some("Too thin."), 0)).await.unwrap();
    orders::carry_out(&resident).await;
    let verdict = reviews::complete(&resident, &claude, &review, "reject", "No evidence.", Vec::new()).await.unwrap();
    assert!(verdict.get("returnedToBidding").is_none(), "{verdict}");
    let a = answer(rejected.clone()).await;
    assert_eq!(a["state"], "rejected", "{a}");
    assert_eq!(a["reviewer"], "the owner", "the owner's verdict outranks the reviewer's");

    // Reopen: a new round with the request's text, why it was reopened, and the request it reopens.
    orders::issue(&resident, &cli, &rejected, ask("reopen", Some("Show the du output."), 2)).await.unwrap();
    orders::carry_out(&resident).await;
    let listed = bids::list(&resident, &cli, None).await;
    let round = listed.iter().find(|r| r["reopens"] == rejected.as_str()).expect("the new round").clone();
    assert_eq!(round["round"], 2, "{round}");
    assert_eq!(round["title"], "Why is the disk full");
    assert_eq!(round["state"], "bidding");
    assert!(round["brief"].as_str().unwrap().starts_with("Reopened by the owner: Show the du output."), "{round}");
    resident.close().await;
}

/// An owner's cancel stops the headless work run on the request (srad/developer-tools/pws-inbox.md §3.8): the stand-in
/// CLI would work for a minute, and the run ends within seconds of the order, leaving the cancelled answer as it is.
#[tokio::test(flavor = "multi_thread")]
async fn an_owner_cancel_stops_the_worker_run_on_the_request() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{bids, coord, join, orders, outbox, workers, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-orders-worker");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "ordersw"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let home = base.dir.join("h");
    let mut settings = Settings::new(home.clone());
    settings.bid_settle = Duration::from_secs(1);
    settings.worker_bid_timeout = Duration::from_secs(20);
    settings.worker_work_timeout = Duration::from_secs(120);
    let resident = std::sync::Arc::new(Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap());
    let stub = base.dir.join("stub-codex");
    std::fs::write(&stub, r#"#!/bin/sh
case "$AGENTSPACES_WORKER_MODE" in
  bid) echo '{"bid": true, "estimate": 5, "confidence": 90}' ;;
  work) sleep 60 & echo $! > "$0.child"; wait; echo "finished anyway" ;;
esac
"#).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut config = workers::Config { daily_cap: 20, ..Default::default() };
    config.harnesses.insert("codex".into(), workers::Worker { enabled: true, repos: vec![base.repo()], max: 1, allow: vec![],
        command: Some(stub.display().to_string()) });
    workers::write_config(&home, &config).unwrap();
    let (cli, _) = resident.register(SessionRequest { harness: "cli".into(), session_id: "c0".into(), ..Default::default() })
        .await.unwrap();
    let request = bids::Request::of(&cli, Some("answer".into()), Some("the owner".into())).unwrap();
    let id = bids::publish(&resident, &cli, coord::Publish { title: "Why is it slow".into(), acceptance: Some("x".into()),
        ..Default::default() }, Duration::from_secs(2), 1, request).await.unwrap()["id"].as_str().unwrap().to_string();
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let mut working = false;
    for _ in 0..150 {
        workers::tick(&resident).await;
        bids::award_due(&resident).await;
        let t = now();
        if resident.claims_of("worker-codex").await.iter().any(|c| c.id == id && c.expires > t)
            && resident.workers_running("codex").await == 1 {
            working = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(working, "the codex worker won the request and its work run started");
    tokio::time::sleep(Duration::from_secs(1)).await; // the run is under way
    orders::issue(&resident, &cli, &id, orders::Ask { action: "cancel".into(), from: "the owner".into(), reason: None,
        minutes: 0 }).await.unwrap();
    let ordered = std::time::Instant::now();
    orders::carry_out(&resident).await;
    while resident.workers_running("codex").await > 0 && ordered.elapsed() < Duration::from_secs(30) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    println!("measured: the work run ended {} ms after the order", ordered.elapsed().as_millis());
    assert_eq!(resident.workers_running("codex").await, 0, "the run stopped");
    assert!(ordered.elapsed() < Duration::from_secs(30), "well before the stand-in's minute of work");
    tokio::time::sleep(Duration::from_secs(2)).await;
    let answer = outbox::read(&resident, Some(&id), 5).await.unwrap()["responses"][0].clone();
    assert_eq!(answer["state"], "cancelled", "the stopped run left the cancelled answer as it is: {answer}");
    assert_eq!(answer["by"], "harness-codex-worker");
    // The stop ended the stand-in's own child too (its process group), not the shell alone.
    // Its own child, by pid: another program on the machine may run a `sleep 60` of its own.
    let child = std::fs::read_to_string(base.dir.join("stub-codex.child")).unwrap().trim().to_string();
    let alive = std::process::Command::new("kill").args(["-0", &child]).stderr(Stdio::null()).status().unwrap().success();
    assert!(!alive, "no sleep left behind: {child}");
    resident.close().await;
}

/// Headless workers (srad/developer-tools/pws-inbox.md §3.4, IO-07 to IO-13, IO-16), against stand-in CLIs. Codex
/// and Grok workers bid on a request from this machine; Codex's better bid wins, its work run's last message is the
/// answer in the outbox, and Grok's worker reviews it (never Codex's), so it reads verified. A work run that fails
/// still leaves a failed answer. A request from another peer gets no worker bid, nor does one a live session of the
/// harness is there for.
#[tokio::test(flavor = "multi_thread")]
async fn headless_workers_bid_work_and_review_an_inbox_request() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{bids, coord, join, outbox, workers, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-workers");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "workers"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let home = base.dir.join("h");
    let mut settings = Settings::new(home.clone());
    settings.bid_settle = Duration::from_secs(1);
    settings.worker_review_delay = Duration::ZERO;
    settings.worker_bid_timeout = Duration::from_secs(20);
    settings.worker_work_timeout = Duration::from_secs(20);
    settings.worker_review_timeout = Duration::from_secs(20);
    let resident = std::sync::Arc::new(Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap());
    let repo = base.repo();

    // The stand-ins: they answer by the run they are in, as each harness's model would.
    let stub = |name: &str, confidence: u32| {
        let path = base.dir.join(name);
        std::fs::write(&path, format!(r#"#!/bin/sh
case "$AGENTSPACES_WORKER_MODE" in
  bid) echo "I looked at it."; echo '{{"bid": true, "estimate": 5, "confidence": {confidence}, "approach": "read the code"}}' ;;
  work) if [ -f "{fail}" ]; then echo "crashed" >&2; exit 1; fi; echo "The stall is a retry loop waiting on a closed socket." ;;
  review) echo 'Checked it. {{"verdict": "approve", "summary": "{name} checked the cause"}}' ;;
esac
"#, fail = base.dir.join("fail").display())).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.display().to_string()
    };
    let mut config = workers::Config { daily_cap: 20, ..Default::default() };
    for (harness, confidence) in [("codex", 90), ("grok", 40)] {
        config.harnesses.insert(harness.into(), workers::Worker { enabled: true, repos: vec![repo.clone()], max: 1,
            allow: vec![], command: Some(stub(&format!("stub-{harness}"), confidence)) });
    }
    workers::write_config(&home, &config).unwrap();
    let (cli, _) = resident.register(SessionRequest { harness: "cli".into(), session_id: "w0".into(), ..Default::default() })
        .await.unwrap();

    let ask = |title: &'static str| {
        let (resident, cli) = (resident.clone(), cli.clone());
        async move {
            let request = bids::Request::of(&cli, Some("answer".into()), Some("the owner".into())).unwrap();
            bids::publish(&resident, &cli, coord::Publish { title: title.into(), brief: Some("Explain it".into()),
                acceptance: Some("names the cause".into()), ..Default::default() }, Duration::from_secs(2), 1, request)
                .await.unwrap()["id"].as_str().unwrap().to_string()
        }
    };
    // Runs the resident's ticker work until the request's answer reaches `state`.
    let until = |id: String, state: &'static str| {
        let resident = resident.clone();
        async move {
            for _ in 0..300 {
                workers::tick(&resident).await;
                bids::award_due(&resident).await;
                let answers = outbox::read(&resident, Some(&id), 5).await.unwrap();
                if answers["responses"][0]["state"] == state {
                    return answers["responses"][0].clone();
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            panic!("no {state} answer for {id}: {}", outbox::read(&resident, Some(&id), 5).await.unwrap());
        }
    };

    let id = ask("Why does the upload stall").await;
    let answer = until(id.clone(), "verified").await;
    assert_eq!(answer["by"], "harness-codex-worker", "the better bid (Codex, 90 sure) did the work: {answer}");
    assert_eq!(answer["answer"], "The stall is a retry loop waiting on a closed socket.");
    assert_eq!(answer["reviewer"], "harness-grok-worker", "the other harness's worker reviewed it");
    assert_eq!(answer["verdict"], "stub-grok checked the cause");
    let bids_made = resident.fleet().space("inbox")
        .read_all_typed::<agentspaces_harness::records::Bid>(&agentspaces::space::Template::of::<agentspaces_harness::records::Bid>(), 100)
        .await.unwrap();
    let mut harnesses: Vec<_> = bids_made.iter().filter(|b| !b.value().task.is_empty()).filter_map(|b| b.value().harness.clone()).collect();
    harnesses.sort();
    harnesses.dedup();
    assert_eq!(harnesses, ["codex", "grok"], "both workers bid");
    let logs = std::fs::read_dir(home.join("workers")).unwrap().count();
    assert!(logs >= 4, "each run left its log: {logs}");
    assert!(resident.counted_today("harness-codex-worker", "worker.runs").await >= 2, "codex: a bid run and a work run");
    assert!(resident.counted_today("harness-grok-worker", "worker.runs").await >= 2, "grok: a bid run and a review run");
    assert_eq!(resident.workers_running("codex").await, 0);

    // A work run that fails still ends the request with its answer: failed, and why.
    std::fs::write(base.dir.join("fail"), "").unwrap();
    let failed = ask("Port the parser").await;
    let answer = until(failed.clone(), "failed").await;
    assert_eq!(answer["by"], "harness-codex-worker");
    assert!(answer["answer"].as_str().unwrap().contains("ended without an answer"), "{answer}");
    std::fs::remove_file(base.dir.join("fail")).unwrap();

    // A request from another peer: no worker bids on it.
    let foreign = resident.fleet().space("inbox").write(&agentspaces_harness::records::Task { title: "From elsewhere".into(),
        acceptance: Some("x".into()), ..Default::default() }, agentspaces_harness::resident::lease(Duration::from_secs(600)), {
        let mut tags = agentspaces::wire::cbor::Map::new();
        for (k, v) in [("task.key", "k-foreign".to_string()), ("bids.closes", (agentspaces_harness::resident::support::now_millis() + 60_000).to_string()),
                       ("bids.round", "1".into()), ("request.kind", "answer".into()), ("request.from", "a stranger".into()),
                       ("request.origin", "zSomeOtherPeer".into())] {
            tags.insert(agentspaces::wire::cbor::Value::Text(k.into()), agentspaces::wire::cbor::Value::Text(v));
        }
        tags
    }).await.unwrap();
    // A live Grok session (not a worker's run) in the same place: Grok's worker leaves the next request to it.
    resident.register(SessionRequest { harness: "grok".into(), session_id: "g-live".into(), ..Default::default() }).await.unwrap();
    let left = ask("Count the callers").await;
    for _ in 0..30 {
        workers::tick(&resident).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let listed = bids::list(&resident, &cli, None).await;
    let bids_on = |id: &str| listed.iter().find(|t| t["id"] == id).map(|t| t["bids"].as_array().unwrap().iter()
        .filter_map(|b| b["harness"].as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
    assert!(bids_on(foreign.as_str()).is_empty(), "no worker bids on another peer's request");
    assert_eq!(bids_on(&left), ["codex"], "a live Grok session keeps Grok's worker off it");
    resident.close().await;
}

/// A hot deploy restarts the resident under its sessions (srad/developer-tools/pws-sfs-planner.md §3.12): the claims
/// it remembered are on disk, the restarted resident readopts each take its session's agent holds (PSP-HD-05), a
/// bridge naming the session registers it from its headers before any hook (PSP-HD-04), and the session's
/// `task_update` still finds its task held and finishes it. The claim is not renewed after the restart (a new agent
/// key covers no stamp of the old one), and progress says when it lapses.
#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_resident_readopts_its_claims_and_task_update_still_works() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{coord, join, Resident, SessionRequest, Settings, CLAIMS_FILE};

    let base = Scratch::new("resident-readopt");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "keeper"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let home = base.dir.join("h");
    let start = || {
        let (home, env) = (home.clone(), env.clone());
        async move {
            let joined = join::join(&home, &env, Duration::from_secs(30)).await.unwrap();
            let mut settings = Settings::new(home);
            settings.durable = true;
            Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap()
        }
    };
    let repo = base.repo();
    let session = |harness: &str, id: &str| SessionRequest { harness: harness.into(), session_id: id.into(),
        cwd: Some(repo.clone()), ..Default::default() };
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;

    let first = start().await;
    let (author, _) = first.register(session("cli", "author")).await.unwrap();
    let (worker, _) = first.register(session("codex", "thr_worker")).await.unwrap();
    let task = coord::publish(&first, &author, coord::Publish { title: "Survive the deploy".into(), brief: Some("b".into()),
        ..Default::default() }).await.unwrap();
    let id = task["id"].as_str().unwrap().to_string();
    let claimed = coord::claim(&first, &worker, None, &id, Some(Duration::from_secs(90))).await.unwrap();
    assert_eq!(claimed["claimed"], true);
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(home.join(CLAIMS_FILE)).unwrap()).unwrap();
    assert!(kept.to_string().contains(&id), "the claim is on disk: {kept}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(home.join(CLAIMS_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert!(first.flush_spaces().await >= 1);
    first.close().await;
    let _ = first.fleet().close().await;

    let again = start().await;
    assert!(again.restore_spaces().await >= 1);
    again.hold_spaces().await;
    assert_eq!(again.readopt_claims().await, 1, "the kept take is still this peer's");
    let claim = again.claims_of("thr_worker").await.into_iter().find(|c| c.id == id).expect("the claim is remembered");
    assert!(claim.expires > now() && claim.expires <= now() + 90_000, "kept with the expiry it holds: {}", claim.expires - now());

    // No hook came yet: the bridge names the session the resident told it before, and it is registered from that.
    let (named, kept) = again.attribute_as(None, Some("codex"), Some(&repo), Some("4242"), Some("thr_worker")).await.unwrap();
    assert_eq!((named.session_id.as_str(), kept), ("thr_worker", true));
    assert_eq!(named.agent, worker.agent, "the same agent as before the restart");
    let (twice, _) = again.attribute_as(None, Some("codex"), Some(&repo), Some("4242"), None).await.unwrap();
    assert_eq!(twice.session_id, "thr_worker", "the bridge's process now names it");
    assert!(again.attribute_as(None, Some("codex"), Some(&repo), None, Some("implicit-codex-x")).await.unwrap().0
        .session_id != "implicit-codex-x", "an implicit name is never registered from a header");

    // Progress is written, but the claim cannot be renewed: the agent key that took it died with the old process.
    let progress = coord::update(&again, &named, None, &id, coord::Update { status: "progress".into(),
        note: Some("still mine".into()), ..Default::default() }).await.unwrap();
    assert_eq!(progress["renewed"], false, "{progress}");
    assert!(progress["warning"].as_str().unwrap().contains("lapses at"), "{progress}");
    let done = coord::update(&again, &named, None, &id, coord::Update { status: "completed".into(),
        note: Some("done after the restart".into()), tests: Some("restart test".into()), ..Default::default() }).await.unwrap();
    assert_eq!(done["status"], "completed");
    assert!(again.claims_of("thr_worker").await.iter().all(|c| c.id != id), "a finished claim is forgotten");
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(home.join(CLAIMS_FILE)).unwrap()).unwrap();
    assert!(!kept.to_string().contains(&id), "and gone from disk");
    again.close().await;
    let _ = again.fleet().close().await;
}

/// Each live session keeps one `Status` in `status` (PSP-SC-03), as its own agent; a session holding no task is offered
/// the open work that fits it at its stop, one hold per finished task (PSP-KG-06..09); the owner's orders on a session
/// reach the resident hosting it (PSP-CC-06); and `release` by path withdraws automatic reservations too.
#[tokio::test(flavor = "multi_thread")]
async fn sessions_report_status_keep_going_and_take_the_owners_orders() {
    use agentspaces::space::{Lease, Template};
    use agentspaces::wire::cbor::Map;
    use agentspaces_harness::Env;
    use agentspaces_harness::records::{Order, Status};
    use agentspaces_harness::resident::{coord, join, keep, orders, status, Resident, SessionRequest, Settings};

    let base = Scratch::new("resident-keep-going");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "keep"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let resident = std::sync::Arc::new(Resident::new(joined.fleet.clone(), joined.group_name, joined.source,
                                                     Settings::new(base.dir.join("h"))).unwrap());
    let repo = base.repo();
    let session = |harness: &str, id: &str| SessionRequest { harness: harness.into(), session_id: id.into(),
        cwd: Some(repo.clone()), ..Default::default() };
    let (author, _) = resident.register(session("cli", "author")).await.unwrap();
    let (k1, _) = resident.register(session("codex", "k1")).await.unwrap();
    let publish = |title: &'static str| {
        let (resident, author) = (resident.clone(), author.clone());
        async move {
            coord::publish(&resident, &author, coord::Publish { title: title.into(), brief: Some("b".into()),
                ..Default::default() }).await.unwrap()["id"].as_str().unwrap().to_string()
        }
    };
    let statuses = || {
        let resident = resident.clone();
        async move {
            resident.fleet().space("status").read_all_typed::<Status>(&Template::of::<Status>(), 20).await.unwrap()
                .into_iter().filter(|v| v.value().session.as_deref() == Some("k1")).collect::<Vec<_>>()
        }
    };

    // Status: the session says what it does; a claim replaces the entry; what it said holds until it says otherwise.
    let put = status::put(&resident, &k1, Some("working".into()), Some("reading the parser".into()), None, None).await.unwrap();
    assert_eq!(put["state"], "working");
    assert!(status::put(&resident, &k1, Some("busy".into()), None, None, None).await.is_err(), "one of the five states");
    let first = publish("Fix the parser").await;
    coord::claim(&resident, &k1, None, &first, None).await.unwrap();
    let now = statuses().await;
    assert_eq!(now.len(), 1, "one entry per session, replaced");
    assert_eq!(now[0].value().task.as_deref(), Some(first.as_str()));
    assert_eq!(now[0].value().note.as_deref(), Some("reading the parser"));
    assert_eq!(now[0].view().issuer(), k1.agent_id, "written as the session's agent");
    assert!(now[0].view().tags().get("auto").is_some(), "the resident's own write");
    let said = status::put(&resident, &k1, None, None, Some("the lexer".into()), None).await.unwrap();
    assert_eq!((said["note"].as_str(), said["next"].as_str()), (Some("reading the parser"), Some("the lexer")));
    let said = status::put(&resident, &k1, None, Some(String::new()), None, None).await.unwrap();
    assert!(said["note"].as_str().is_none_or(|n| n.starts_with("task:")), "an empty note clears it: {said}");
    assert!(statuses().await[0].view().tags().get("auto").is_none(), "status_put is the model's");

    // Keep going: a claim continues, once; a finished task lets the next stop offer fitting work, even while continuing.
    let second = publish("Write the lexer test").await;
    let held = keep::gate(&resident, &k1, false).await.expect("held back");
    assert!(held.contains(&format!("continue task {first}: Fix the parser")), "{held}");
    assert!(!held.to_lowercase().contains("then stop"), "{held}");
    assert!(keep::gate(&resident, &k1, false).await.is_none(), "no second hold without a finished task");
    assert!(keep::gate(&resident, &k1, true).await.is_none());
    status::write(&resident, "k1", status::Moment::Prompt).await;
    coord::update(&resident, &k1, None, &first, coord::Update { status: "completed".into(), note: Some("fixed".into()),
        ..Default::default() }).await.unwrap();
    let offer = keep::gate(&resident, &k1, true).await.expect("a finished task allows another hold");
    assert!(offer.contains("Write the lexer test") && offer.contains("task_claim"), "{offer}");
    assert!(keep::gate(&resident, &k1, false).await.is_none());
    let done = statuses().await;
    assert_eq!((done[0].value().state.as_str(), done[0].value().task.as_deref()), ("done", Some(first.as_str())),
               "the finished task, with no claim");

    // The owner's orders on a session: written to the inbox, taken once by the resident hosting the session.
    let inbox = resident.fleet().space("inbox");
    let order = |action: &str, request: &str, session: &str| Order { request: request.into(), action: action.into(),
        from: "the owner".into(), reason: None, minutes: 0, session: Some(session.into()) };
    let lease = Lease::parse("10m").unwrap();
    inbox.write(&order(Order::STOP, "k1", "k1"), lease, Map::new()).await.unwrap();
    inbox.write(&order(Order::NUDGE, "elsewhere", "elsewhere"), lease, Map::new()).await.unwrap();
    orders::carry_out(&resident).await;
    assert!(keep::state_of(&resident, "k1").await.off, "stopped by the owner");
    keep::finished(&resident, "k1").await;
    assert!(keep::gate(&resident, &k1, false).await.is_none(), "an owner's stop holds nothing back");
    keep::prompted(&resident, "k1").await;
    assert!(!keep::state_of(&resident, "k1").await.off, "until the next prompt");
    let left = inbox.read_all_typed::<Order>(&Template::of::<Order>(), 20).await.unwrap();
    assert_eq!(left.iter().map(|o| o.value().session.clone().unwrap()).collect::<Vec<_>>(), ["elsewhere"],
               "an order for a session hosted elsewhere is left; ours is taken");
    inbox.write(&order(Order::OFFER, &second, "k1"), lease, Map::new()).await.unwrap();
    orders::carry_out(&resident).await;
    assert_eq!(keep::state_of(&resident, "k1").await.offer.as_deref(), Some(second.as_str()));
    let offered = keep::gate(&resident, &k1, false).await.expect("the offer holds the stop");
    assert!(offered.contains("The owner offers this session"), "{offered}");
    orders::carry_out(&resident).await;
    assert!(keep::state_of(&resident, "k1").await.offer.is_none(), "an order is carried out once");

    // unclaim releases the session's claim; unlock withdraws its reservation, an automatic one included.
    coord::claim(&resident, &k1, None, &second, None).await.unwrap();
    inbox.write(&order(Order::UNCLAIM, &second, "k1"), lease, Map::new()).await.unwrap();
    orders::carry_out(&resident).await;
    assert!(resident.claims_of("k1").await.iter().all(|c| c.id != second), "unclaimed");
    assert!(coord::update(&resident, &k1, None, &second, coord::Update { status: "progress".into(), ..Default::default() })
        .await.is_err(), "the session no longer holds it");
    assert!(coord::auto_reserve(&resident, &k1, "src/parser.rs").await.is_none());
    let reservations = || {
        let resident = resident.clone();
        async move {
            resident.fleet().space("harness-reservations")
                .read_all_typed::<agentspaces_harness::records::Reservation>(&Template::of::<agentspaces_harness::records::Reservation>(), 20).await.unwrap()
                .into_iter().filter(|v| v.value().session == "k1").map(|v| v.view().entry_id().as_str().to_string())
                .collect::<Vec<_>>()
        }
    };
    let auto = reservations().await;
    assert_eq!(auto.len(), 1);
    inbox.write(&order(Order::UNLOCK, &auto[0], "k1"), lease, Map::new()).await.unwrap();
    orders::carry_out(&resident).await;
    assert!(reservations().await.is_empty(), "unlocked");

    // release by path: every reservation of the session on the file, the automatic one too.
    coord::auto_reserve(&resident, &k1, "src/lexer.rs").await;
    coord::reserve(&resident, &k1, "src/lexer.rs", Some("lexer".into()), None).await.unwrap();
    assert_eq!(reservations().await.len(), 2);
    let released = coord::release(&resident, &k1, None, Some("src/lexer.rs")).await.unwrap();
    assert_eq!(released["released"].as_array().unwrap().len(), 2, "{released}");
    assert!(reservations().await.is_empty());
    assert!(coord::release(&resident, &k1, None, Some("src/lexer.rs")).await.is_err(), "nothing left to release");
    assert!(coord::release(&resident, &k1, Some("x"), Some("src/lexer.rs")).await.is_err(), "one of id or path");

    // At most ten holds a day, however many tasks finish.
    let third = publish("Document the parser").await;
    let mut holds = 0;
    for _ in 0..14 {
        keep::finished(&resident, "k1").await;
        holds += usize::from(keep::gate(&resident, &k1, false).await.is_some());
    }
    assert!(holds >= 1 && holds < 14, "{third} offered {holds} times");
    assert_eq!(keep::state_of(&resident, "k1").await.holds, keep::DAILY_HOLDS, "at most ten a day");
    resident.close().await;
    let _ = resident.fleet().close().await;
}

/// `AGENTSPACES_KEEP_GOING=0`: no stop is held back to keep going.
#[tokio::test(flavor = "multi_thread")]
async fn keep_going_off_holds_nothing_back() {
    use agentspaces_harness::Env;
    use agentspaces_harness::resident::{coord, join, keep, Resident, SessionRequest, Settings};
    let base = Scratch::new("resident-keep-off");
    let env = Env::of([("HOME", base.dir.to_str().unwrap()), ("USER", "off"), ("AGENTSPACES_PWS", "off"),
                       ("AGENTSPACES_RESIDENT_LISTEN", "tcp://127.0.0.1:0")]);
    let joined = join::join(&base.dir.join("h"), &env, Duration::from_secs(30)).await.unwrap();
    let mut settings = Settings::new(base.dir.join("h"));
    settings.keep_going = false;
    let resident = Resident::new(joined.fleet.clone(), joined.group_name, joined.source, settings).unwrap();
    let (author, _) = resident.register(SessionRequest { harness: "cli".into(), session_id: "a".into(), ..Default::default() })
        .await.unwrap();
    let (worker, _) = resident.register(SessionRequest { harness: "codex".into(), session_id: "w".into(), ..Default::default() })
        .await.unwrap();
    coord::publish(&resident, &author, coord::Publish { title: "Open work".into(), brief: Some("b".into()), ..Default::default() })
        .await.unwrap();
    assert!(keep::gate(&resident, &worker, false).await.is_none());
    resident.close().await;
    let _ = resident.fleet().close().await;
}
