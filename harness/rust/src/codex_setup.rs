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

//! `agentspaces codex install|uninstall|status`: wires the Codex CLI to the resident. Codex runs a plugin's
//! hooks only for plugins installed by hand in Codex desktop, so the CLI needs the three parts in its user
//! files:
//!
//! - the hooks in `$CODEX_HOME/hooks.json` (default `~/.codex`), merged with what is there;
//! - the MCP server as `[mcp_servers.agentspaces]` in `$CODEX_HOME/config.toml`;
//!
//! The hooks and the MCP server run this binary by its full path ([`crate::config::binary`]), so a Codex whose
//! PATH leaves out `~/.cargo/bin` still starts them.
//!
//! - the skills in `~/.agents/skills/<name>/SKILL.md`.
//!
//! Each file it changes is copied to `<file>.agentspaces-backup` first. Running it again replaces its own
//! entries and leaves everything else alone; `uninstall` removes only its own. Codex asks the user to review
//! and trust new hooks (`/hooks`) before it runs them.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::config::Env;

/// The plugin's hooks, as the Codex plugin ships them.
const HOOKS: &str = include_str!("../../plugins/codex/hooks/hooks.json");
/// The plugin's skills, as the Codex plugin ships them.
const SKILLS: [(&str, &str); 4] = [
    ("agentspaces-coordinate", include_str!("../../plugins/codex/skills/agentspaces-coordinate/SKILL.md")),
    ("agentspaces-memory", include_str!("../../plugins/codex/skills/agentspaces-memory/SKILL.md")),
    ("agentspaces-delegate", include_str!("../../plugins/codex/skills/agentspaces-delegate/SKILL.md")),
    ("agentspaces-review", include_str!("../../plugins/codex/skills/agentspaces-review/SKILL.md")),
];
/// What follows the program in a hook of ours, so ours are told from the user's own.
const OURS: &str = " hook codex ";
/// The program the shipped hooks name, replaced by the full path on install.
const SHIPPED: &str = "agentspaces ";
const MCP_HEADER: &str = "[mcp_servers.agentspaces]";

// The server's own tools run without a prompt (the owner's choice of 2026-12-11), as the Claude Code allow
// rule for them does; Codex would otherwise ask for each call, and refuse every one in `codex exec`.
fn mcp_block(bin: &str) -> String {
    let command = bin.replace('\\', "\\\\").replace('"', "\\\"");
    format!("{MCP_HEADER}\ncommand = \"{command}\"\nargs = [\"mcp\", \"--harness\", \"codex\"]\n\
default_tools_approval_mode = \"approve\"\n")
}

/// Where Codex and the skills live.
pub struct Paths {
    pub hooks: PathBuf,
    pub config: PathBuf,
    pub skills: PathBuf,
    /// The binary the hooks and the MCP server run.
    pub bin: String,
}

impl Paths {
    /// `$CODEX_HOME` (else `~/.codex`) and `~/.agents/skills`.
    pub fn of(env: &Env) -> Option<Paths> {
        let home = PathBuf::from(env.non_blank("HOME")?);
        let codex = env.non_blank("CODEX_HOME").map_or_else(|| home.join(".codex"), PathBuf::from);
        Some(Paths { hooks: codex.join("hooks.json"), config: codex.join("config.toml"), skills: home.join(".agents").join("skills"),
                     bin: crate::config::binary(env) })
    }
}

/// A command of ours: `agentspaces hook codex <event>`, the program by bare name or by any path, quoted or not.
fn is_our_command(command: &str) -> bool {
    command.split_once(OURS).is_some_and(|(program, _)| program.trim_matches('\'').ends_with("agentspaces"))
}

fn is_ours(group: &Value) -> bool {
    group["hooks"].as_array().is_some_and(|hooks| {
        !hooks.is_empty() && hooks.iter().all(|h| h["command"].as_str().is_some_and(is_our_command))
    })
}

/// The shipped hooks, each command naming `bin` in place of the bare program name.
fn our_hooks(bin: &str) -> Result<Value, String> {
    let mut ours: Value = serde_json::from_str(HOOKS).map_err(|e| e.to_string())?;
    let program = crate::config::shell_word(bin) + " ";
    for groups in ours["hooks"].as_object_mut().into_iter().flat_map(|m| m.values_mut()) {
        for group in groups.as_array_mut().into_iter().flatten() {
            for hook in group["hooks"].as_array_mut().into_iter().flatten() {
                if let Some(rest) = hook["command"].as_str().and_then(|c| c.strip_prefix(SHIPPED)) {
                    hook["command"] = Value::String(format!("{program}{rest}"));
                }
            }
        }
    }
    Ok(ours)
}

/// The hooks file with ours replaced (or, for `remove`, taken out), everything else kept.
pub fn merged_hooks(existing: Option<&str>, remove: bool, bin: &str) -> Result<Value, String> {
    let mut root: Value = match existing.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => serde_json::from_str(text).map_err(|e| format!("the existing hooks file is not JSON ({e}); fix or move it first"))?,
        None => Value::Object(Map::new()),
    };
    let Some(top) = root.as_object_mut() else { return Err("the existing hooks file is not a JSON object".into()) };
    let hooks = top.entry("hooks").or_insert_with(|| Value::Object(Map::new()));
    let Some(events) = hooks.as_object_mut() else { return Err("\"hooks\" in the existing file is not an object".into()) };
    for groups in events.values_mut() {
        if let Some(list) = groups.as_array_mut() {
            list.retain(|g| !is_ours(g));
        }
    }
    if !remove {
        let ours = our_hooks(bin)?;
        for (event, groups) in ours["hooks"].as_object().into_iter().flatten() {
            let list = events.entry(event.clone()).or_insert_with(|| Value::Array(Vec::new()));
            if let (Some(list), Some(new)) = (list.as_array_mut(), groups.as_array()) {
                list.extend(new.iter().cloned());
            }
        }
    }
    events.retain(|_, groups| groups.as_array().is_none_or(|l| !l.is_empty()));
    Ok(root)
}

/// The config with our MCP server added (or, for `remove`, taken out), everything else kept as written.
pub fn merged_config(existing: &str, remove: bool, bin: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for line in existing.lines() {
        let header = line.trim_start().starts_with('[');
        if header {
            skipping = line.trim() == MCP_HEADER;
        }
        if !skipping {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !remove {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&mcp_block(bin));
    }
    out
}

fn backup(path: &Path, dry: bool) -> std::io::Result<()> {
    if path.is_file() && !dry {
        std::fs::copy(path, path.with_extension(format!(
            "{}.agentspaces-backup", path.extension().and_then(|e| e.to_str()).unwrap_or(""))))?;
    }
    Ok(())
}

fn write(path: &Path, text: &str, dry: bool) -> std::io::Result<()> {
    if dry {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)
}

/// Installs or removes the three parts; answers what it did, one line each.
pub fn apply(paths: &Paths, remove: bool, dry: bool) -> Result<Vec<String>, String> {
    let io = |what: &str, e: std::io::Error| format!("{what}: {e}");
    let mut done = Vec::new();
    let verb = match (remove, dry) {
        (_, true) => "would update",
        (false, false) => "updated",
        (true, false) => "cleaned",
    };

    let existing = std::fs::read_to_string(&paths.hooks).ok();
    let hooks = merged_hooks(existing.as_deref(), remove, &paths.bin)?;
    backup(&paths.hooks, dry).map_err(|e| io("backing up the hooks", e))?;
    write(&paths.hooks, &(serde_json::to_string_pretty(&hooks).unwrap_or_default() + "\n"), dry)
        .map_err(|e| io("writing the hooks", e))?;
    done.push(format!("{verb} {}", paths.hooks.display()));

    let config = std::fs::read_to_string(&paths.config).unwrap_or_default();
    let merged = merged_config(&config, remove, &paths.bin);
    if merged != config {
        backup(&paths.config, dry).map_err(|e| io("backing up the config", e))?;
        write(&paths.config, &merged, dry).map_err(|e| io("writing the config", e))?;
        done.push(format!("{verb} {}", paths.config.display()));
    }

    for (name, text) in SKILLS {
        let dir = paths.skills.join(name);
        if remove {
            let file = dir.join("SKILL.md");
            if std::fs::read_to_string(&file).is_ok_and(|t| t.contains(&format!("name: {name}"))) && !dry {
                std::fs::remove_dir_all(&dir).map_err(|e| io("removing a skill", e))?;
            }
        } else {
            write(&dir.join("SKILL.md"), text, dry).map_err(|e| io("writing a skill", e))?;
        }
    }
    done.push(format!("{} the {} skills in {}", if remove { if dry { "would remove" } else { "removed" } } else { verb },
                      SKILLS.len(), paths.skills.display()));
    Ok(done)
}

/// What is installed: each part, present or not.
pub fn status(paths: &Paths) -> Vec<(String, bool)> {
    let hooks: Option<Value> = std::fs::read_to_string(&paths.hooks).ok().and_then(|t| serde_json::from_str(&t).ok());
    let wanted: Value = serde_json::from_str(HOOKS).unwrap_or(Value::Null);
    let has = |event: &str| hooks.as_ref().and_then(|h| h["hooks"][event].as_array())
        .is_some_and(|l| l.iter().any(is_ours));
    let all_hooks = wanted["hooks"].as_object().into_iter().flatten().all(|(event, _)| has(event));
    let mcp = std::fs::read_to_string(&paths.config).is_ok_and(|t| t.lines().any(|l| l.trim() == MCP_HEADER));
    let skills = SKILLS.iter().all(|(name, _)| paths.skills.join(name).join("SKILL.md").is_file());
    vec![
        (format!("hooks in {}", paths.hooks.display()), all_hooks),
        (format!("MCP server in {}", paths.config.display()), mcp),
        (format!("skills in {}", paths.skills.display()), skills),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_hooks_and_config_are_kept_and_ours_replaced_once() {
        let theirs = r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "notify-send done"}]}]}}"#;
        let bin = "/Users/me/My Tools/agentspaces";
        let once = merged_hooks(Some(theirs), false, bin).unwrap();
        let twice = merged_hooks(Some(&once.to_string()), false, bin).unwrap();
        assert_eq!(once, twice, "running it again changes nothing");
        let stop = twice["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2, "theirs and ours: {stop:?}");
        assert!(stop.iter().any(|g| g["hooks"][0]["command"] == "notify-send done"));
        assert!(stop.iter().any(|g| g["hooks"][0]["command"] == "'/Users/me/My Tools/agentspaces' hook codex Stop"),
                "ours by full path, quoted for the shell: {stop:?}");
        // An install by bare name, from before full paths, is ours too: replaced, never doubled.
        let bare = merged_hooks(Some(theirs), false, "agentspaces").unwrap();
        assert_eq!(bare["hooks"]["Stop"].as_array().unwrap().iter().filter(|g| g["hooks"][0]["command"] == "agentspaces hook codex Stop").count(), 1);
        assert_eq!(merged_hooks(Some(&bare.to_string()), false, bin).unwrap(), once, "the bare install is upgraded in place");
        assert!(!is_our_command("notify-send hook codex done") && is_our_command("/usr/local/bin/agentspaces hook codex Stop"));
        let removed = merged_hooks(Some(&twice.to_string()), true, bin).unwrap();
        assert_eq!(removed["hooks"]["Stop"].as_array().unwrap().len(), 1);
        assert!(removed["hooks"].get("SessionStart").is_none(), "an event left empty goes");
        assert!(merged_hooks(Some("not json"), false, bin).is_err());

        let config = "model = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        let added = merged_config(config, false, "agentspaces");
        assert!(added.starts_with(config) && added.contains(MCP_HEADER));
        assert_eq!(merged_config(&added, false, "agentspaces"), added, "added once");
        assert_eq!(merged_config(&added, true, "agentspaces").trim_end(), config.trim_end(), "removed cleanly");
        let full = merged_config(&added, false, r#"C:\bin\"q"\agentspaces"#);
        assert!(full.contains(r#"command = "C:\\bin\\\"q\"\\agentspaces""#), "the path replaces the bare name, escaped: {full}");
        assert_eq!(full.matches(MCP_HEADER).count(), 1);
    }
}
