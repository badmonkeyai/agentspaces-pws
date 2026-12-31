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

//! `agentspaces mcp` (agentspaces-harness.md D3): the stdio MCP server a harness launches, bridged to
//! the daemon's MCP server over HTTP. Each newline-delimited JSON-RPC message on stdin is posted to the
//! daemon; its answer goes to stdout, one message per line. The bridge adds who is calling: the
//! harness, the project directory when it is known (`--project`, `AGENTSPACES_PROJECT`, or Claude
//! Code's `CLAUDE_PROJECT_DIR`), and its parent process, so the daemon writes as that session's agent.
//! A request the daemon cannot answer gets a JSON-RPC error, so the harness never waits on it.
//!
//! A resident that is restarting (a hot deploy, srad/developer-tools/pws-sfs-planner.md §3.12) is waited for: while
//! nothing listens, the bridge tries again with a short backoff for up to `AGENTSPACES_BRIDGE_WAIT` (30 s) before it
//! answers the failure (PSP-HD-03). And the bridge names the session the resident credited its calls to
//! (`x-agentspaces-session`), so a restarted resident registers that session from the bridge's headers at its first
//! call (PSP-HD-04).

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use crate::client::describe;
use crate::config::{DaemonEndpoint, Env};

/// Who the bridge speaks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeOptions {
    pub harness: String,
    pub project: Option<String>,
    pub client: Option<String>,
    pub path: String,
    pub timeout: Duration,
    /// How long a message waits for a resident that does not answer (restarting, or starting) before it fails.
    pub wait: Duration,
}

/// How long a bridge waits for its resident by default (`AGENTSPACES_BRIDGE_WAIT`).
pub const DEFAULT_WAIT: Duration = Duration::from_secs(30);
/// The longest pause between two tries.
const MAX_PAUSE: Duration = Duration::from_secs(2);

impl Default for BridgeOptions {
    fn default() -> Self {
        BridgeOptions {
            harness: "mcp".into(),
            project: None,
            client: None,
            path: "/mcp".into(),
            timeout: Duration::from_secs(60),
            wait: DEFAULT_WAIT,
        }
    }
}

/// The value after the first `name` among the arguments.
pub fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).map(String::as_str)
}

/// The bridge's directory as its project, unless it is a plugin's own folder (its manifest and MCP configuration
/// beside each other): Antigravity starts MCP servers there (observed, agy 1.5.30), and taking it for the project
/// would attribute every call to no session.
fn project_dir(dir: &std::path::Path) -> Option<String> {
    let plugin = dir.join("plugin.json").is_file() && dir.join("mcp_config.json").is_file();
    (!plugin).then(|| dir.to_string_lossy().into_owned())
}

/// The bridge's options from its arguments and environment.
pub fn bridge_options(args: &[String], env: &Env) -> BridgeOptions {
    let project = flag(args, "--project")
        .or_else(|| env.get("AGENTSPACES_PROJECT"))
        .or_else(|| env.get("CLAUDE_PROJECT_DIR"))
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        // A harness launches its MCP server in the project's directory (Claude Code passes no
        // CLAUDE_PROJECT_DIR to it); Antigravity launches it in the plugin's own folder, which is no project.
        .or_else(|| std::env::current_dir().ok().and_then(|d| project_dir(&d)));
    BridgeOptions {
        harness: flag(args, "--harness")
            .or_else(|| env.get("AGENTSPACES_HARNESS"))
            .unwrap_or("mcp")
            .to_string(),
        project,
        client: parent_pid(),
        path: env.get("AGENTSPACES_MCP_PATH").unwrap_or("/mcp").to_string(),
        timeout: Duration::from_secs(60),
        wait: crate::resident::support::parse_duration(env.get("AGENTSPACES_BRIDGE_WAIT")).ok().flatten()
            .unwrap_or(DEFAULT_WAIT).min(Duration::from_secs(600)),
    }
}

/// The parent process, the harness that launched this command.
pub fn parent_pid() -> Option<String> {
    #[cfg(unix)]
    {
        Some(std::os::unix::process::parent_id().to_string())
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// Runs the bridge until its input ends. The endpoint is resolved again for each message and each try (unless
/// `AGENTSPACES_URL` fixes it), so a bridge a harness launched before the resident started reaches it once
/// it answers; a bridge that finds no resident starts one, as a hook does; and a message whose resident does
/// not answer (restarting) is tried again for up to [`BridgeOptions::wait`].
pub async fn run_bridge(env: &Env, options: &BridgeOptions, input: impl AsyncRead + Unpin,
                        mut output: impl AsyncWrite + Unpin) -> std::io::Result<()> {
    let mut current: Option<(DaemonEndpoint, reqwest::Client)> = None;
    let mut session: Option<String> = None;
    let mut lines = BufReader::new(input).lines();
    while let Some(line) = lines.next_line().await? {
        let line = line.strip_suffix('\r').unwrap_or(&line);
        if line.trim().is_empty() {
            continue;
        }
        let started = Instant::now();
        let mut pause = Duration::from_millis(100);
        let answers = loop {
            let endpoint = crate::config::endpoint(env);
            if current.as_ref().is_none_or(|(known, _)| *known != endpoint) {
                let http = crate::client::http_client(&endpoint, options.timeout);
                current = Some((endpoint, http));
            }
            let (endpoint, http) = current.as_ref().expect("set above");
            if !endpoint.explicit && endpoint.socket.is_none() && env.get("AGENTSPACES_AUTOSTART") != Some("0") {
                let _ = crate::hook::start_resident(env);
            }
            match send(http, endpoint, options, line, &mut session).await {
                Sent::Answered(answers) => break answers,
                Sent::Unreachable(answers) if started.elapsed() >= options.wait => break answers,
                Sent::Unreachable(_) => {
                    tokio::time::sleep(pause.min(options.wait.saturating_sub(started.elapsed()))).await;
                    pause = (pause * 2).min(MAX_PAUSE);
                }
            }
        };
        for answer in answers {
            output.write_all(answer.as_bytes()).await?;
            output.write_all(b"\n").await?;
        }
        output.flush().await?;
    }
    Ok(())
}

/// Forwards one message and returns the messages to write back, trying once.
pub async fn forward(endpoint: &DaemonEndpoint, options: &BridgeOptions, line: &str) -> Vec<String> {
    let http = crate::client::http_client(endpoint, options.timeout);
    match send(&http, endpoint, options, line, &mut None).await {
        Sent::Answered(answers) | Sent::Unreachable(answers) => answers,
    }
}

/// What one try gave: the messages to write back, or the failure to write once the wait is over when nothing
/// reached the resident (no resident listens, or no token yet), which is safe to try again.
enum Sent {
    Answered(Vec<String>),
    Unreachable(Vec<String>),
}

async fn send(http: &reqwest::Client, endpoint: &DaemonEndpoint, options: &BridgeOptions, line: &str,
              session: &mut Option<String>) -> Sent {
    let (id, is_request) = match serde_json::from_str::<Value>(line) {
        Err(_) => return Sent::Answered(vec![error(&Value::Null, -32700, "not JSON")]),
        Ok(Value::Object(message)) => (
            message.get("id").filter(|id| !id.is_null()).cloned().unwrap_or(Value::Null),
            message.contains_key("method") && message.contains_key("id"),
        ),
        Ok(_) => (Value::Null, false),
    };
    let fail = |message: String| if is_request { vec![error(&id, -32000, &message)] } else { Vec::new() };
    if endpoint.token.is_none() && endpoint.socket.is_none() {
        return Sent::Unreachable(fail("AgentSpaces daemon: no token; start the daemon once, or set AGENTSPACES_TOKEN".into()));
    }
    let mut request = http
        .post(format!("{}{}", endpoint.url, options.path))
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("x-agentspaces-harness", &options.harness)
        .body(line.to_string());
    if let Some(token) = endpoint.token.as_ref().filter(|_| endpoint.socket.is_none()) {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    // A project path is UTF-8, which a header carries as bytes (a path with `é` must reach the resident).
    if let Some(project) = options.project.as_ref().and_then(|p| reqwest::header::HeaderValue::from_bytes(p.as_bytes()).ok()) {
        request = request.header("x-agentspaces-project", project);
    }
    if let Some(client) = &options.client {
        request = request.header("x-agentspaces-client", client);
    }
    if let Some(named) = session.as_ref().and_then(|s| reqwest::header::HeaderValue::from_str(s).ok()) {
        request = request.header("x-agentspaces-session", named);
    }
    let response = match request.send().await {
        Ok(response) => response,
        // Nothing listens (a restarting resident): the message never reached it, so it may be tried again.
        Err(e) if e.is_connect() => return Sent::Unreachable(fail(format!(
            "AgentSpaces daemon is not reachable at {}: {}", endpoint.display(), describe(&e, options.timeout)))),
        Err(e) => return Sent::Answered(fail(format!("AgentSpaces daemon is not reachable at {}: {}", endpoint.display(),
            describe(&e, options.timeout)))),
    };
    if let Some(named) = response.headers().get("x-agentspaces-session").and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty() && v.len() <= 256)
    {
        *session = Some(named.to_string());
    }
    Sent::Answered(answer(response, endpoint, options, &id, is_request).await)
}

async fn answer(response: reqwest::Response, endpoint: &DaemonEndpoint, options: &BridgeOptions, id: &Value,
                is_request: bool) -> Vec<String> {
    let fail = |message: String| if is_request { vec![error(id, -32000, &message)] } else { Vec::new() };
    let unreachable = |e: String| fail(format!("AgentSpaces daemon is not reachable at {}: {e}", endpoint.display()));
    let status = response.status();
    let stream = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/event-stream"));
    let text = match response.text().await {
        Ok(text) => text,
        Err(e) => return unreachable(describe(&e, options.timeout)),
    };
    if status.as_u16() == 202 || status.as_u16() == 204 || text.trim().is_empty() {
        return if status.is_success() {
            Vec::new()
        } else {
            fail(format!("AgentSpaces daemon answered {}", status.as_u16()))
        };
    }
    if stream {
        return events(&text).unwrap_or_else(|e| unreachable(e.to_string()));
    }
    if !status.is_success() && is_request {
        return match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(mut body)) if body.get("jsonrpc") == Some(&json!("2.0")) => {
                body.insert("id".into(), id.clone());
                vec![Value::Object(body).to_string()]
            }
            Ok(Value::Null) | Err(_) => fail(format!("AgentSpaces daemon answered {}", status.as_u16())),
            Ok(body) => {
                let reason = match body.get("error") {
                    None | Some(Value::Null) => String::new(),
                    reason => crate::js::string(reason),
                };
                fail(format!("AgentSpaces daemon answered {}: {reason}", status.as_u16()))
            }
        };
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(value) => vec![value.to_string()],
        Err(e) => unreachable(e.to_string()),
    }
}

/// The JSON-RPC messages of a Server-Sent Events body: each event's data lines, joined.
fn events(body: &str) -> Result<Vec<String>, serde_json::Error> {
    let normalized = body.replace("\r\n", "\n");
    let mut out = Vec::new();
    for event in normalized.split("\n\n") {
        let data: Vec<&str> = event
            .split('\n')
            .filter_map(|l| l.strip_prefix("data:"))
            .map(str::trim_start)
            .collect();
        if !data.is_empty() {
            out.push(serde_json::from_str::<Value>(&data.join("\n"))?.to_string());
        }
    }
    Ok(out)
}

/// A JSON-RPC error message.
fn error(id: &Value, code: i64, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_plugin_folder_is_no_project() {
        let dir = std::env::temp_dir().join(format!("agentspaces-plugin-dir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(project_dir(&dir).as_deref(), Some(dir.to_string_lossy().as_ref()));
        std::fs::write(dir.join("plugin.json"), "{}").unwrap();
        std::fs::write(dir.join("mcp_config.json"), "{}").unwrap();
        assert_eq!(project_dir(&dir), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_project_comes_from_the_flag_then_the_environment() {
        let env = Env::of([("AGENTSPACES_PROJECT", "/a"), ("CLAUDE_PROJECT_DIR", "/c")]);
        assert_eq!(bridge_options(&args(&["--harness", "codex", "--project", "/p"]), &env).project.as_deref(), Some("/p"));
        assert_eq!(bridge_options(&[], &Env::of([("CLAUDE_PROJECT_DIR", "/c")])).project.as_deref(), Some("/c"));
        assert_eq!(bridge_options(&[], &env).project.as_deref(), Some("/a"));
        let here = std::env::current_dir().unwrap().to_string_lossy().into_owned();
        assert_eq!(bridge_options(&[], &Env::default()).project, Some(here), "else the bridge's own directory");
        assert_eq!(bridge_options(&[], &Env::default()).harness, "mcp");
        assert_eq!(bridge_options(&[], &Env::default()).path, "/mcp");
    }

    #[test]
    fn server_sent_events_become_messages() {
        let body = "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\r\ndata:  \"id\":1}\r\n\r\n: comment\n\ndata: {\"id\":2}\n\n";
        assert_eq!(events(body).unwrap(), [r#"{"jsonrpc":"2.0","id":1}"#, r#"{"id":2}"#]);
    }

    #[tokio::test]
    async fn bad_input_and_no_token_answer_at_once() {
        let endpoint = DaemonEndpoint { url: "http://127.0.0.1:9".into(), token: None, token_file: String::new(),
                                        socket: None, explicit: true };
        let options = BridgeOptions::default();
        let not_json: Value = serde_json::from_str(&forward(&endpoint, &options, "not json").await[0]).unwrap();
        assert_eq!(not_json["error"]["code"], -32700);
        let no_token: Value = serde_json::from_str(
            &forward(&endpoint, &options, r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#).await[0]).unwrap();
        assert_eq!(no_token["id"], 3);
        assert_eq!(no_token["error"]["code"], -32000);
        assert!(forward(&endpoint, &options, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).await.is_empty());
    }

    #[test]
    fn the_wait_comes_from_the_environment() {
        assert_eq!(bridge_options(&[], &Env::default()).wait, DEFAULT_WAIT);
        let env = Env::default().with("AGENTSPACES_BRIDGE_WAIT", "5s");
        assert_eq!(bridge_options(&[], &env).wait, Duration::from_secs(5));
    }

    /// PSP-HD-03 and PSP-HD-04: a message sent while no resident listens waits for one that starts late, and the
    /// session the resident named comes back on the next message.
    #[tokio::test]
    async fn a_message_waits_for_a_late_resident_and_names_its_session() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt as _};
        let home = std::env::temp_dir().join(format!("agentspaces-bridge-wait-{}", std::process::id()));
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let env = Env::default()
            .with("AGENTSPACES_HOME", &home.to_string_lossy())
            .with("AGENTSPACES_URL", &format!("http://127.0.0.1:{port}"))
            .with("AGENTSPACES_TOKEN", "t")
            .with("AGENTSPACES_AUTOSTART", "0");
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let heard = seen.clone();
        let server = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.unwrap();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buffer = vec![0u8; 8192];
                let mut read = 0;
                loop {
                    let n = stream.read(&mut buffer[read..]).await.unwrap();
                    read += n;
                    let text = String::from_utf8_lossy(&buffer[..read]).to_string();
                    if n == 0 || text.contains("\r\n\r\n") && text.ends_with('}') {
                        heard.lock().unwrap().push(text);
                        break;
                    }
                }
                let body = r#"{"jsonrpc":"2.0","id":1,"result":{}}"#;
                let reply = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nx-agentspaces-session: s-1\r\n\
                                     content-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                stream.write_all(reply.as_bytes()).await.unwrap();
                stream.shutdown().await.ok();
            }
        });
        let options = BridgeOptions { wait: Duration::from_secs(10), ..BridgeOptions::default() };
        let input = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n\
                     {\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n";
        let mut output = Vec::new();
        run_bridge(&env, &options, input.as_bytes(), &mut output).await.unwrap();
        server.await.unwrap();
        let answers = String::from_utf8(output).unwrap();
        assert_eq!(answers.lines().filter(|l| l.contains("\"result\"")).count(), 2, "{answers}");
        let seen = seen.lock().unwrap();
        assert!(!seen[0].to_lowercase().contains("x-agentspaces-session"), "{}", seen[0]);
        assert!(seen[1].to_lowercase().contains("x-agentspaces-session: s-1"), "{}", seen[1]);

        // With no resident at all, the failure comes back once the wait is over.
        let options = BridgeOptions { wait: Duration::from_millis(300), ..BridgeOptions::default() };
        let started = Instant::now();
        let mut output = Vec::new();
        run_bridge(&env, &options, "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"tools/list\"}\n".as_bytes(),
                   &mut output).await.unwrap();
        let failed: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(failed["error"]["code"], -32000);
        assert!(started.elapsed() >= Duration::from_millis(300), "{:?}", started.elapsed());
        let _ = std::fs::remove_dir_all(&home);
    }
}
