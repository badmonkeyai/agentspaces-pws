// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//! Native Grok wiring. Grok reads a PreToolUse answer's context and a Stop block (observed, grok 2.0.15); the
//! other events' stdout is not a context channel, so session_context serves the rest.
use crate::{
    client::{HarnessClient, SessionBody, segment},
    config::Env,
};
use agentspaces_grok as native;
use serde_json::{Value, json};
async fn register(event: &native::Event, client: &HarnessClient, env: &Env) -> bool {
    client
        .register_session(&SessionBody {
            harness: "grok".into(),
            session_id: event.session.clone(),
            cwd: event.cwd.clone(),
            repo: env.non_blank("AGENTSPACES_REPO"),
            host: crate::hooks::hostname(),
            capabilities: crate::hooks::capabilities(env),
            source: Some("native".into()),
            pids: crate::hooks::ancestors(4),
            context: Some(false),
        })
        .await
        .is_some()
}
pub async fn hook(name: &str, input: &Value, client: &HarnessClient, env: &Env) -> String {
    // The session-end `Stop` comes beside `SessionEnd`: answering it could register the ended session again.
    if native::closing(name, input) {
        return native::quiet(name).into();
    }
    let Some(event) = native::normalize(name, input) else {
        return native::quiet(name).into();
    };
    if name == "SessionEnd" {
        client.end_session(&event.session).await;
        return native::quiet(name).into();
    }
    if name == "SessionStart" && !register(&event, client, env).await {
        return native::quiet(name).into();
    }
    let report = if env.get("AGENTSPACES_LIVE") == Some("0") && event.report["kind"] != "compact" {
        json!({"kind":"heartbeat"})
    } else {
        event.report.clone()
    };
    let mut answer = client.report_activity(&event.session, &report).await;
    if answer.status() == 404 && register(&event, client, env).await {
        answer = client.report_activity(&event.session, &report).await;
    }
    if !answer.is_ok() {
        return native::quiet(name).into();
    }
    crate::hooks::cache::cache(client, &event.session, env, &crate::hooks::cache::targets("grok", name, input)).await;
    let gate = env.get("AGENTSPACES_STOP_NOTE") != Some("0") && !event.stop_active;
    match name {
        // The model reads a PreToolUse answer's additionalContext (observed, grok 2.0.15).
        "PreToolUse" => native::before_tool(&answer.body().map(|b| {
            [crate::hooks::activity::overlap_warning(b.get("overlaps")),
             b.get("fileContext").and_then(Value::as_str).map(str::to_string)]
                .into_iter().flatten().collect::<Vec<_>>().join("\n")
        }).unwrap_or_default()),
        // A `turn` report already wrote the checkpoint and judged the Stop gate (unless stopHookActive).
        "Stop" if report["kind"] == "turn" => {
            let reason = answer.body().and_then(|b| b.get("stopGate")).and_then(Value::as_str).unwrap_or("");
            if gate { native::stop(reason) } else { native::quiet(name).into() }
        }
        "Stop" if event.turn_end => {
            let result = client.call("POST", &format!("/harness/v1/sessions/{}/stop", segment(&event.session)),
                Some(&json!({"allowReminder": gate}))).await;
            native::stop(result.body().and_then(|b| b.get("stopGate")).and_then(Value::as_str).unwrap_or(""))
        }
        // A failed or cancelled turn: keep the checkpoint, ask nothing of the model.
        "StopFailure" | "StopCancelled" => {
            client.call("POST", &format!("/harness/v1/sessions/{}/checkpoint", segment(&event.session)),
                Some(&json!({}))).await;
            native::quiet(name).into()
        }
        _ => native::quiet(name).into(),
    }
}
pub fn setup(rest: &[String], env: &Env) -> Result<Vec<String>, String> {
    if rest.iter().skip(1).any(|s| s != "--dry-run") {
        return Err("usage: agentspaces grok install|uninstall|status [--dry-run]".into());
    }
    let dry = rest.iter().any(|s| s == "--dry-run");
    let root = env
        .non_blank("GROK_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::env::home_dir()
                .unwrap_or_else(|| ".".into())
                .join(".grok")
        });
    let home = crate::config::home(env);
    let mut command = |args: &[String]| crate::native_setup::command("grok", args);
    match rest.first().map(String::as_str) {
        Some("install") => native::setup::install(&home, &root, dry, &mut command),
        Some("uninstall") => native::setup::uninstall(&home, &root, dry),
        Some("status") if dry => Ok(vec![
            "would check owned files and grok inspect discovery; no processes or changes".into(),
        ]),
        Some("status") => native::setup::status(&home, &root, &mut command),
        _ => Err("usage: agentspaces grok install|uninstall|status [--dry-run]".into()),
    }
}
