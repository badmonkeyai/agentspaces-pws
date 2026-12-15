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

use std::time::Duration;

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
}

impl Default for BridgeOptions {
    fn default() -> Self {
        BridgeOptions {
            harness: "mcp".into(),
            project: None,
            client: None,
            path: "/mcp".into(),
            timeout: Duration::from_secs(60),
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

/// Runs the bridge until its input ends. The endpoint is resolved again for each message (unless
/// `AGENTSPACES_URL` fixes it), so a bridge a harness launched before the resident started reaches it once
/// it answers; and a bridge that finds no resident starts one, as a hook does.
pub async fn run_bridge(env: &Env, options: &BridgeOptions, input: impl AsyncRead + Unpin,
                        mut output: impl AsyncWrite + Unpin) -> std::io::Result<()> {
    let mut current: Option<(DaemonEndpoint, reqwest::Client)> = None;
    let mut lines = BufReader::new(input).lines();
    while let Some(line) = lines.next_line().await? {
        let line = line.strip_suffix('\r').unwrap_or(&line);
        if line.trim().is_empty() {
            continue;
        }
        let endpoint = crate::config::endpoint(env);
        if current.as_ref().is_none_or(|(known, _)| *known != endpoint) {
            let http = crate::client::http_client(&endpoint, options.timeout);
            current = Some((endpoint, http));
        }
        let (endpoint, http) = current.as_ref().expect("set above");
        if !endpoint.explicit && endpoint.socket.is_none() && env.get("AGENTSPACES_AUTOSTART") != Some("0") {
            let _ = crate::hook::start_resident(env);
        }
        for answer in forward_with(http, endpoint, options, line).await {
            output.write_all(answer.as_bytes()).await?;
            output.write_all(b"\n").await?;
        }
        output.flush().await?;
    }
    Ok(())
}

/// Forwards one message and returns the messages to write back.
pub async fn forward(endpoint: &DaemonEndpoint, options: &BridgeOptions, line: &str) -> Vec<String> {
    let http = crate::client::http_client(endpoint, options.timeout);
    forward_with(&http, endpoint, options, line).await
}

async fn forward_with(http: &reqwest::Client, endpoint: &DaemonEndpoint, options: &BridgeOptions,
                      line: &str) -> Vec<String> {
    let (id, is_request) = match serde_json::from_str::<Value>(line) {
        Err(_) => return vec![error(&Value::Null, -32700, "not JSON")],
        Ok(Value::Object(message)) => (
            message.get("id").filter(|id| !id.is_null()).cloned().unwrap_or(Value::Null),
            message.contains_key("method") && message.contains_key("id"),
        ),
        Ok(_) => (Value::Null, false),
    };
    let fail = |message: String| if is_request { vec![error(&id, -32000, &message)] } else { Vec::new() };
    if endpoint.token.is_none() && endpoint.socket.is_none() {
        return fail("AgentSpaces daemon: no token; start the daemon once, or set AGENTSPACES_TOKEN".into());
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
    let unreachable = |e: String| fail(format!("AgentSpaces daemon is not reachable at {}: {e}", endpoint.display()));
    let response = match request.send().await {
        Ok(response) => response,
        Err(e) => return unreachable(describe(&e, options.timeout)),
    };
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
}
