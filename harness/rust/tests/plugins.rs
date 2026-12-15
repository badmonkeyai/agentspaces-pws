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

//! The plugins (agentspaces-harness.md D8): the Codex plugin holds to the vendored Agent Plugins 1.0
//! schemas, both plugins call this binary for their own harness, the shared skill is the same in both,
//! and the marketplaces name plugins that exist.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn load(path: impl AsRef<Path>) -> Value {
    let path = path.as_ref();
    serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .unwrap()
}

#[test]
fn the_codex_plugin_holds_to_the_agent_plugins_schemas() {
    let schemas = root().join("plugins/schemas/agent-plugins-1.0.0");
    for name in ["plugin", "mcp"] {
        let schema = load(schemas.join(format!("{name}.schema.json")));
        if let Err(e) = jsonschema::draft202012::meta::validate(&schema) {
            panic!("{name}.schema.json is not a 2020-12 schema: {e}");
        }
        let validator = jsonschema::draft202012::new(&schema).unwrap_or_else(|e| panic!("{name}.schema.json: {e}"));
        let document = load(root().join(format!("plugins/codex/{name}.json")));
        let errors: Vec<String> = validator.iter_errors(&document).map(|e| e.to_string()).collect();
        assert!(errors.is_empty(), "plugins/codex/{name}.json: {errors:?}");
        let mut broken = document.clone();
        broken.as_object_mut().unwrap().insert("name".into(), json!("Not--Valid"));
        if name == "plugin" {
            assert!(!validator.is_valid(&broken), "the look-ahead in the name pattern is enforced");
        }
    }
}

#[test]
fn the_codex_stdio_server_is_one_bare_command() {
    let server = &load(root().join("plugins/codex/mcp.json"))["mcpServers"]["agentspaces"];
    assert_eq!(server["type"], "stdio");
    let command = server["command"].as_str().unwrap();
    assert!(!command.is_empty() && command.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)));
    assert_eq!(server["args"], json!(["mcp", "--harness", "codex"]));
}

#[test]
fn the_skill_is_the_same_in_both_plugins_and_holds_to_agent_skills() {
    let read = |p: &str| std::fs::read_to_string(root().join(format!("plugins/{p}/skills/agentspaces-memory/SKILL.md"))).unwrap();
    let (claude, codex) = (read("claude-code"), read("codex"));
    assert_eq!(claude, codex);
    let front = claude.strip_prefix("---\n").unwrap().split("\n---\n").next().unwrap();
    let field = |k: &str| front.lines().find_map(|l| l.strip_prefix(&format!("{k}: "))).unwrap();
    assert_eq!(field("name"), "agentspaces-memory");
    let description = field("description");
    assert!(!description.is_empty() && description.chars().count() <= 1024);
}

#[test]
fn hooks_and_mcp_call_this_binary_for_their_own_harness() {
    let events: BTreeSet<&str> =
        ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "Stop", "PreCompact", "SessionEnd"].into();
    for (plugin, mcp_file, pre, post) in [
        // PostToolUse sees plans, and (for the data cache, D14) reads and finished edits.
        ("claude-code", ".mcp.json", "Edit|Write|MultiEdit|NotebookEdit", "ExitPlanMode|TodoWrite|Read|Edit|Write|MultiEdit|NotebookEdit"),
        ("codex", "mcp.json", "apply_patch", "update_plan|apply_patch"),
    ] {
        let hooks = load(root().join(format!("plugins/{plugin}/hooks/hooks.json")))["hooks"].clone();
        let hooks = hooks.as_object().unwrap();
        assert_eq!(hooks.keys().map(String::as_str).collect::<BTreeSet<_>>(), events, "{plugin}");
        assert_eq!(hooks["PreToolUse"][0]["matcher"], pre);
        assert_eq!(hooks["PostToolUse"][0]["matcher"], post);
        for (event, groups) in hooks {
            for group in groups.as_array().unwrap() {
                for hook in group["hooks"].as_array().unwrap() {
                    assert_eq!(hook["type"], "command");
                    assert_eq!(hook["command"], format!("agentspaces hook {plugin} {event}"));
                    assert!(agentspaces_harness::hooks::handler_for(plugin, event).is_some(),
                            "the binary handles {plugin} {event}");
                }
            }
        }
        let server = &load(root().join(format!("plugins/{plugin}/{mcp_file}")))["mcpServers"]["agentspaces"];
        assert_eq!(server["command"], "agentspaces");
        assert_eq!(server["args"], json!(["mcp", "--harness", plugin]));
    }
}

#[test]
fn the_marketplaces_name_plugins_that_exist() {
    // The marketplaces are at the repository's root (the harness is its harness/ folder), and name their
    // plugins from there.
    let repository = root().parent().unwrap().to_path_buf();
    let claude = load(repository.join(".claude-plugin/marketplace.json"));
    let sources: Vec<PathBuf> = claude["plugins"].as_array().unwrap().iter()
        .map(|p| repository.join(p["source"].as_str().unwrap()).canonicalize().unwrap())
        .collect();
    assert_eq!(sources, [root().join("plugins/claude-code").canonicalize().unwrap()]);
    let codex = load(repository.join(".agents/plugins/marketplace.json"));
    let entry = &codex["plugins"][0];
    assert_eq!(repository.join(entry["source"]["path"].as_str().unwrap()).canonicalize().unwrap(),
               root().join("plugins/codex").canonicalize().unwrap());
    assert!(["AVAILABLE", "INSTALLED_BY_DEFAULT", "NOT_AVAILABLE"]
        .contains(&entry["policy"]["installation"].as_str().unwrap()));
    assert_eq!(load(root().join("plugins/codex/plugin.json"))["extensions"]["com.openai"]["hooks"],
               "./hooks/hooks.json");
}

#[test]
fn antigravity_is_a_separate_native_package_with_native_hooks_and_shared_skills() {
    let package=root().join("antigravity/plugin");
    let manifest=load(package.join("plugin.json"));assert_eq!(manifest["name"],"agentspaces");
    let mcp=load(package.join("mcp_config.json"));
    assert_eq!(mcp["mcpServers"]["agentspaces"]["args"],json!(["mcp","--harness","antigravity"]));
    let hooks=load(package.join("hooks.json"));assert!(hooks.get("hooks").is_none());
    let group=hooks["agentspaces"].as_object().unwrap();
    assert_eq!(group.len(),agentspaces_antigravity::EVENTS.len());
    for event in agentspaces_antigravity::EVENTS {
        let entries=group[event].as_array().unwrap();
        let command=if matches!(event,"PreToolUse"|"PostToolUse") {&entries[0]["hooks"][0]}else{&entries[0]};
        assert_eq!(command["command"],format!("agentspaces hook antigravity {event}"));
        assert!(agentspaces_harness::hooks::handler_for("antigravity",event).is_some());
    }
    for name in ["coordinate","memory","delegate","review"] {
        let relative=format!("skills/agentspaces-{name}/SKILL.md");
        assert_eq!(std::fs::read_to_string(package.join(&relative)).unwrap(),
            std::fs::read_to_string(root().join("plugins/claude-code").join(relative)).unwrap());
    }
    assert!(std::fs::read_to_string(package.join("rules/agentspaces.md")).unwrap().contains("trigger: always_on"));
}

#[test]
fn grok_has_native_hooks_and_shared_coordination_skills_with_model_context_rule() {
    let hooks=load(root().join("grok/native/hooks.json"));
    assert_eq!(hooks["hooks"].as_object().unwrap().len(),agentspaces_grok::EVENTS.len());
    for event in agentspaces_grok::EVENTS {
        let hook=&hooks["hooks"][event][0]["hooks"][0];assert_eq!(hook["command"],format!("agentspaces hook grok {event}"));assert_eq!(hook["timeout"],3);
        assert!(agentspaces_harness::hooks::handler_for("grok",event).is_some());
    }
    for skill in agentspaces_grok::setup::SKILLS {
        let native=std::fs::read_to_string(root().join(format!("grok/native/skills/{skill}/SKILL.md"))).unwrap();
        let shared=std::fs::read_to_string(root().join(format!("plugins/claude-code/skills/{skill}/SKILL.md"))).unwrap();assert_eq!(native,shared);
    }
    let rule=std::fs::read_to_string(root().join("grok/native/agentspaces.md")).unwrap();assert!(rule.contains("agentspaces__session_context"));assert!(rule.contains("Stop reminder"));
    assert!(agentspaces_grok::setup::CONFIG_BLOCK.contains("\"--harness\", \"grok\""));
}
