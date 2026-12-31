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

//! The `agentspaces` binary against a fake daemon on loopback: what each hook sends and prints, that a
//! hook fails open (no daemon, no token, bad input, a daemon that never answers), the MCP bridge's
//! headers and errors, and the commands' exit codes. No model, no network beyond loopback.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const TOKEN: &str = "test-token";
const BIN: &str = env!("CARGO_BIN_EXE_agentspaces");

/// One request the fake daemon saw.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Value,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// How the fake daemon answers: status, content type, body.
type Reply = Arc<dyn Fn(&Seen) -> (u16, &'static str, String) + Send + Sync>;

struct FakeDaemon {
    url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl FakeDaemon {
    async fn start(reply: Reply) -> FakeDaemon {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let reply = reply.clone();
                let log = log.clone();
                tokio::spawn(async move {
                    let mut buffer = Vec::new();
                    let mut chunk = [0u8; 8192];
                    let (head_end, length) = loop {
                        let Ok(n) = socket.read(&mut chunk).await else { return };
                        if n == 0 {
                            return;
                        }
                        buffer.extend_from_slice(&chunk[..n]);
                        if let Some(at) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&buffer[..at]).to_lowercase();
                            let length = head
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length:"))
                                .map_or(0, |v| v.trim().parse::<usize>().unwrap_or(0));
                            break (at + 4, length);
                        }
                    };
                    while buffer.len() < head_end + length {
                        let Ok(n) = socket.read(&mut chunk).await else { return };
                        if n == 0 {
                            return;
                        }
                        buffer.extend_from_slice(&chunk[..n]);
                    }
                    let head = String::from_utf8_lossy(&buffer[..head_end - 4]).into_owned();
                    let mut lines = head.split("\r\n");
                    let mut first = lines.next().unwrap_or("").split(' ');
                    let method = first.next().unwrap_or("").to_string();
                    let path = first.next().unwrap_or("").to_string();
                    let headers = lines
                        .filter_map(|l| l.split_once(':'))
                        .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
                        .collect();
                    let body = serde_json::from_slice(&buffer[head_end..head_end + length]).unwrap_or(Value::Null);
                    let seen = Seen { method, path, headers, body };
                    let (status, content_type, text) = reply(&seen);
                    log.lock().unwrap().push(seen);
                    if status == 0 {
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        return;
                    }
                    let response = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                        text.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                });
            }
        });
        FakeDaemon { url, seen }
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

/// Runs the binary with only these variables (and an empty home), feeding `stdin`.
async fn run(args: &[&str], stdin: &str, env: &[(&str, &str)]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let stdin = stdin.to_string();
    let env: Vec<(String, String)> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    tokio::task::spawn_blocking(move || {
        let home = std::env::temp_dir().join(format!("agentspaces-cli-test-{}", std::process::id()));
        let mut child = Command::new(BIN)
            .args(&args)
            .env_clear()
            .env("AGENTSPACES_HOME", &home)
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .envs(env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    })
    .await
    .unwrap()
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn context_reply() -> Reply {
    Arc::new(|seen: &Seen| match (seen.method.as_str(), seen.path.as_str()) {
        ("POST", "/harness/v1/sessions") => (200, "application/json", json!({"sessionId": seen.body["sessionId"],
            "harness": seen.body["harness"], "agent": "harness-x", "agentId": "p/harness-x", "created": true,
            "repo": null, "context": "AgentSpaces fleet context (group harness)"}).to_string()),
        _ => (200, "application/json", "{}".into()),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn session_start_registers_and_hands_over_the_context() {
    let daemon = FakeDaemon::start(context_reply()).await;
    for harness in ["claude-code", "codex"] {
        let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN),
                   ("AGENTSPACES_CAPABILITIES", "java, review"), ("AGENTSPACES_REPO", "git@x:a/b.git")];
        let (code, out, _) = run(&["hook", harness, "SessionStart"], &fixture(&format!("{harness}-SessionStart")), &env).await;
        assert_eq!(code, 0);
        let reply: Value = serde_json::from_str(out.trim()).unwrap();
        assert_eq!(reply["hookSpecificOutput"]["hookEventName"], "SessionStart");
        assert_eq!(reply["hookSpecificOutput"]["additionalContext"], "AgentSpaces fleet context (group harness)");
    }
    let seen = daemon.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path, "/harness/v1/sessions");
    assert_eq!(seen[0].header("authorization"), Some("Bearer test-token"));
    let body = &seen[0].body;
    let keys: Vec<&str> = body.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["harness", "sessionId", "cwd", "repo", "host", "capabilities", "source", "pids", "context"]);
    // The harness's processes, its parent first: here the test ran the hook.
    assert_eq!(body["pids"][0], json!(std::process::id()), "{body}");
    assert_eq!(body["harness"], "claude-code");
    assert_eq!(body["capabilities"], json!(["java", "review"]));
    assert_eq!(body["repo"], "git@x:a/b.git");
    assert_eq!(body["source"], "startup");
    assert_eq!(body["context"], true);
    assert!(body["host"].as_str().is_some_and(|h| !h.is_empty()));
    assert_eq!(seen[1].body["harness"], "codex");
}

#[tokio::test(flavor = "multi_thread")]
async fn session_end_escapes_the_id_and_prints_nothing() {
    let daemon = FakeDaemon::start(context_reply()).await;
    let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN)];
    let (code, out, _) = run(&["hook", "claude-code", "SessionEnd"], r#"{"session_id":"s/1"}"#, &env).await;
    assert_eq!((code, out.as_str()), (0, ""));
    let seen = daemon.seen();
    assert_eq!(seen[0].method, "DELETE");
    assert_eq!(seen[0].path, "/harness/v1/sessions/s%2F1");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_session_registers_again_and_the_report_is_resent() {
    let unknown = Arc::new(Mutex::new(true));
    let reply: Reply = Arc::new(move |seen: &Seen| {
        if seen.path.ends_with("/activity") {
            let mut first = unknown.lock().unwrap();
            if *first {
                *first = false;
                return (404, "application/json", r#"{"error":"unknown session"}"#.into());
            }
            return (200, "application/json", json!({"overlaps": [{"path": "src/Upload.java", "harness": "codex",
                "session": "thr_123", "agent": "harness-codex-thr123", "since": "now"}]}).to_string());
        }
        (200, "application/json", "{}".into())
    });
    let daemon = FakeDaemon::start(reply).await;
    let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN)];
    let (code, out, _) = run(&["hook", "claude-code", "PreToolUse"], &fixture("claude-code-PreToolUse-Edit"), &env).await;
    assert_eq!(code, 0);
    let reply: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(reply["hookSpecificOutput"]["hookEventName"], "PreToolUse");
    assert!(reply["hookSpecificOutput"]["additionalContext"].as_str().unwrap()
        .contains("src/Upload.java is also being edited by codex session thr_123"));
    let seen = daemon.seen();
    let calls: Vec<String> = seen.iter().map(|s| format!("{} {}", s.method, s.path)).collect();
    let activity = "/harness/v1/sessions/6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d/activity";
    // Then the data cache (D14): the file as it is before the edit, named by path; the resident reads it.
    let cache = "/harness/v1/sessions/6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d/cache";
    assert_eq!(calls, [format!("POST {activity}"), "POST /harness/v1/sessions".into(), format!("POST {activity}"),
                       format!("POST {cache}")]);
    assert_eq!(seen[3].body["kind"], "source");
    assert!(seen[3].body["path"].as_str().is_some_and(|p| p.ends_with("Upload.java")), "{}", seen[3].body);
    assert!(seen[3].body.get("text").is_none(), "the hook names the file; it sends no content");
    assert_eq!(seen[1].body["source"], "resume");
    assert!(seen[1].body.get("context").is_none(), "a re-registration asks for no context");
    assert_eq!(seen[0].body["kind"], "edit");
    assert!(seen[0].body.get("text").and_then(Value::as_str).is_some_and(|t| t.starts_with("edit +")));
}

#[tokio::test(flavor = "multi_thread")]
async fn live_off_sends_a_heartbeat_only() {
    let daemon = FakeDaemon::start(context_reply()).await;
    let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN), ("AGENTSPACES_LIVE", "0")];
    let (code, out, _) = run(&["hook", "codex", "UserPromptSubmit"], &fixture("codex-UserPromptSubmit"), &env).await;
    assert_eq!((code, out.as_str()), (0, ""));
    assert_eq!(daemon.seen()[0].body, json!({"kind": "heartbeat"}));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hook_fails_open() {
    let daemon = FakeDaemon::start(context_reply()).await;
    let start = fixture("claude-code-SessionStart");
    let down = [("AGENTSPACES_URL", "http://127.0.0.1:9"), ("AGENTSPACES_TOKEN", TOKEN)];
    assert_eq!(run(&["hook", "claude-code", "SessionStart"], &start, &down).await, (0, String::new(), String::new()));
    assert_eq!(run(&["hook", "codex", "Stop"], &fixture("codex-Stop"), &down).await.1, "{}\n");
    let up = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN)];
    let no_token = [("AGENTSPACES_URL", daemon.url.as_str())];
    assert_eq!(run(&["hook", "claude-code", "SessionStart"], &start, &no_token).await.1, "");
    for bad in ["not json", "[1,2]", r#"{"cwd":"/w"}"#] {
        assert_eq!(run(&["hook", "claude-code", "SessionStart"], bad, &up).await, (0, String::new(), String::new()));
        assert_eq!(run(&["hook", "codex", "Stop"], bad, &up).await.1, "{}\n");
    }
    assert_eq!(run(&["hook", "claude-code", "Notification"], &start, &up).await.1, "");
    assert_eq!(run(&["hook", "gemini", "SessionStart"], &start, &up).await.1, "");
    let (code, _, err) = run(&["hook"], "", &up).await;
    assert_eq!(code, 0, "a hook never fails its harness");
    assert!(err.starts_with("usage:"));
    assert!(daemon.seen().is_empty(), "nothing reached the daemon: {:?}", daemon.seen());
}

/// A daemon that accepts and never answers holds a hook no longer than its budget. Goal: the hook
/// returns within its 300 ms budget plus process start; typical 310 to 320 ms on a laptop (measured
/// 2026-11-26); out of bounds past 1,500 ms. The first launch in a test process costs about 300 ms
/// more on macOS, so a `--version` run warms it first and prints that baseline.
#[tokio::test(flavor = "multi_thread")]
async fn a_silent_daemon_holds_a_hook_no_longer_than_its_budget() {
    let daemon = FakeDaemon::start(Arc::new(|_: &Seen| (0, "", String::new()))).await;
    let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN),
               ("AGENTSPACES_HOOK_BUDGET_MS", "300")];
    let warm = Instant::now();
    run(&["--version"], "", &env).await;
    eprintln!("baseline: --version in {} ms", warm.elapsed().as_millis());
    let started = Instant::now();
    let (code, out, _) = run(&["hook", "codex", "Stop"], &fixture("codex-Stop"), &env).await;
    let elapsed = started.elapsed();
    eprintln!("measured: hook against a silent daemon, budget 300 ms, returned in {} ms", elapsed.as_millis());
    assert_eq!((code, out.as_str()), (0, "{}\n"));
    assert!(elapsed >= Duration::from_millis(300), "the hook waited for its budget: {elapsed:?}");
    assert!(elapsed < Duration::from_millis(1_500), "out of bounds: {elapsed:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_mcp_bridge_names_its_caller_and_answers_every_request() {
    let reply: Reply = Arc::new(|seen: &Seen| match seen.body["method"].as_str() {
        Some("echo") => (200, "text/event-stream", format!("event: message\ndata: {}\n\n", json!({"jsonrpc": "2.0",
            "id": seen.body["id"], "result": {"harness": seen.header("x-agentspaces-harness"),
            "project": seen.header("x-agentspaces-project"), "client": seen.header("x-agentspaces-client")}}))),
        Some("refuse") => (401, "application/json", r#"{"error":"bad token"}"#.into()),
        Some("rpc-error") => (400, "application/json", r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"no"}}"#.into()),
        _ => (202, "application/json", String::new()),
    });
    let daemon = FakeDaemon::start(reply).await;
    let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN), ("CLAUDE_PROJECT_DIR", "/w/café")];
    let input = [
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "",
        r#"{"jsonrpc":"2.0","id":1,"method":"echo"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"refuse"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"rpc-error"}"#,
        "not json",
    ]
    .join("\r\n");
    let (code, out, _) = run(&["mcp", "--harness", "claude-code"], &(input + "\n"), &env).await;
    assert_eq!(code, 0);
    let lines: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 4, "{out}");
    assert_eq!(lines[0]["result"]["harness"], "claude-code");
    assert_eq!(lines[0]["result"]["project"], "/w/café", "a non-ASCII path crosses the header as UTF-8");
    assert!(lines[0]["result"]["client"].as_str().is_some_and(|c| c.parse::<u32>().is_ok()));
    assert_eq!(lines[1], json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -32000,
        "message": "AgentSpaces daemon answered 401: bad token"}}));
    assert_eq!(lines[2], json!({"jsonrpc": "2.0", "id": 3, "error": {"code": -32600, "message": "no"}}));
    assert_eq!(lines[3]["error"]["code"], -32700);
    assert_eq!(daemon.seen().len(), 4);
    assert_eq!(daemon.seen()[0].header("accept"), Some("application/json, text/event-stream"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_commands_exit_codes() {
    let reply: Reply = Arc::new(|seen: &Seen| match seen.path.as_str() {
        "/harness/v1/status" => (200, "application/json", json!({"peer": "p1", "group": "harness", "members": 0,
            "sessions": [{"harness": "codex", "sessionId": "thr_123", "agent": "harness-codex-thr123", "repo": "r"},
                         {"harness": "claude-code", "sessionId": "s", "agent": "a", "repo": null}]}).to_string()),
        _ => (200, "application/json", json!({"echo": seen.body, "path": seen.path}).to_string()),
    });
    let daemon = FakeDaemon::start(reply).await;
    let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN)];

    let (code, out, _) = run(&["note", "put", "--title", "T", "--tags", "a,b"], "", &env).await;
    assert_eq!(code, 0);
    let written: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(written["echo"]["harness"], "cli");
    assert_eq!(written["echo"]["tags"], json!(["a", "b"]));
    assert_eq!(written["echo"]["text"], Value::Null);
    assert!(out.starts_with("{\n  \""), "indented JSON: {out}");

    let (code, out, _) = run(&["note", "search", "flaky upload", "--limit", "3"], "", &env).await;
    assert_eq!(code, 0);
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["path"], "/harness/v1/notes?q=flaky+upload&limit=3");
    assert_eq!(run(&["note", "put"], "", &env).await.0, 2);
    assert_eq!(run(&["note", "get"], "", &env).await.0, 2);
    assert_eq!(run(&["peers"], "", &[("AGENTSPACES_URL", "http://127.0.0.1:9"), ("AGENTSPACES_TOKEN", TOKEN)]).await.0, 1);

    let (code, out, _) = run(&["daemon", "status"], "", &env).await;
    assert_eq!(code, 0);
    assert_eq!(out, format!("resident {}\npeer     p1\ngroup    harness (0 other members)\nsessions 2\n  \
        codex thr_123 as harness-codex-thr123 in r\n  claude-code s as a\n", daemon.url));
    assert_eq!(serde_json::from_str::<Value>(&run(&["daemon", "status", "--json"], "", &env).await.1).unwrap()["group"],
               "harness");
    let (code, _, err) = run(&["daemon", "status"], "", &[("AGENTSPACES_URL", "http://127.0.0.1:9"), ("AGENTSPACES_TOKEN", TOKEN)]).await;
    assert_eq!(code, 1);
    assert!(err.starts_with("agentspaces: the resident at http://127.0.0.1:9 is not answering:"));
    assert_eq!(run(&["status", "--json"], "", &env).await.0, 0, "the new name");

    assert_eq!(run(&[], "", &env).await.0, 0);
    assert_eq!(run(&["help"], "", &env).await.0, 0);
    assert_eq!(run(&["bogus"], "", &env).await.0, 2);
    assert_eq!(run(&["live", "bogus"], "", &env).await.0, 2);
    assert_eq!(run(&["--version"], "", &env).await.1, format!("{}\n", env!("CARGO_PKG_VERSION")));
    assert!(run(&["daemon", "token-file"], "", &env).await.1.trim_end().ends_with("/token"));
}

/// `join-request` posts this resident's key, prints the code the workspace shows, waits for the owner,
/// and keeps the credential owner-only in the keystore; a code that is not this key's is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_join_request_prints_the_code_waits_and_keeps_the_credential() {
    use base64::Engine as _;
    let polls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = polls.clone();
    let workspace = FakeDaemon::start(Arc::new(move |seen: &Seen| {
        if seen.method == "POST" && seen.path == "/pws/join/requests" {
            let key = base64::engine::general_purpose::STANDARD
                .decode(seen.body["publicKey"].as_str().unwrap_or_default())
                .unwrap_or_default();
            let code = agentspaces_bootstrap::join_request::verification_code(&key);
            return (202, "application/json", json!({"id": "r1", "code": code, "status": "pending"}).to_string());
        }
        if seen.method == "GET" && seen.path == "/pws/join/requests/r1" {
            if counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                return (200, "application/json", json!({"id": "r1", "status": "pending"}).to_string());
            }
            return (200, "application/json", json!({"id": "r1", "status": "approved", "credential": "c1:Y3JlZA=="}).to_string());
        }
        (404, "application/json", "{}".into())
    }))
    .await;
    let home = std::env::temp_dir().join(format!("agentspaces-join-request-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let home_text = home.to_string_lossy().into_owned();
    let (code, out, err) = run(
        &["join-request", &workspace.url, "--group", "aspace://zGroup1", "--name", "laptop", "--wait", "20"],
        "",
        &[("AGENTSPACES_HOME", &home_text)],
    )
    .await;
    assert_eq!(code, 0, "{out}{err}");
    let posted = workspace.seen.lock().unwrap().iter().find(|s| s.method == "POST").cloned().unwrap();
    assert_eq!(posted.body["group"], "aspace://zGroup1");
    assert_eq!(posted.body["name"], "laptop");
    assert!(out.contains("Verification code: "), "{out}");
    let file = home.join("keys").join("credentials").join("zGroup1");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "c1:Y3JlZA==");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }

    let liar = FakeDaemon::start(Arc::new(|_: &Seen| {
        (202, "application/json", json!({"id": "r2", "code": "AAA-AAA", "status": "pending"}).to_string())
    }))
    .await;
    let (code, _, err) = run(&["join-request", &liar.url, "--group", "zGroup2"], "", &[("AGENTSPACES_HOME", &home_text)]).await;
    assert_eq!(code, 1);
    assert!(err.contains("do not approve it"), "{err}");
    assert!(!home.join("keys").join("credentials").join("zGroup2").exists());
    let (code, _, _) = run(&["join-request", &liar.url], "", &[("AGENTSPACES_HOME", &home_text)]).await;
    assert_eq!(code, 2, "no group is a usage error");
    let _ = std::fs::remove_dir_all(&home);
}

/// Claude Code's Stop: the resident's gate becomes `{"decision": "block", "reason": ...}`; Claude Code's
/// `stop_hook_active` travels to the resident; and `AGENTSPACES_STOP_NOTE=0` turns the gate off.
#[tokio::test(flavor = "multi_thread")]
async fn the_stop_hook_blocks_when_the_resident_holds_the_session_back() {
    let daemon = FakeDaemon::start(Arc::new(|seen: &Seen| {
        if seen.path.ends_with("/activity") {
            return (200, "application/json", json!({"shared": true, "overlaps": [], "stopGate": "leave a note"}).to_string());
        }
        (200, "application/json", "{}".into())
    }))
    .await;
    let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN)];
    let payload = json!({"session_id": "s1", "cwd": "/tmp", "last_assistant_message": "done", "stop_hook_active": true}).to_string();
    let (code, out, _) = run(&["hook", "claude-code", "Stop"], &payload, &env).await;
    assert_eq!(code, 0);
    let answer: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(answer["decision"], "block");
    assert_eq!(answer["reason"], "leave a note");
    let sent = daemon.seen.lock().unwrap().iter().find(|s| s.path.ends_with("/activity")).cloned().unwrap();
    assert_eq!(sent.body["stopHookActive"], true, "the resident decides with Claude Code's flag");
    let off: Vec<(&str, &str)> = env.iter().copied().chain([("AGENTSPACES_STOP_NOTE", "0")]).collect();
    let (code, out, _) = run(&["hook", "claude-code", "Stop"], &payload, &off).await;
    assert_eq!((code, out.trim()), (0, ""), "turned off");
}

/// `agentspaces codex install|status|uninstall` against a home that already has Codex settings of its own:
/// they are kept and backed up, ours are added once, status reports all three parts, and uninstall takes
/// back only ours.
#[tokio::test(flavor = "multi_thread")]
async fn codex_install_merges_into_the_users_files_and_uninstall_takes_back_only_ours() {
    let home = std::env::temp_dir().join(format!("agentspaces-codex-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let codex = home.join(".codex");
    std::fs::create_dir_all(&codex).unwrap();
    let theirs = r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "notify-send done"}]}]}}"#;
    std::fs::write(codex.join("hooks.json"), theirs).unwrap();
    std::fs::write(codex.join("config.toml"), "model = \"gpt-5\"\n").unwrap();
    let h = home.to_string_lossy().into_owned();
    let env = [("HOME", h.as_str()), ("AGENTSPACES_BIN", "/opt/agentspaces/bin/agentspaces")];

    let (code, out, err) = run(&["codex", "install", "--dry-run"], "", &env).await;
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("would update"), "{out}");
    assert_eq!(std::fs::read_to_string(codex.join("hooks.json")).unwrap(), theirs, "a dry run writes nothing");

    let (code, out, err) = run(&["codex", "install"], "", &env).await;
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("/hooks"), "it says to trust the hooks: {out}");
    let hooks: Value = serde_json::from_str(&std::fs::read_to_string(codex.join("hooks.json")).unwrap()).unwrap();
    assert_eq!(hooks["hooks"]["Stop"].as_array().unwrap().len(), 2, "theirs kept, ours added");
    assert_eq!(hooks["hooks"]["SessionStart"][0]["matcher"], "startup|resume|clear|compact");
    let config = std::fs::read_to_string(codex.join("config.toml")).unwrap();
    assert!(config.starts_with("model = \"gpt-5\"") && config.contains("[mcp_servers.agentspaces]"), "{config}");
    assert!(config.contains("default_tools_approval_mode = \"approve\""), "the server's tools run without a prompt: {config}");
    // By full path, so a Codex whose PATH leaves out the binary's folder still starts them.
    assert!(config.contains("command = \"/opt/agentspaces/bin/agentspaces\""), "{config}");
    assert_eq!(hooks["hooks"]["SessionStart"][0]["hooks"][0]["command"], "/opt/agentspaces/bin/agentspaces hook codex SessionStart");
    assert!(home.join(".agents/skills/agentspaces-coordinate/SKILL.md").is_file());
    assert_eq!(std::fs::read_to_string(codex.join("hooks.json.agentspaces-backup")).unwrap(), theirs, "backed up first");
    let (code, out, _) = run(&["codex", "status"], "", &env).await;
    assert_eq!(code, 0, "{out}");
    run(&["codex", "install"], "", &env).await;
    let again: Value = serde_json::from_str(&std::fs::read_to_string(codex.join("hooks.json")).unwrap()).unwrap();
    assert_eq!(again, hooks, "installing again changes nothing");

    let (code, _, err) = run(&["codex", "uninstall"], "", &env).await;
    assert_eq!(code, 0, "{err}");
    let left: Value = serde_json::from_str(&std::fs::read_to_string(codex.join("hooks.json")).unwrap()).unwrap();
    assert_eq!(left["hooks"]["Stop"][0]["hooks"][0]["command"], "notify-send done");
    assert_eq!(left["hooks"].as_object().unwrap().len(), 1, "only theirs is left");
    assert_eq!(std::fs::read_to_string(codex.join("config.toml")).unwrap().trim_end(), "model = \"gpt-5\"");
    assert!(!home.join(".agents/skills/agentspaces-coordinate").exists());
    assert_eq!(run(&["codex", "status"], "", &env).await.0, 1);
    let _ = std::fs::remove_dir_all(&home);
}

/// Codex's Stop: a held-back session gets Codex's block shape; with nothing to say it prints `{}`.
#[tokio::test(flavor = "multi_thread")]
async fn the_codex_stop_hook_blocks_with_codex_json_and_is_quiet_otherwise() {
    let gate = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let g = gate.clone();
    let daemon = FakeDaemon::start(Arc::new(move |seen: &Seen| {
        if seen.path.ends_with("/activity") && g.load(std::sync::atomic::Ordering::SeqCst) {
            return (200, "application/json", json!({"shared": true, "overlaps": [], "stopGate": "leave a note"}).to_string());
        }
        (200, "application/json", json!({"shared": true, "overlaps": []}).to_string())
    }))
    .await;
    let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN)];
    let payload = json!({"session_id": "thr_1", "cwd": "/tmp", "turn_id": "t1", "last_assistant_message": "done",
                         "stop_hook_active": false}).to_string();
    let (_, out, _) = run(&["hook", "codex", "Stop"], &payload, &env).await;
    let answer: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!((answer["decision"].as_str(), answer["reason"].as_str()), (Some("block"), Some("leave a note")));
    gate.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(run(&["hook", "codex", "Stop"], &payload, &env).await.1, "{}\n");
}

/// Native output is not the Claude protocol; the adapter asks the same local resident for its services.
#[tokio::test(flavor = "multi_thread")]
async fn antigravity_native_context_edits_stop_and_recovery() {
    let daemon = FakeDaemon::start(Arc::new(|seen: &Seen| {
        if seen.path == "/harness/v1/sessions" {
            assert_eq!(seen.body["harness"], "antigravity");
            assert_eq!(seen.body["sessionId"], "antigravity-native-one");
            assert_eq!(seen.body["cwd"], "/work/project");
            return (201,"application/json","{}".into());
        }
        if seen.path.ends_with("/context") {return (200,"application/json",json!({"context":"Fleet context: data from other agents"}).to_string());}
        if seen.path.ends_with("/stop") {return (200,"application/json",json!({"stopGate":"Leave a note"}).to_string());}
        if seen.path.ends_with("/activity") {return (200,"application/json",json!({"fileContext":"Read note n1 before editing"}).to_string());}
        (404,"application/json","{}".into())
    })).await;
    let env = [("AGENTSPACES_URL",daemon.url.as_str()),("AGENTSPACES_TOKEN",TOKEN)];
    let p = json!({"conversationId":"native-one","cwd":"/work/project","workspacePaths":["/other","/work/project"]});
    let (code,out,_) = run(&["hook","antigravity","SessionStart"],&p.to_string(),&env).await;
    assert_eq!(code,0);
    let out: Value=serde_json::from_str(out.trim()).unwrap();
    assert!(out["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap().contains("Fleet context"));
    assert!(out.get("hookSpecificOutput").is_none());
    let mut edit = p.clone();edit["toolCall"]=json!({"name":"write_file","args":{"Path":"src/test.rs","Content":"private content"}});
    let (_,out,_) = run(&["hook","antigravity","PreToolUse"],&edit.to_string(),&env).await;
    let out:Value=serde_json::from_str(out.trim()).unwrap();assert_eq!(out["decision"],"allow");
    assert!(out["reason"].as_str().unwrap().contains("n1"));
    assert!(daemon.seen().iter().any(|s| s.body["kind"]=="edit" && s.body["paths"]==json!(["src/test.rs"])));
    assert!(!daemon.seen().iter().any(|s| s.body.to_string().contains("private content")));
    let mut stop=p.clone();stop["fullyIdle"]=json!(true);stop["continuationActive"]=json!(false);stop["terminationReason"]=json!("NO_TOOL_CALL");
    let (_,out,_) = run(&["hook","antigravity","Stop"],&stop.to_string(),&env).await;
    assert_eq!(serde_json::from_str::<Value>(out.trim()).unwrap()["decision"],"continue");
    stop["terminationReason"]=json!("USER_CANCELED");
    let (_,out,_) = run(&["hook","antigravity","Stop"],&stop.to_string(),&env).await;
    assert_eq!(serde_json::from_str::<Value>(out.trim()).unwrap()["decision"],"stop");
    assert!(daemon.seen().iter().filter(|s|s.path.ends_with("/stop")).any(|s|s.body["allowReminder"]==false));
    let env_off = [("AGENTSPACES_URL",daemon.url.as_str()),("AGENTSPACES_TOKEN",TOKEN),("AGENTSPACES_LIVE","0")];
    let count=daemon.seen().len();
    run(&["hook","antigravity","PreToolUse"],&edit.to_string(),&env_off).await;
    assert!(daemon.seen()[count..].iter().all(|s|s.body["kind"]!="edit"));
    // 404 after a resident restart must re-register, not become a permanently silent hook.
    let recovery = FakeDaemon::start(Arc::new(|seen: &Seen| {
        if seen.path.ends_with("/activity") {
            return (404,"application/json","{}".into());
        }
        (201,"application/json","{}".into())
    })).await;
    run(&["hook","antigravity","PostInvocation"],&p.to_string(),&[("AGENTSPACES_URL",recovery.url.as_str()),("AGENTSPACES_TOKEN",TOKEN)]).await;
    assert_eq!(recovery.seen().iter().filter(|s|s.path=="/harness/v1/sessions").count(),1);
}

#[tokio::test(flavor = "multi_thread")]
async fn antigravity_quiet_failures_and_setup_dry_run() {
    for event in agentspaces_antigravity::EVENTS {
        let (code,out,_) = run(&["hook","antigravity",event],"not json",&[("AGENTSPACES_AUTOSTART","0")]).await;
        assert_eq!(code,0);assert_eq!(out.trim(),agentspaces_antigravity::quiet(event));
    }
    let (code,out,_) = run(&["antigravity","install","--dry-run"],"",&[]).await;
    assert_eq!(code,0);assert!(out.contains("would stage"));
    let (code,_,_) = run(&["antigravity","install","--unknown"],"",&[]).await;assert_eq!(code,2);
}

#[tokio::test(flavor="multi_thread")]
async fn grok_native_recovery_compaction_opt_out_and_quiet_failures() {
    let recovery=FakeDaemon::start(Arc::new(|seen:&Seen| {
        if seen.path.ends_with("/activity") && seen.body["kind"]!="compact" {return (404,"application/json","{}".into());}
        (201,"application/json","{}".into())
    })).await;
    let env=[("AGENTSPACES_URL",recovery.url.as_str()),("AGENTSPACES_TOKEN",TOKEN)];
    let p=json!({"sessionId":"restart","cwd":"/work/repo"});
    let (code,out,_)=run(&["hook","grok","PostCompact"],&p.to_string(),&env).await;assert_eq!(code,0);assert!(out.trim().is_empty());
    let seen=recovery.seen();let registered=seen.iter().find(|s|s.path=="/harness/v1/sessions").unwrap();assert_eq!(registered.body["harness"],"grok");assert_eq!(registered.body["sessionId"],"grok-restart");
    let off=[("AGENTSPACES_URL",recovery.url.as_str()),("AGENTSPACES_TOKEN",TOKEN),("AGENTSPACES_LIVE","0")];
    run(&["hook","grok","PreCompact"],&p.to_string(),&off).await;assert!(recovery.seen().iter().any(|s|s.body["kind"]=="compact"));
    for event in agentspaces_grok::EVENTS {let (code,out,_)=run(&["hook","grok",event],"bad json",&[("AGENTSPACES_AUTOSTART","0")]).await;assert_eq!(code,0);assert_eq!(out.trim(),agentspaces_grok::quiet(event));}
    let (code,out,_)=run(&["grok","install","--dry-run"],"",&[]).await;assert_eq!(code,0);assert!(out.contains("no files"));
    assert_eq!(run(&["grok","install","--unknown"],"",&[]).await.0,2);
}

/// `agentspaces ask` posts a request to the resident's inbox route; `agentspaces inbox` lists the open requests and
/// the answers (srad/developer-tools/pws-inbox.md IO-03).
#[tokio::test(flavor = "multi_thread")]
async fn ask_issues_a_request_and_inbox_lists_requests_and_answers() {
    let reply: Reply = Arc::new(|seen: &Seen| match (seen.method.as_str(), seen.path.as_str()) {
        ("GET", "/harness/v1/inbox") => (200, "application/json", json!({
            "requests": [{"id": "t-1", "title": "Explain the stall", "state": "bidding", "bids": [{"harness": "codex"}]}],
            "responses": [{"request": "t-0", "title": "Add retry", "state": "verified", "by": "harness-codex-1",
                           "answer": "Retries 5xx three times.\nMore."}]}).to_string()),
        _ => (200, "application/json", json!({"echo": seen.body, "path": seen.path}).to_string()),
    });
    let daemon = FakeDaemon::start(reply).await;
    let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN)];

    let (code, out, _) = run(&["ask", "Explain the stall", "--criteria", "names the cause", "--kind", "answer",
        "--window", "5m", "--from", "the owner"], "", &env).await;
    assert_eq!(code, 0);
    let sent: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(sent["path"], "/harness/v1/inbox");
    assert_eq!(sent["echo"]["title"], "Explain the stall");
    assert_eq!(sent["echo"]["acceptance"], "names the cause");
    assert_eq!(sent["echo"]["kind"], "answer");
    assert_eq!(sent["echo"]["window"], "5m");
    assert_eq!(sent["echo"]["from"], "the owner");
    assert!(sent["echo"]["project"].is_string(), "the request names the directory it was asked from");
    assert_eq!(run(&["ask"], "", &env).await.0, 2, "a title is required");

    let (code, out, _) = run(&["inbox"], "", &env).await;
    assert_eq!(code, 0);
    assert!(out.contains("bidding    1  bids  Explain the stall  (t-1)"), "{out}");
    assert!(out.contains("verified   Add retry  by harness-codex-1  (t-0)"), "{out}");
    assert!(out.contains("Retries 5xx three times.") && !out.contains("More."), "the answer's first line: {out}");

    // An owner's action on a request (pws-inbox.md §3.8, IO-20): an order to the resident.
    let (code, out, _) = run(&["inbox", "extend", "t-1", "--minutes", "15", "--reason", "nobody bid", "--from", "al"],
        "", &env).await;
    assert_eq!(code, 0);
    let sent: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(sent["path"], "/harness/v1/inbox/t-1/extend");
    assert_eq!(sent["echo"]["minutes"], 15);
    assert_eq!(sent["echo"]["reason"], "nobody bid");
    assert_eq!(sent["echo"]["from"], "al");
    assert_eq!(run(&["inbox", "cancel"], "", &env).await.0, 2, "an action needs the request's id");
    assert_eq!(run(&["inbox", "extend", "t-1", "--minutes", "soon"], "", &env).await.0, 2, "minutes are a number");
}

/// `agentspaces workers enable|disable` keep the headless workers' settings in the home's workers.json, and
/// `agentspaces workers` lists what the resident says they do (srad/developer-tools/pws-inbox.md IO-07).
#[tokio::test(flavor = "multi_thread")]
async fn workers_are_enabled_and_disabled_per_harness_and_listed() {
    let home = std::env::temp_dir().join(format!("agentspaces-workers-{}", std::process::id()));
    let repo = home.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let reply: Reply = Arc::new(|seen: &Seen| match seen.path.as_str() {
        "/harness/v1/workers" => (200, "application/json", json!({"workers": [{"harness": "codex", "enabled": true,
            "repos": ["/src/app"], "max": 1, "running": 1, "runsToday": 3}]}).to_string()),
        _ => (404, "application/json", json!({"error": "no"}).to_string()),
    });
    let daemon = FakeDaemon::start(reply).await;
    let env = [("AGENTSPACES_URL", daemon.url.as_str()), ("AGENTSPACES_TOKEN", TOKEN),
               ("AGENTSPACES_HOME", home.to_str().unwrap())];

    let (code, out, _) = run(&["workers", "enable", "codex", "--repo", repo.to_str().unwrap(), "--allow", "cargo test",
        "--max", "2"], "", &env).await;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("codex worker on") && out.contains("cargo test"), "{out}");
    let config: Value = serde_json::from_str(&std::fs::read_to_string(home.join("workers.json")).unwrap()).unwrap();
    assert_eq!(config["harnesses"]["codex"]["enabled"], true);
    assert_eq!(config["harnesses"]["codex"]["max"], 2);
    assert_eq!(config["harnesses"]["codex"]["allow"], json!(["cargo test"]));
    assert_eq!(config["harnesses"]["codex"]["repos"], json!([std::fs::canonicalize(&repo).unwrap().display().to_string()]));

    let (code, _, _) = run(&["workers", "disable", "codex"], "", &env).await;
    assert_eq!(code, 0);
    let config: Value = serde_json::from_str(&std::fs::read_to_string(home.join("workers.json")).unwrap()).unwrap();
    assert_eq!(config["harnesses"]["codex"]["enabled"], false, "disabled, its settings kept");
    assert_eq!(config["harnesses"]["codex"]["allow"], json!(["cargo test"]));
    assert_eq!(run(&["workers", "enable", "cursor"], "", &env).await.0, 2, "only the four harnesses");

    let (code, out, _) = run(&["workers"], "", &env).await;
    assert_eq!(code, 0);
    assert!(out.contains("codex") && out.contains("running 1") && out.contains("runs today 3"), "{out}");
    let _ = std::fs::remove_dir_all(&home);
}
