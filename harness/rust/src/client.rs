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

//! The command's HTTP client of the harness API (agentspaces-harness.md D2). It speaks JSON to the
//! daemon and nothing else; every call is bounded by a timeout, so a hook never waits on a daemon past
//! its budget.

use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Map, Value, json};

use crate::config::DaemonEndpoint;

/// The answer of one call: the status and the parsed body, or why there is none.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// A 2xx answer; `body` is none for an empty one.
    Ok { status: u16, body: Option<Value> },
    /// A refusal (its status and the daemon's `error`), or no answer at all (status 0).
    Err { status: u16, error: String },
}

impl Answer {
    /// Whether the daemon answered 2xx.
    pub fn is_ok(&self) -> bool {
        matches!(self, Answer::Ok { .. })
    }

    /// The status, 0 when the daemon did not answer.
    pub fn status(&self) -> u16 {
        match self {
            Answer::Ok { status, .. } | Answer::Err { status, .. } => *status,
        }
    }

    /// The body of a 2xx answer.
    pub fn body(&self) -> Option<&Value> {
        match self {
            Answer::Ok { body, .. } => body.as_ref(),
            Answer::Err { .. } => None,
        }
    }
}

/// What a registration sends: `POST /harness/v1/sessions`.
#[derive(Debug, Clone, Default)]
pub struct SessionBody {
    pub harness: String,
    pub session_id: String,
    pub cwd: Option<String>,
    pub repo: Option<String>,
    pub host: Option<String>,
    pub capabilities: Vec<String>,
    pub source: Option<String>,
    /// The harness's processes above the hook ([`crate::hooks::ancestors`]).
    pub pids: Vec<u32>,
    /// Whether to ask for the context package; a re-registration leaves the field out.
    pub context: Option<bool>,
}

impl SessionBody {
    /// The JSON the daemon reads, its fields in the order the TypeScript CLI sent them.
    pub fn to_json(&self) -> Value {
        let mut body = Map::new();
        body.insert("harness".into(), json!(self.harness));
        body.insert("sessionId".into(), json!(self.session_id));
        body.insert("cwd".into(), json!(self.cwd));
        body.insert("repo".into(), json!(self.repo));
        body.insert("host".into(), json!(self.host));
        body.insert("capabilities".into(), json!(self.capabilities));
        body.insert("source".into(), json!(self.source));
        if !self.pids.is_empty() {
            body.insert("pids".into(), json!(self.pids));
        }
        if let Some(context) = self.context {
            body.insert("context".into(), json!(context));
        }
        Value::Object(body)
    }
}

/// JavaScript's `encodeURIComponent`: everything but letters, digits, and `-_.!~*'()` is escaped.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// One path segment, escaped as `encodeURIComponent` escapes it.
pub fn segment(value: &str) -> String {
    utf8_percent_encode(value, COMPONENT).to_string()
}

/// A query string (`?a=b&c=d`, or empty) of the pairs whose values are set and not empty.
fn query(pairs: &[(&str, Option<&str>)]) -> String {
    let mut out = form_urlencoded::Serializer::new(String::new());
    let mut any = false;
    for (key, value) in pairs {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            out.append_pair(key, value);
            any = true;
        }
    }
    if any { format!("?{}", out.finish()) } else { String::new() }
}

/// A client of one daemon.
#[derive(Debug, Clone)]
pub struct HarnessClient {
    endpoint: DaemonEndpoint,
    timeout: Duration,
    http: reqwest::Client,
    unreachable: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// An HTTP client for `endpoint`: over its Unix socket when it has one, else over TCP.
pub fn http_client(endpoint: &DaemonEndpoint, timeout: Duration) -> reqwest::Client {
    let mut builder = reqwest::Client::builder().timeout(timeout).no_proxy();
    #[cfg(unix)]
    if let Some(socket) = &endpoint.socket {
        builder = builder.unix_socket(socket.clone());
    }
    #[cfg(not(unix))]
    let _ = endpoint;
    builder.build().unwrap_or_default()
}

impl HarnessClient {
    /// A client whose every call is bounded by `timeout`.
    pub fn new(endpoint: DaemonEndpoint, timeout: Duration) -> Self {
        let http = http_client(&endpoint, timeout);
        HarnessClient { endpoint, timeout, http, unreachable: Default::default() }
    }

    /// Whether a call found nothing listening: no resident or daemon runs there.
    pub fn found_nothing(&self) -> bool {
        self.unreachable.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Registers (or heartbeats) a session; none when the daemon cannot be reached or refuses.
    pub async fn register_session(&self, body: &SessionBody) -> Option<Value> {
        match self.call("POST", "/harness/v1/sessions", Some(&body.to_json())).await {
            Answer::Ok { body: Some(body), .. } => Some(body),
            _ => None,
        }
    }

    /// Ends a session; false when the daemon cannot be reached or does not know it.
    pub async fn end_session(&self, session_id: &str) -> bool {
        self.call("DELETE", &format!("/harness/v1/sessions/{}", segment(session_id)), None)
            .await
            .is_ok()
    }

    /// Writes a note as a session's agent (D5); `session` or `harness` (with `project`) names the writer.
    pub async fn put_note(&self, body: &Value) -> Answer {
        self.call("POST", "/harness/v1/notes", Some(body)).await
    }

    /// Searches the notes.
    pub async fn search_notes(&self, q: Option<&str>, tags: Option<&str>, repo: Option<&str>,
                              limit: Option<&str>) -> Answer {
        let params = query(&[("q", q), ("tags", tags), ("repo", repo), ("limit", limit)]);
        self.call("GET", &format!("/harness/v1/notes{params}"), None).await
    }

    /// One note.
    /// Withdraws a note this machine wrote.
    pub async fn withdraw_note(&self, id: &str) -> Answer {
        self.call("DELETE", &format!("/harness/v1/notes/{}", segment(id)), None).await
    }

    pub async fn get_note(&self, id: &str) -> Answer {
        self.call("GET", &format!("/harness/v1/notes/{}", segment(id)), None).await
    }

    /// The group's agents; a flag given with an empty value is still sent.
    pub async fn peers(&self, capability: Option<&str>, q: Option<&str>) -> Answer {
        let mut out = form_urlencoded::Serializer::new(String::new());
        let mut any = false;
        for (key, value) in [("capability", capability), ("q", q)] {
            if let Some(value) = value {
                out.append_pair(key, value);
                any = true;
            }
        }
        let params = if any { format!("?{}", out.finish()) } else { String::new() };
        self.call("GET", &format!("/harness/v1/peers{params}"), None).await
    }

    /// What the group's spaces hold from the last `days` days, by agent, split into what the hooks wrote and
    /// what the model chose to.
    /// The group's open requests and latest answers (srad/developer-tools/pws-inbox.md).
    pub async fn inbox(&self) -> Answer {
        self.call("GET", "/harness/v1/inbox", None).await
    }

    /// The headless workers' settings and what each is doing.
    pub async fn workers(&self) -> Answer {
        self.call("GET", "/harness/v1/workers", None).await
    }

    /// An owner's action on request `id` (srad/developer-tools/pws-inbox.md §3.8).
    pub async fn order(&self, id: &str, action: &str, body: &Value) -> Answer {
        self.call("POST", &format!("/harness/v1/inbox/{}/{}", segment(id), segment(action)), Some(body)).await
    }

    /// Issues a request to the group's inbox.
    pub async fn ask(&self, request: &Value) -> Answer {
        self.call("POST", "/harness/v1/inbox", Some(request)).await
    }

    pub async fn usage(&self, days: Option<&str>) -> Answer {
        let days = days.filter(|d| d.chars().all(|c| c.is_ascii_digit()) && !d.is_empty()).unwrap_or("1");
        self.call("GET", &format!("/harness/v1/usage?days={days}"), None).await
    }

    /// Reports a session's activity; the daemon heartbeats the session and shares what its switch allows.
    pub async fn report_activity(&self, session_id: &str, report: &Value) -> Answer {
        self.call("POST", &format!("/harness/v1/sessions/{}/activity", segment(session_id)), Some(report))
            .await
    }

    /// The live switch: read it, or set it.
    pub async fn live(&self, enabled: Option<bool>) -> Answer {
        match enabled {
            None => self.call("GET", "/harness/v1/live", None).await,
            Some(enabled) => self.call("POST", "/harness/v1/live", Some(&json!({"enabled": enabled}))).await,
        }
    }

    /// The live views: `sessions` or `activity`.
    pub async fn live_view(&self, view: &str, params: &[(&str, Option<&str>)]) -> Answer {
        self.call("GET", &format!("/harness/v1/live/{view}{}", query(params)), None).await
    }

    /// The daemon's status.
    pub async fn status(&self) -> Answer {
        self.call("GET", "/harness/v1/status", None).await
    }

    /// One call: never fails; a refusal, an unreachable daemon, or a timeout comes back as [`Answer::Err`].
    pub async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Answer {
        // Over the socket the socket is the gate: the token goes only to a loopback URL.
        let token = self.endpoint.token.as_ref().filter(|_| self.endpoint.socket.is_none());
        if token.is_none() && self.endpoint.socket.is_none() {
            // No socket and no token: nothing has run in this home yet.
            self.unreachable.store(true, std::sync::atomic::Ordering::Relaxed);
            return Answer::Err {
                status: 0,
                error: "no token: start the daemon once, or set AGENTSPACES_TOKEN".into(),
            };
        }
        let method = reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
        let mut request = self.http.request(method, format!("{}{path}", self.endpoint.url));
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        if let Some(body) = body {
            request = request.header("content-type", "application/json").body(body.to_string());
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(e) => {
                if e.is_connect() {
                    self.unreachable.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                return Answer::Err { status: 0, error: describe(&e, self.timeout) };
            }
        };
        let status = response.status();
        let text = match response.text().await {
            Ok(text) => text,
            Err(e) => return Answer::Err { status: 0, error: describe(&e, self.timeout) },
        };
        let parsed = if text.is_empty() {
            None
        } else {
            match serde_json::from_str::<Value>(&text) {
                Ok(value) => Some(value),
                Err(e) => return Answer::Err { status: 0, error: format!("the daemon's answer is not JSON: {e}") },
            }
        };
        if !status.is_success() {
            let reason = parsed
                .as_ref()
                .and_then(|p| p.get("error"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| status.canonical_reason().unwrap_or("").to_string());
            return Answer::Err { status: status.as_u16(), error: reason };
        }
        Answer::Ok { status: status.as_u16(), body: parsed }
    }
}

/// Why a call got no answer, in a line.
pub fn describe(e: &reqwest::Error, timeout: Duration) -> String {
    if e.is_timeout() {
        format!("no answer within {} ms", timeout.as_millis())
    } else if e.is_connect() {
        "fetch failed: nothing is listening".to_string()
    } else {
        let mut text = e.to_string();
        let mut source = std::error::Error::source(e);
        while let Some(cause) = source {
            text.push_str(": ");
            text.push_str(&cause.to_string());
            source = cause.source();
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_and_queries_escape_as_the_typescript_cli_did() {
        assert_eq!(segment("s/1"), "s%2F1");
        assert_eq!(segment("a b!~*'()"), "a%20b!~*'()");
        assert_eq!(query(&[("q", Some("a b")), ("tags", Some("")), ("repo", None), ("limit", Some("3"))]),
                   "?q=a+b&limit=3");
        assert_eq!(query(&[("q", None)]), "");
    }

    #[test]
    fn a_registration_leaves_context_out_unless_asked() {
        let body = SessionBody { harness: "codex".into(), session_id: "s".into(), ..Default::default() };
        assert_eq!(body.to_json().to_string(),
                   r#"{"harness":"codex","sessionId":"s","cwd":null,"repo":null,"host":null,"capabilities":[],"source":null}"#);
    }
}
