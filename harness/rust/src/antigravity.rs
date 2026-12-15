// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//! The shared binary's Antigravity wiring. Native contract/package/setup live in ../antigravity.
use serde_json::{Value, json};
use crate::client::{HarnessClient, SessionBody, segment};
use crate::config::Env;
use agentspaces_antigravity as native;

async fn register(event: &native::Event, client: &HarnessClient, env: &Env) -> bool {
    client.register_session(&SessionBody {
        harness: "antigravity".into(), session_id: event.session.clone(), cwd: event.cwd.clone(),
        repo: env.non_blank("AGENTSPACES_REPO"), host: crate::hooks::hostname(),
        capabilities: crate::hooks::capabilities(env), source: Some("native".into()),
        pids: crate::hooks::ancestors(4), context: Some(false),
    }).await.is_some()
}

/// No transcript reads, no fabricated user prompts or assistant turns, no vendor permission overrides.
pub async fn hook(name: &str, input: &Value, client: &HarnessClient, env: &Env) -> String {
    let Some(event) = native::normalize(name, input) else { return native::quiet(name).into() };
    if name == "SessionStart" && !register(&event, client, env).await { return native::quiet(name).into(); }
    // A turn's prompt goes as Claude Code's and Codex's UserPromptSubmit does: the resident shares it only when
    // live sharing allows, redacted, and answers the notes, tasks and results that bear on it (`digest`).
    let report = if env.get("AGENTSPACES_LIVE") == Some("0") { json!({"kind":"heartbeat"}) }
        else if let Some(prompt) = &event.prompt { json!({"kind":"prompt", "text":prompt}) }
        else { event.edit.clone().unwrap_or_else(|| json!({"kind":"heartbeat"})) };
    let mut answer = client.report_activity(&event.session, &report).await;
    if answer.status() == 404 && register(&event, client, env).await {
        answer = client.report_activity(&event.session, &report).await;
    }
    if !answer.is_ok() { return native::quiet(name).into(); }
    crate::hooks::cache::cache(client, &event.session, env, &crate::hooks::cache::targets("antigravity", name, input)).await;
    let base = format!("/harness/v1/sessions/{}", segment(&event.session));
    match name {
        "SessionStart" | "PreInvocation" => {
            let result = client.call("POST", &format!("{base}/context"), Some(&json!({"force": name == "SessionStart"}))).await;
            let context = result.body().and_then(|b| b.get("context")).and_then(Value::as_str).unwrap_or("");
            let digest = answer.body().and_then(|b| b.get("digest")).and_then(Value::as_str).unwrap_or("");
            let both: Vec<&str> = [context, digest].into_iter().filter(|t| !t.is_empty()).collect();
            native::inject(&both.join("\n\n"))
        }
        "PreToolUse" => {
            let reason = answer.body().map(|b| {
                [crate::hooks::activity::overlap_warning(b.get("overlaps")), b.get("fileContext").and_then(Value::as_str).map(str::to_string)]
                    .into_iter().flatten().collect::<Vec<_>>().join("\n")
            }).unwrap_or_default();
            native::before_edit(&reason)
        }
        "Stop" => {
            let result = client.call("POST", &format!("{base}/stop"), Some(&json!({
                "allowReminder":event.may_continue && env.get("AGENTSPACES_STOP_NOTE") != Some("0")
            }))).await;
            native::stop(result.body().and_then(|b| b.get("stopGate")).and_then(Value::as_str).unwrap_or(""), event.may_continue)
        }
        _ => native::quiet(name).into(),
    }
}

pub fn command(args: &[String]) -> Result<String,String> { crate::native_setup::command("agy",args) }
