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

//! The hook adapters, one per harness (agentspaces-harness.md D2, D8, D12): each maps a harness's event
//! names to what the command does, and to the output the harness expects when there is nothing to say
//! (Codex's `Stop` needs JSON, so its quiet output is `{}`). The session events register and retire the
//! session; the activity events heartbeat it and report its intermediate output: prompts, plans, edit
//! notes, and turns.
//!
//! Claude Code and Codex share the Claude-shaped hook protocol (section 3.2): both send `session_id`,
//! `cwd`, and `source` on stdin, and both read
//! `{"hookSpecificOutput": {"hookEventName": ..., "additionalContext": ...}}` from stdout.

pub mod activity;
pub mod cache;

use serde_json::{Value, json};

use crate::client::{HarnessClient, SessionBody};
use crate::config::Env;
use crate::js::str_of;

/// What an activity hook finds in its payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extract {
    Prompt,
    Turn,
    ClaudeEdit,
    CodexPatch,
    ClaudePlan,
    CodexPlan,
    ClaudeTask(&'static str),
    /// `PreCompact`: the session's checkpoint is written before its context is summarized (D7).
    Compact,
}

impl Extract {
    fn reports(self, input: &Value) -> Vec<Value> {
        match self {
            Extract::Prompt => activity::prompt(input).into_iter().collect(),
            Extract::Turn => activity::turn(input).into_iter().collect(),
            Extract::ClaudeEdit => activity::claude_edit(input).into_iter().collect(),
            Extract::CodexPatch => activity::codex_patch(input),
            Extract::ClaudePlan => activity::claude_plan(input).into_iter().collect(),
            Extract::CodexPlan => activity::codex_plan(input).into_iter().collect(),
            Extract::ClaudeTask(status) => activity::claude_task(input, status).into_iter().collect(),
            Extract::Compact => vec![json!({"kind": "compact"})],
        }
    }
}

/// What an activity hook makes of the daemon's answer, as context for the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Render {
    Nothing,
    /// The digest of what other sessions did since this session's last prompt.
    Digest,
    /// The warning that another session edits the same file.
    Overlaps,
    /// Claude Code's `Stop`: a block, with its reason, when the session edited files and left nothing for the
    /// group (the resident decides; `AGENTSPACES_STOP_NOTE=0` turns it off).
    StopGate,
}

impl Render {
    fn piece(self, answer: &Value) -> Option<String> {
        match self {
            Render::Nothing => None,
            Render::Digest => answer.get("digest").and_then(Value::as_str).map(str::to_string),
            Render::StopGate => answer.get("stopGate").and_then(Value::as_str).map(str::to_string),
            Render::Overlaps => {
                // The overlap warning, then what the group holds about the file (notes, a reservation elsewhere).
                let parts: Vec<String> = [activity::overlap_warning(answer.get("overlaps")),
                    answer.get("fileContext").and_then(Value::as_str).map(str::to_string)]
                    .into_iter().flatten().collect();
                (!parts.is_empty()).then(|| parts.join("\n"))
            }
        }
    }
}

/// What one event does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handler {
    Antigravity,
    Grok,
    /// Register the session, and hand its context package to the model.
    SessionStart,
    /// Retire the session's agent now rather than after `session.ttl`; prints nothing.
    SessionEnd,
    /// Heartbeat the session and report what the payload says it is doing.
    Activity { extract: Extract, render: Render },
}

/// One event's handler and its quiet output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hook {
    pub harness: &'static str,
    pub event: &'static str,
    pub handler: Handler,
    /// What the hook prints when it has nothing to say: empty, or `{}` where the harness needs JSON.
    pub quiet: &'static str,
}

const fn activity(harness: &'static str, event: &'static str, extract: Extract, render: Render,
                  quiet: &'static str) -> Hook {
    Hook { harness, event, handler: Handler::Activity { extract, render }, quiet }
}

/// The harnesses the command knows, and their events.
pub const ADAPTERS: &[Hook] = &[
    Hook { harness: "grok", event: "SessionStart", handler: Handler::Grok, quiet: "" },
    Hook { harness: "grok", event: "SessionEnd", handler: Handler::Grok, quiet: "" },
    Hook { harness: "grok", event: "UserPromptSubmit", handler: Handler::Grok, quiet: "" },
    Hook { harness: "grok", event: "PreToolUse", handler: Handler::Grok, quiet: r#"{"decision":"allow"}"# },
    Hook { harness: "grok", event: "PostToolUse", handler: Handler::Grok, quiet: "" },
    Hook { harness: "grok", event: "PostToolUseFailure", handler: Handler::Grok, quiet: "" },
    Hook { harness: "grok", event: "PermissionDenied", handler: Handler::Grok, quiet: "" },
    Hook { harness: "grok", event: "PreCompact", handler: Handler::Grok, quiet: "" },
    Hook { harness: "grok", event: "PostCompact", handler: Handler::Grok, quiet: "" },
    Hook { harness: "grok", event: "Stop", handler: Handler::Grok, quiet: "" },
    Hook { harness: "grok", event: "StopFailure", handler: Handler::Grok, quiet: "" },
    Hook { harness: "grok", event: "StopCancelled", handler: Handler::Grok, quiet: "" },
    Hook { harness: "antigravity", event: "SessionStart", handler: Handler::Antigravity, quiet: "{}" },
    Hook { harness: "antigravity", event: "PreInvocation", handler: Handler::Antigravity, quiet: "{}" },
    Hook { harness: "antigravity", event: "PreToolUse", handler: Handler::Antigravity, quiet: r#"{"decision":"allow"}"# },
    Hook { harness: "antigravity", event: "PostToolUse", handler: Handler::Antigravity, quiet: "{}" },
    Hook { harness: "antigravity", event: "PostInvocation", handler: Handler::Antigravity, quiet: "{}" },
    Hook { harness: "antigravity", event: "Stop", handler: Handler::Antigravity, quiet: r#"{"decision":"stop"}"# },
    Hook { harness: "claude-code", event: "SessionStart", handler: Handler::SessionStart, quiet: "" },
    Hook { harness: "claude-code", event: "SessionEnd", handler: Handler::SessionEnd, quiet: "" },
    activity("claude-code", "UserPromptSubmit", Extract::Prompt, Render::Digest, ""),
    activity("claude-code", "PreToolUse", Extract::ClaudeEdit, Render::Overlaps, ""),
    activity("claude-code", "PostToolUse", Extract::ClaudePlan, Render::Nothing, ""),
    activity("claude-code", "TaskCreated", Extract::ClaudeTask("pending"), Render::Nothing, ""),
    activity("claude-code", "TaskCompleted", Extract::ClaudeTask("completed"), Render::Nothing, ""),
    activity("claude-code", "Stop", Extract::Turn, Render::StopGate, ""),
    activity("claude-code", "PreCompact", Extract::Compact, Render::Nothing, ""),
    Hook { harness: "codex", event: "SessionStart", handler: Handler::SessionStart, quiet: "" },
    Hook { harness: "codex", event: "SessionEnd", handler: Handler::SessionEnd, quiet: "" },
    activity("codex", "UserPromptSubmit", Extract::Prompt, Render::Digest, ""),
    activity("codex", "PreToolUse", Extract::CodexPatch, Render::Overlaps, ""),
    activity("codex", "PostToolUse", Extract::CodexPlan, Render::Nothing, ""),
    // Codex turns a Stop block's reason into a continuation prompt, as Claude Code does.
    activity("codex", "Stop", Extract::Turn, Render::StopGate, "{}"),
    activity("codex", "PreCompact", Extract::Compact, Render::Nothing, ""),
];

/// The hook for one harness's event, or none when the command does nothing for it.
pub fn handler_for(harness: &str, event: &str) -> Option<Hook> {
    ADAPTERS.iter().copied().find(|h| h.harness == harness && h.event == event)
}

/// This process's ancestors, its parent first, at most `max`, stopping at init: the harness that ran the hook
/// is among them, and it is the parent of the session's MCP bridge (`ps` asks for each, at registration only).
pub fn ancestors(max: usize) -> Vec<u32> {
    let mut out = Vec::new();
    #[cfg(unix)]
    {
        let mut pid = std::os::unix::process::parent_id();
        while out.len() < max && pid > 1 {
            out.push(pid);
            pid = std::process::Command::new("ps").args(["-o", "ppid=", "-p", &pid.to_string()]).output().ok()
                .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
                .unwrap_or(0);
        }
    }
    #[cfg(not(unix))]
    let _ = max;
    out
}

/// The capabilities a session declares: `AGENTSPACES_CAPABILITIES`, comma-separated, sixteen at most.
pub fn capabilities(env: &Env) -> Vec<String> {
    env.get("AGENTSPACES_CAPABILITIES")
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .take(16)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// This machine's name, as Node's `os.hostname()` gives it.
pub fn hostname() -> Option<String> {
    #[cfg(unix)]
    {
        let name = rustix::system::uname();
        let name = name.nodename().to_string_lossy().into_owned();
        (!name.is_empty()).then_some(name)
    }
    #[cfg(not(unix))]
    {
        std::env::var("COMPUTERNAME").ok()
    }
}

fn text(input: &Value, name: &str) -> Option<String> {
    str_of(input.get(name)).map(str::to_string)
}

impl Hook {
    /// Runs the hook over its parsed payload and returns its stdout text, empty to print nothing.
    pub async fn run(&self, input: &Value, client: &HarnessClient, env: &Env) -> String {
        match self.handler {
            Handler::Grok => crate::grok::hook(self.event, input, client, env).await,
            Handler::Antigravity => crate::antigravity::hook(self.event, input, client, env).await,
            Handler::SessionStart => self.session_start(input, client, env).await,
            Handler::SessionEnd => {
                if let Some(session_id) = text(input, "session_id") {
                    client.end_session(&session_id).await;
                }
                String::new()
            }
            Handler::Activity { extract, render } => {
                let out = self.activity(input, client, env, extract, render).await;
                if let Some(session_id) = text(input, "session_id") {
                    let targets = cache::targets(self.harness, self.event, input);
                    // After a read, what the group holds about the file rides back as context (Claude Code, Codex).
                    if out.is_empty() && self.event == "PostToolUse" && matches!(self.harness, "claude-code" | "codex") {
                        if let Some(about) = cache::cache_with_context(client, &session_id, env, &targets).await {
                            return context_output(self.event, &about);
                        }
                        return out;
                    }
                    cache::cache(client, &session_id, env, &targets).await;
                }
                out
            }
        }
    }

    async fn session_start(&self, input: &Value, client: &HarnessClient, env: &Env) -> String {
        let Some(session_id) = text(input, "session_id") else {
            return String::new();
        };
        let registration = client
            .register_session(&SessionBody {
                harness: self.harness.to_string(),
                session_id,
                cwd: text(input, "cwd"),
                repo: env.get("AGENTSPACES_REPO").map(str::to_string),
                host: hostname(),
                capabilities: capabilities(env),
                source: text(input, "source"),
                pids: ancestors(4),
                context: Some(true),
            })
            .await;
        match registration.as_ref().and_then(|r| str_of(r.get("context"))) {
            Some(context) => context_output("SessionStart", context),
            None => String::new(),
        }
    }

    /// Every run heartbeats the session and, unless `AGENTSPACES_LIVE=0`, sends what `extract` finds in
    /// the payload; the daemon shares it if the developer's switch and the repository allow. A session the
    /// daemon does not know (a restarted daemon) registers again.
    async fn activity(&self, input: &Value, client: &HarnessClient, env: &Env, extract: Extract,
                      render: Render) -> String {
        let Some(session_id) = text(input, "session_id") else {
            return self.quiet.to_string();
        };
        let found = extract.reports(input);
        let reports = if env.get("AGENTSPACES_LIVE") == Some("0") || found.is_empty() {
            vec![activity::heartbeat()]
        } else {
            found
        };
        let mut pieces = Vec::new();
        for report in &reports {
            let mut answer = client.report_activity(&session_id, report).await;
            if !answer.is_ok() && answer.status() == 404 {
                client
                    .register_session(&SessionBody {
                        harness: self.harness.to_string(),
                        session_id: session_id.clone(),
                        cwd: text(input, "cwd"),
                        repo: env.get("AGENTSPACES_REPO").map(str::to_string),
                        host: hostname(),
                        capabilities: capabilities(env),
                        source: Some("resume".into()),
                        pids: ancestors(4),
                        context: None,
                    })
                    .await;
                answer = client.report_activity(&session_id, report).await;
            }
            if let Some(piece) = answer.body().and_then(|body| render.piece(body))
                && !piece.is_empty()
            {
                pieces.push(piece);
            }
        }
        if pieces.is_empty() {
            self.quiet.to_string()
        } else if render == Render::StopGate {
            if env.get("AGENTSPACES_STOP_NOTE") == Some("0") {
                return self.quiet.to_string();
            }
            json!({"decision": "block", "reason": pieces.join("\n")}).to_string()
        } else {
            context_output(self.event, &pieces.join("\n"))
        }
    }
}

/// `{"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}}`.
fn context_output(event: &str, text: &str) -> String {
    json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_adapters_know_their_events_and_quiet_outputs() {
        assert_eq!(handler_for("codex", "Stop").unwrap().quiet, "{}");
        assert_eq!(handler_for("claude-code", "Stop").unwrap().quiet, "");
        assert!(handler_for("codex", "TaskCreated").is_none());
        assert!(handler_for("gemini", "SessionStart").is_none());
        assert!(handler_for("claude-code", "Notification").is_none());
        assert!(handler_for("claude-code", "constructor").is_none());
    }

    #[test]
    fn capabilities_are_trimmed_and_capped() {
        let many = (0..20).map(|i| format!(" c{i} ")).collect::<Vec<_>>().join(",,");
        let env = Env::of([("AGENTSPACES_CAPABILITIES", many.as_str())]);
        let caps = capabilities(&env);
        assert_eq!(caps.len(), 16);
        assert_eq!(caps[0], "c0");
        assert!(capabilities(&Env::default()).is_empty());
    }
}
