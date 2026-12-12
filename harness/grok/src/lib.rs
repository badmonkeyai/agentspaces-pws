// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//! First-party Grok Build contract; never a Claude payload passed through unchanged. Observed on grok 2.0.15
//! (fixtures/): `Stop` and `PreToolUse` answers reach the model; `SessionStart` and `UserPromptSubmit` stdout does not.
pub mod setup;
use serde_json::{Value, json};
pub const EVENTS: [&str; 12] = [
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionDenied",
    "PreCompact",
    "PostCompact",
    "Stop",
    "StopFailure",
    "StopCancelled",
];
pub fn quiet(event: &str) -> &'static str {
    if event == "PreToolUse" {
        r#"{"decision":"allow"}"#
    } else {
        ""
    }
}
#[derive(Debug, PartialEq)]
pub struct Event {
    pub session: String,
    pub cwd: Option<String>,
    pub report: Value,
    /// A `Stop` that ends a turn the agent completed. Grok also fires `Stop` at session end (`reason`
    /// `shutdown` or `channel_closed`, beside `SessionEnd`), which is no turn and is ignored.
    pub turn_end: bool,
    /// `stopHookActive`: the agent already continues because a Stop hook blocked this turn.
    pub stop_active: bool,
}
/// The `Stop` Grok fires while the session closes: not a turn, and the session may already be gone.
pub fn closing(event: &str, input: &Value) -> bool {
    event == "Stop" && matches!(input["reason"].as_str(), Some("shutdown" | "channel_closed"))
}
/// The `PreToolUse` answer: allow (never auto-approve), with what the group holds about the file for the model.
pub fn before_tool(context: &str) -> String {
    if context.is_empty() {
        return quiet("PreToolUse").into();
    }
    let text: String = context.chars().take(CONTEXT_LIMIT).collect();
    json!({"decision":"allow","hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":text}}).to_string()
}
/// The `Stop` answer: keep the agent working once with the reason, as Claude Code's Stop gate does.
pub fn stop(reason: &str) -> String {
    if reason.is_empty() {
        return quiet("Stop").into();
    }
    let text: String = reason.chars().take(CONTEXT_LIMIT).collect();
    json!({"decision":"block","reason":text}).to_string()
}
/// Grok clips a hook's model context at 10,000 characters.
pub const CONTEXT_LIMIT: usize = 10_000;
fn text(value: Option<&Value>, max: usize) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| {
            !s.trim().is_empty()
                && !s.chars().any(char::is_control)
                && s.encode_utf16().count() <= max
        })
        .map(str::to_string)
}
fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}
fn paths(tool: &str, args: &Value) -> Vec<String> {
    // `search_replace` is the edit tool and `write` the write tool (observed); the others are other toolsets' names.
    if matches!(tool, "search_replace" | "edit" | "write" | "hashline_edit") {
        return text(args.get("file_path"), 1024).into_iter().collect();
    }
    if tool != "apply_patch" {
        return vec![];
    }
    let mut out = Vec::new();
    if let Some(patch) = args["patch"].as_str() {
        for line in patch.lines() {
            for prefix in [
                "*** Add File: ",
                "*** Update File: ",
                "*** Delete File: ",
                "*** Move to: ",
            ] {
                if let Some(path) = line
                    .strip_prefix(prefix)
                    .and_then(|s| text(Some(&json!(s)), 1024))
                    && !out.contains(&path)
                    && out.len() < 256
                {
                    out.push(path);
                }
            }
        }
    }
    out
}
/// Native camelCase is authoritative; contradictory aliases are rejected, not guessed.
pub fn normalize(event: &str, input: &Value) -> Option<Event> {
    if !EVENTS.contains(&event) {
        return None;
    }
    let id = text(input.get("sessionId"), 240)?;
    if input
        .get("session_id")
        .is_some_and(|v| v.as_str() != Some(&id))
    {
        return None;
    }
    if input
        .get("hookEventName")
        .is_some_and(|v| v.as_str() != Some(event) && v.as_str() != Some(snake(event).as_str()))
    {
        return None;
    }
    let cwd = text(input.get("cwd"), 1024).or_else(|| text(input.get("workspaceRoot"), 1024));
    let mut report = json!({"kind":"heartbeat"});
    if event == "PreCompact" {
        report = json!({"kind":"compact"});
    }
    // These optional fields are in the pinned first-party source, not inferred from event names.
    if event == "UserPromptSubmit"
        && let Some(prompt) = input["prompt"].as_str()
    {
        report = json!({"kind":"prompt","text":prompt,"turn":input["promptId"]});
    }
    let stop_active = input["stopHookActive"].as_bool().unwrap_or(false);
    let turn_end = event == "Stop" && !closing(event, input);
    if turn_end && let Some(answer) = input["lastAssistantMessage"].as_str() {
        report = json!({"kind":"turn","text":answer,"turn":input["promptId"],"stopHookActive":stop_active});
    }
    if matches!(
        event,
        "PreToolUse" | "PostToolUse" | "PostToolUseFailure" | "PermissionDenied"
    ) && input["toolInputTruncated"] != true
    {
        let tool = input["toolName"].as_str().unwrap_or("");
        let paths = paths(tool, &input["toolInput"]);
        if !paths.is_empty() {
            let outcome = match event {
                "PreToolUse" => "attempted",
                "PostToolUse" => "completed",
                "PostToolUseFailure" => "failed",
                _ => "denied",
            };
            report = json!({"kind":"edit","text":format!("{tool} {outcome} (Grok)"),"paths":paths});
            // Only the attempt is a new edit: the resident reserves the file and counts it once. A completed,
            // failed or denied outcome replaces the attempt's live entry and nothing more.
            if event != "PreToolUse" {
                report["settled"] = json!(true);
            }
        }
    }
    Some(Event {
        session: format!("grok-{id}"),
        cwd,
        report,
        turn_end,
        stop_active,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_keys_aliases_and_events() {
        assert!(normalize("SessionStart", &json!({"session_id":"wrong"})).is_none());
        assert!(normalize("SessionStart", &json!({"sessionId":"x","session_id":"y"})).is_none());
        assert!(
            normalize(
                "Stop",
                &json!({"sessionId":"x","hookEventName":"session_start"})
            )
            .is_none()
        );
        assert_eq!(
            normalize(
                "SessionStart",
                &json!({"sessionId":"x","hookEventName":"session_start","cwd":"/r"})
            )
            .unwrap()
            .session,
            "grok-x"
        );
    }
    #[test]
    fn patch_moves_outcomes_and_no_content() {
        let mut p = json!({"sessionId":"x","toolName":"apply_patch","toolInput":{"patch":"*** Begin Patch\n*** Update File: old.rs\n*** Move to: new.rs\n@@\n-private\n+secret\n*** End Patch"}});
        for (event, word) in [
            ("PreToolUse", "attempted"),
            ("PostToolUse", "completed"),
            ("PostToolUseFailure", "failed"),
            ("PermissionDenied", "denied"),
        ] {
            let report = normalize(event, &p).unwrap().report;
            assert_eq!(report["paths"], json!(["old.rs", "new.rs"]));
            assert!(report["text"].as_str().unwrap().contains(word));
            assert!(!report.to_string().contains("secret"));
            assert_eq!(report.get("settled").is_some(), event != "PreToolUse", "{event}");
        }
        p["toolInputTruncated"] = json!(true);
        assert_eq!(
            normalize("PreToolUse", &p).unwrap().report["kind"],
            "heartbeat"
        );
    }
    fn fixture(name: &str) -> Value {
        let path = format!("{}/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }
    #[test]
    fn observed_client_payloads_normalize() {
        for name in ["SessionStart", "UserPromptSubmit", "PreToolUse", "PreToolUse-write", "PostToolUse",
                     "PostToolUse-write", "Stop", "Stop-shutdown", "StopCancelled", "SessionEnd"] {
            let input = fixture(name);
            let event = name.split('-').next().unwrap();
            let n = normalize(event, &input).unwrap_or_else(|| panic!("{name} fixture refused"));
            assert_eq!(n.session, "grok-fixture-session");
            assert_eq!(n.cwd.as_deref(), Some("/workspace/project"));
            assert_eq!(n.turn_end, name == "Stop", "{name}");
        }
        // Grok's edit tool is search_replace: the attempt reports the file, the outcome settles it.
        let edit = normalize("PreToolUse", &fixture("PreToolUse")).unwrap().report;
        assert_eq!(edit["paths"], json!(["/workspace/project/hello.txt"]));
        assert!(edit.get("settled").is_none());
        assert_eq!(normalize("PostToolUse", &fixture("PostToolUse")).unwrap().report["settled"], true);
        assert_eq!(normalize("UserPromptSubmit", &fixture("UserPromptSubmit")).unwrap().report["kind"], "prompt");
        let stop = normalize("Stop", &fixture("Stop")).unwrap();
        assert_eq!(stop.report["kind"], "turn");
        assert_eq!(stop.report["stopHookActive"], false);
        assert!(closing("Stop", &fixture("Stop-shutdown")));
        assert_eq!(normalize("Stop", &fixture("Stop-shutdown")).unwrap().report["kind"], "heartbeat");
        assert_eq!(normalize("StopCancelled", &fixture("StopCancelled")).unwrap().report["kind"], "heartbeat");
    }
    #[test]
    fn answers_reach_the_model_only_where_grok_reads_them() {
        assert_eq!(before_tool(""), quiet("PreToolUse"));
        let out: Value = serde_json::from_str(&before_tool("notes about the file")).unwrap();
        assert_eq!(out["decision"], "allow");
        assert_eq!(out["hookSpecificOutput"]["additionalContext"], "notes about the file");
        assert_eq!(stop(""), "");
        let out: Value = serde_json::from_str(&stop("leave a note")).unwrap();
        assert_eq!(out["decision"], "block");
        assert!(stop(&"x".repeat(20_000)).len() < 10_100);
    }
    #[test]
    fn passive_outputs_and_known_optional_text() {
        assert_eq!(quiet("Stop"), "");
        assert_eq!(quiet("PreCompact"), "");
        assert_eq!(
            normalize("Stop", &json!({"sessionId":"x"})).unwrap().report["kind"],
            "heartbeat"
        );
        assert_eq!(
            normalize(
                "Stop",
                &json!({"sessionId":"x","lastAssistantMessage":"done","stopHookActive":true})
            )
            .unwrap()
            .report["stopHookActive"],
            true
        );
        assert_eq!(
            normalize("PreCompact", &json!({"sessionId":"x"}))
                .unwrap()
                .report["kind"],
            "compact"
        );
        for tool in ["edit", "write", "hashline_edit"] {
            assert_eq!(normalize("PreToolUse",&json!({"sessionId":"x","toolName":tool,"toolInput":{"file_path":"a","content":"secret"}})).unwrap().report["paths"],json!(["a"]));
        }
    }
}
