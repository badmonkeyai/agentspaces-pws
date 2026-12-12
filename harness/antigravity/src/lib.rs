// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//! Native Antigravity contract, independent of the resident and its wire records.
pub mod setup;
use serde_json::{Value, json};

pub const EVENTS: [&str; 6] = ["SessionStart", "PreInvocation", "PreToolUse", "PostToolUse", "PostInvocation", "Stop"];
pub const CONTEXT_LIMIT: usize = 12_000;
/// The resident caps a shared prompt far below this; the bound only keeps a hook's request small.
pub const PROMPT_LIMIT: usize = 32_768;

pub fn quiet(event: &str) -> &'static str {
    match event {
        "PreToolUse" => r#"{"decision":"allow"}"#,
        "Stop" => r#"{"decision":"stop"}"#,
        _ => "{}",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub session: String,
    pub cwd: Option<String>,
    pub edit: Option<Value>,
    /// The user's prompt, on the first model call of each turn only (`PreInvocation`, `invocationNum` 0).
    pub prompt: Option<String>,
    pub may_continue: bool,
}

fn printable(value: Option<&Value>, max: usize) -> Option<String> {
    value.and_then(Value::as_str).filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control)
        && s.encode_utf16().count() <= max).map(str::to_string)
}

/// The payload's workspace, never the plugin process's working directory. Multiple roots stay unscoped.
pub fn normalize(event: &str, input: &Value) -> Option<Event> {
    if !EVENTS.contains(&event) || input.get("hookEventName").and_then(Value::as_str).is_some_and(|n| n != event) {
        return None;
    }
    let conversation = printable(input.get("conversationId"), 240)?;
    let cwd = printable(input.get("cwd"), 1024).or_else(|| {
        let roots = input.get("workspacePaths")?.as_array()?;
        (roots.len() == 1).then(|| printable(roots.first(), 1024)).flatten()
    });
    let tool = &input["toolCall"];
    let edit = if event == "PreToolUse" && matches!(tool["name"].as_str(), Some("write_file" | "edit_file")) {
        printable(tool["args"].get("Path"), 1024).map(|path| {
            let operation = if tool["name"] == "write_file" { "write" } else { "edit" };
            json!({"kind":"edit", "text":format!("{operation} requested (Antigravity)"), "paths":[path]})
        })
    } else { None };
    // Observed (agy 1.5.30): `invocationNum` restarts at 0 for every user prompt, also in a resumed
    // conversation, and `SessionStart` fires once per conversation, so this is the turn's prompt hook.
    let prompt = (event == "PreInvocation" && input["invocationNum"].as_u64() == Some(0))
        .then(|| input["lastUserInput"].as_str()).flatten()
        .filter(|p| !p.trim().is_empty())
        .map(|p| p.chars().take(PROMPT_LIMIT).collect());
    // No forced completion after a cancellation, fault, budget limit, or existing continuation.
    let may_continue = event == "Stop" && input["terminationReason"] == "NO_TOOL_CALL"
        && input["fullyIdle"].as_bool() == Some(true)
        && input["continuationActive"].as_bool() == Some(false);
    Some(Event { session: format!("antigravity-{conversation}"), cwd, edit, prompt, may_continue })
}

fn bounded(text: &str) -> String { text.chars().take(CONTEXT_LIMIT).collect() }

pub fn inject(context: &str) -> String {
    if context.is_empty() { return "{}".into(); }
    json!({"injectSteps":[{"systemMessage":{"systemMessage":bounded(context)}}]}).to_string()
}

/// Allow is not auto_approve: the user's normal tool policy still applies.
pub fn before_edit(reason: &str) -> String {
    if reason.is_empty() { return quiet("PreToolUse").into(); }
    json!({"decision":"allow", "reason":bounded(reason)}).to_string()
}

pub fn stop(reason: &str, may_continue: bool) -> String {
    if !may_continue || reason.is_empty() { return quiet("Stop").into(); }
    json!({"decision":"continue", "reason":bounded(reason)}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn payload() -> Value { json!({"conversationId":"one", "cwd":"/work/repo", "workspacePaths":["/work/repo"]}) }
    #[test]
    fn native_identity_paths_and_tool_names() {
        let mut p = payload();
        p["toolCall"] = json!({"id":"call-1", "name":"edit_file", "args":{"Path":"src/lib.rs", "Target":"private", "Replacement":"secret"}});
        let n = normalize("PreToolUse", &p).unwrap();
        assert_eq!(n.session, "antigravity-one");
        assert_eq!(n.edit.unwrap(), json!({"kind":"edit","text":"edit requested (Antigravity)","paths":["src/lib.rs"]}));
        p["toolCall"]["name"] = json!("run_command");
        assert!(normalize("PreToolUse", &p).unwrap().edit.is_none());
        assert!(normalize("PostToolUse", &p).unwrap().edit.is_none());
    }
    #[test]
    fn invalid_ids_events_and_ambiguous_roots_are_not_guessed() {
        assert!(normalize("SessionStart", &json!({"session_id":"claude"})).is_none());
        assert!(normalize("SessionEnd", &payload()).is_none());
        assert!(normalize("SessionStart", &json!({"conversationId":"bad\n"})).is_none());
        assert!(normalize("Stop", &json!({"conversationId":"one","hookEventName":"SessionStart"})).is_none());
        assert!(normalize("SessionStart", &json!({"conversationId":"one","workspacePaths":["/a","/b"]})).unwrap().cwd.is_none());
        assert_eq!(normalize("SessionStart", &json!({"conversationId":"one","workspacePaths":["/a"]})).unwrap().cwd.as_deref(), Some("/a"));
    }
    fn fixture(event: &str) -> Value {
        let path = format!("{}/fixtures/{event}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }
    #[test]
    fn observed_client_payloads_normalize() {
        for event in EVENTS {
            let n = normalize(event, &fixture(event)).unwrap_or_else(|| panic!("{event} fixture refused"));
            assert_eq!(n.session, "antigravity-fixture-conversation");
            assert_eq!(n.cwd.as_deref(), Some("/workspace/project"));
            assert_eq!(n.prompt.is_some(), event == "PreInvocation", "{event}");
            assert_eq!(n.edit.is_some(), event == "PreToolUse", "{event}");
            assert_eq!(n.may_continue, event == "Stop", "{event}");
        }
        assert_eq!(normalize("PreToolUse", &fixture("PreToolUse")).unwrap().edit.unwrap()["paths"],
            json!(["/workspace/project/hello.txt"]));
        // Later model calls of the same turn carry the same prompt; only the first shares it.
        let mut later = fixture("PreInvocation");
        later["invocationNum"] = json!(1);
        assert!(normalize("PreInvocation", &later).unwrap().prompt.is_none());
    }
    #[test]
    fn native_outputs_and_safe_continuation() {
        let mut p = payload();
        p["terminationReason"] = json!("NO_TOOL_CALL"); p["fullyIdle"] = json!(true); p["continuationActive"] = json!(false);
        assert!(normalize("Stop", &p).unwrap().may_continue);
        for reason in ["USER_CANCELED","ERROR","MAX_INVOCATIONS","MAX_TOKEN_BUDGET_EXCEEDED"] {
            p["terminationReason"] = json!(reason); assert!(!normalize("Stop", &p).unwrap().may_continue);
        }
        p["terminationReason"] = json!("NO_TOOL_CALL"); p["continuationActive"] = json!(true);
        assert!(!normalize("Stop", &p).unwrap().may_continue);
        let out: Value = serde_json::from_str(&inject("fleet context")).unwrap();
        assert_eq!(out["injectSteps"][0]["systemMessage"]["systemMessage"], "fleet context");
        assert!(out.get("hookSpecificOutput").is_none());
        assert_eq!(stop("remember", false), quiet("Stop"));
        assert_eq!(serde_json::from_str::<Value>(&stop("remember", true)).unwrap()["decision"], "continue");
        assert_eq!(serde_json::from_str::<Value>(&before_edit("notes")).unwrap()["decision"], "allow");
        assert!(inject(&"x".repeat(50_000)).len() < 13_000);
    }
}
