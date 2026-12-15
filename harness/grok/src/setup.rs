// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//! Owned native installation. TOML is parsed before adding/removing one exact marked stanza.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
pub const CONFIG_BLOCK: &str = "# BEGIN AgentSpaces Grok managed\n[mcp_servers.agentspaces]\ncommand = \"agentspaces\"\nargs = [\"mcp\", \"--harness\", \"grok\"]\n# END AgentSpaces Grok managed\n";
const RULE_START: &str = "<!-- BEGIN AgentSpaces Grok managed -->\n";
const RULE_END: &str = "<!-- END AgentSpaces Grok managed -->\n";
pub const SKILLS: [&str; 4] = [
    "agentspaces-coordinate",
    "agentspaces-memory",
    "agentspaces-delegate",
    "agentspaces-review",
];
fn rule_block() -> String {
    format!(
        "{RULE_START}{}{RULE_END}",
        include_str!("../native/agentspaces.md")
    )
}
pub fn files() -> BTreeMap<String, &'static str> {
    BTreeMap::from([
        (
            "hooks/agentspaces.json".into(),
            include_str!("../native/hooks.json"),
        ),
        (
            "skills/agentspaces-coordinate/SKILL.md".into(),
            include_str!("../native/skills/agentspaces-coordinate/SKILL.md"),
        ),
        (
            "skills/agentspaces-memory/SKILL.md".into(),
            include_str!("../native/skills/agentspaces-memory/SKILL.md"),
        ),
        (
            "skills/agentspaces-delegate/SKILL.md".into(),
            include_str!("../native/skills/agentspaces-delegate/SKILL.md"),
        ),
        (
            "skills/agentspaces-review/SKILL.md".into(),
            include_str!("../native/skills/agentspaces-review/SKILL.md"),
        ),
    ])
}
fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn digest() -> String {
    hash(&format!("{}{}{:?}", CONFIG_BLOCK, rule_block(), files()))
}
/// What an earlier build installed, read back from disk: its config block, its rule block and its owned files
/// (the same paths as this build's). An untouched installation hashes to the digest its receipt recorded, the
/// same way [`digest`] hashes this build's.
type Owned = (String, String, BTreeMap<String, String>);
fn installed(root: &Path) -> Result<Owned, String> {
    let block = |text: &str, start: &str, end: &str| -> Option<String> {
        let from = text.find(start)?;
        let to = text[from..].find(end)? + from + end.len();
        Some(text[from..to].to_string())
    };
    let config = read(&root.join("config.toml"))?;
    let rules = read(&root.join("AGENTS.md"))?;
    let cfg = block(&config, "# BEGIN AgentSpaces Grok managed\n", "# END AgentSpaces Grok managed\n")
        .ok_or("the owned config block is missing")?;
    let rule = block(&rules, RULE_START, RULE_END).ok_or("the owned rule block is missing")?;
    let mut owned = BTreeMap::new();
    for path in files().keys() {
        owned.insert(path.clone(), read(&root.join(path))?);
    }
    Ok((cfg, rule, owned))
}
fn digest_of((cfg, rule, owned): &Owned) -> String {
    hash(&format!("{cfg}{rule}{owned:?}"))
}
/// The content a receipt owns: this build's, or an earlier build's read back and verified against the receipt.
fn owned_by(root: &Path, record: &Value) -> Result<Owned, String> {
    if record["digest"] == digest() {
        return Ok((CONFIG_BLOCK.into(), rule_block(), files().into_iter().map(|(k, v)| (k, v.to_string())).collect()));
    }
    let earlier = installed(root)?;
    if record["digest"].as_str() != Some(digest_of(&earlier).as_str()) {
        return Err("the installation differs from what its receipt recorded (modified, or not ours); kept unchanged".into());
    }
    Ok(earlier)
}
fn receipt(home: &Path) -> PathBuf {
    home.join("grok/receipt.json")
}
fn read(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}
fn write(path: &Path, text: &str) -> Result<(), String> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("linked file kept: {}", path.display()));
    }
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn parse(text: &str) -> Result<toml::Table, String> {
    toml::from_str(text).map_err(|e| format!("Grok TOML is invalid; kept unchanged: {e}"))
}
fn append(text: &str, block: &str) -> String {
    format!(
        "{text}{}{block}",
        if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        }
    )
}
fn strings(value: &Value) -> Vec<&str> {
    match value {
        Value::String(s) => vec![s],
        Value::Array(a) => a.iter().flat_map(strings).collect(),
        Value::Object(m) => m.values().flat_map(strings).collect(),
        _ => vec![],
    }
}
fn sourced(value: &Value, path: &Path) -> bool {
    strings(value).contains(&path.to_string_lossy().as_ref())
}
/// Grok reports the global rule file as it found it on disk: `Agents.md` for the `AGENTS.md` setup wrote, on a
/// case-insensitive file system such as macOS's (observed, grok 2.0.15).
fn global_rule(root: &Path, path: &Path) -> bool {
    path.parent() == Some(root)
        && path.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("AGENTS.md"))
}
fn enabled(value: &Value) -> bool {
    value["disabled"] != true && value["enabled"] != false
}
/// The pinned first-party InspectReport schema is a prerequisite, not a guessed CLI-name check.
pub fn inspect(text: &str, root: &Path, require_owned: bool) -> Result<Value, String> {
    let report: Value =
        serde_json::from_str(text).map_err(|_| "grok inspect --json did not return JSON")?;
    if report["grokVersion"]
        .as_str()
        .is_none_or(|v| v.trim().is_empty())
        || [
            "hooks",
            "skills",
            "projectInstructions",
            "mcpServers",
            "plugins",
        ]
        .iter()
        .any(|k| !report[k].is_array())
    {
        return Err("unrecognized first-party Grok inspect schema; no files changed; check the installed grok binary/version".into());
    }
    for plugin in report["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| enabled(p))
    {
        if plugin["name"]
            .as_str()
            .is_some_and(|n| n.to_ascii_lowercase().contains("agentspaces"))
        {
            return Err("AgentSpaces plugin is already loaded by Grok; direct/native and compatibility activation must not overlap; disable that Grok-loaded plugin only".into());
        }
    }
    let mut native_hooks = 0;
    for h in report["hooks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| enabled(h))
    {
        let target = h["target"].as_str().unwrap_or("");
        if target.contains("agentspaces hook") {
            let expected = crate::EVENTS
                .iter()
                .any(|e| target == format!("agentspaces hook grok {e}"));
            if !expected || !sourced(&h["source"], &root.join("hooks")) {
                return Err("conflicting AgentSpaces hook loaded by Grok; disable only that Grok-loaded component in /hooks or /plugins, then inspect again; Claude/Codex installations were kept".into());
            }
            native_hooks += 1;
        }
    }
    if native_hooks > crate::EVENTS.len() {
        return Err("duplicate native AgentSpaces hooks loaded; inspect /hooks origins".into());
    }
    let mut servers = 0;
    for m in report["mcpServers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| enabled(m))
    {
        let target = m["target"].as_str().unwrap_or("");
        let name = m["name"].as_str().unwrap_or("");
        if name == "agentspaces"
            || target
                .split_whitespace()
                .next()
                .is_some_and(|t| Path::new(t).file_name().is_some_and(|n| n == "agentspaces"))
        {
            if name != "agentspaces"
                || target != "agentspaces"
                || m["transport"] != "stdio"
                || !sourced(&m["source"], &root.join("config.toml"))
            {
                return Err("AgentSpaces MCP origin is imported, shadowed or foreign; resolve only the Grok-scoped conflict using inspect and /mcps".into());
            }
            servers += 1;
        }
    }
    if servers > 1 {
        return Err("duplicate AgentSpaces MCP servers loaded".into());
    }
    if require_owned {
        let hook_events: std::collections::BTreeSet<_> = report["hooks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|h| enabled(h) && sourced(&h["source"], &root.join("hooks")))
            .filter_map(|h| h["target"].as_str())
            .filter(|target| {
                crate::EVENTS
                    .iter()
                    .any(|e| *target == format!("agentspaces hook grok {e}"))
            })
            .collect();
        let rules = report["projectInstructions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| enabled(r) && r["path"].as_str().is_some_and(|p| global_rule(root, Path::new(p))));
        let skills = SKILLS.iter().all(|name| {
            report["skills"].as_array().unwrap().iter().any(|s| {
                enabled(s)
                    && s["name"] == *name
                    && sourced(&s["source"], &root.join(format!("skills/{name}/SKILL.md")))
            })
        });
        if hook_events.len() != crate::EVENTS.len() || servers != 1 || !rules || !skills {
            return Err("owned Grok components are not all effectively discovered/enabled; inspect /hooks, /skills, /mcps and grok inspect; staged files retained for diagnosis".into());
        }
    }
    Ok(
        json!({"version":report["grokVersion"],"hooks":native_hooks,"mcpServers":servers,"effectiveOwned":require_owned}),
    )
}
fn check(root: &Path, record: &Value) -> Result<(), String> {
    if record["schemaVersion"] != 1
        || record["digest"] != digest()
        || record["root"].as_str() != root.to_str()
    {
        return Err("receipt does not match this Grok package/root; kept unchanged".into());
    }
    for (path, content) in files() {
        if read(&root.join(&path))? != content {
            return Err(format!("modified owned file kept: {path}"));
        }
    }
    for (path, block) in [
        ("config.toml", CONFIG_BLOCK.to_string()),
        ("AGENTS.md", rule_block()),
    ] {
        let text = read(&root.join(path))?;
        if text.matches(&block).count() != 1 {
            return Err(format!("modified/missing owned block kept: {path}"));
        }
    }
    parse(&read(&root.join("config.toml"))?)?;
    Ok(())
}
pub fn install(
    home: &Path,
    root: &Path,
    dry: bool,
    native: &mut impl FnMut(&[String]) -> Result<String, String>,
) -> Result<Vec<String>, String> {
    if dry {
        return Ok(vec![
            format!(
                "would inspect first-party grok and conflicts; merge owned hooks, MCP, global AGENTS.md block and four skills under {}",
                root.display()
            ),
            "dry run: no files, native processes, resident or model started".into(),
        ]);
    }
    let discovery = inspect(&native(&["inspect".into(), "--json".into()])?, root, false)?;
    let mut upgraded = false;
    if receipt(home).exists() {
        let record: Value =
            serde_json::from_str(&read(&receipt(home))?).map_err(|e| e.to_string())?;
        if record["digest"] != digest() {
            // An earlier build's installation: verified against its receipt, removed, then installed fresh.
            uninstall(home, root, false)?;
            upgraded = true;
        } else {
            check(root, &record)?;
        }
    }
    if !receipt(home).exists() {
        let config = read(&root.join("config.toml"))?;
        let rules = read(&root.join("AGENTS.md"))?;
        let parsed = parse(&config)?;
        if parsed
            .get("mcp_servers")
            .and_then(toml::Value::as_table)
            .is_some_and(|t| t.contains_key("agentspaces"))
            || config.contains("# BEGIN AgentSpaces Grok managed")
            || rules.contains(RULE_START)
        {
            return Err(
                "foreign or unreceipted AgentSpaces MCP/rule block collision; kept unchanged"
                    .into(),
            );
        }
        for path in files().keys() {
            if root.join(path).exists() {
                return Err(format!(
                    "foreign owned-path collision: {path}; kept unchanged"
                ));
            }
        }
        for path in [root.join("config.toml"), root.join("AGENTS.md")] {
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(format!("linked shared file kept: {}", path.display()));
            }
        }
        let merged = append(&config, CONFIG_BLOCK);
        parse(&merged)?;
        // Backup preexisting shared files before changes; never include their content in diagnostics/receipts.
        let backup = home.join("grok/backups").join(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_string(),
        );
        write(&backup.join("config.toml"), &config)?;
        write(&backup.join("AGENTS.md"), &rules)?;
        for (path, content) in files() {
            write(&root.join(path), content)?;
        }
        write(&root.join("config.toml"), &merged)?;
        write(&root.join("AGENTS.md"), &append(&rules, &rule_block()))?;
        write(&receipt(home),&json!({"schemaVersion":1,"digest":digest(),"root":root,"clientVersion":discovery["version"],"effectiveDiscovery":false,"liveCertified":false,"backup":backup}).to_string())?;
    }
    // Keep a pending receipt on discovery failure, so diagnosis and retry/uninstall remain possible.
    inspect(&native(&["inspect".into(), "--json".into()])?, root, true)?;
    let mut record: Value =
        serde_json::from_str(&read(&receipt(home))?).map_err(|e| e.to_string())?;
    record["effectiveDiscovery"] = json!(true);
    write(&receipt(home), &record.to_string())?;
    let mut out = vec!["owned native Grok components installed and effective discovery verified; model adoption remains unverified".to_string()];
    if upgraded {
        out.insert(0, "the earlier build's components were verified against their receipt and replaced".into());
    }
    Ok(out)
}
pub fn uninstall(home: &Path, root: &Path, dry: bool) -> Result<Vec<String>, String> {
    if !receipt(home).exists() {
        return Ok(vec![
            "no owned Grok installation; other components kept".into(),
        ]);
    }
    let record: Value = serde_json::from_str(&read(&receipt(home))?).map_err(|e| e.to_string())?;
    if record["schemaVersion"] != 1 || record["root"].as_str() != root.to_str() {
        return Err("receipt does not match this Grok root; kept unchanged".into());
    }
    let (owned_config, owned_rule, owned_files) = owned_by(root, &record)?;
    if dry {
        return Ok(vec!["would remove only unchanged owned files/blocks; preserve modifications and backups; no changes".into()]);
    }
    let mut kept = Vec::new();
    for (path, content) in &owned_files {
        let path = root.join(path);
        if &read(&path)? == content {
            std::fs::remove_file(path).map_err(|e| e.to_string())?;
        } else if path.exists() {
            kept.push(path.display().to_string());
        }
    }
    for (path, block) in [
        ("config.toml", owned_config),
        ("AGENTS.md", owned_rule),
    ] {
        let path = root.join(path);
        let text = read(&path)?;
        if text.matches(&block).count() == 1 {
            let changed = text.replacen(&block, "", 1);
            if path.ends_with("config.toml") {
                parse(&changed)?;
            }
            write(&path, &changed)?;
        } else if text.contains(if path.ends_with("config.toml") {
            "# BEGIN AgentSpaces Grok managed"
        } else {
            RULE_START
        }) {
            kept.push(path.display().to_string());
        }
    }
    if kept.is_empty() {
        std::fs::remove_file(receipt(home)).map_err(|e| e.to_string())?;
    } else {
        return Err(format!(
            "modified files/blocks kept (receipt retained): {}",
            kept.join(", ")
        ));
    }
    Ok(vec![
        "owned native Grok components removed; unrelated content, Claude/Codex and backups kept"
            .into(),
    ])
}
pub fn status(
    home: &Path,
    root: &Path,
    native: &mut impl FnMut(&[String]) -> Result<String, String>,
) -> Result<Vec<String>, String> {
    let ownership = read(&receipt(home))
        .and_then(|text| {
            serde_json::from_str::<Value>(&text)
                .map_err(|_| "no readable owned Grok receipt".into())
        })
        .and_then(|record| check(root, &record));
    let discovered = native(&["inspect".into(), "--json".into()]);
    let effective = discovered
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|text| inspect(text, root, true));
    let lines=vec![format!("owned files/blocks: {}",ownership.as_ref().map(|_|"intact".to_string()).unwrap_or_else(Clone::clone)),
        format!("native component discovery/enablement: {}",effective.as_ref().map(|d|format!("verified, Grok {}",d["version"])).unwrap_or_else(Clone::clone)),
        "MCP connectivity: not tested by file/discovery status; run grok mcp doctor agentspaces --json".into(),
        "tool permissions: inspect /mcps in client; no approval settings changed".into(),
        "attribution: unique registered PID or explicit bridge scope; context: PreToolUse and model-requested; Stop: reminder once after edits".into(),
        "model adoption: unverified; Agents Window: not certified".into()];
    if ownership.is_err() || effective.is_err() {
        Err(lines.join("\n"))
    } else {
        Ok(lines)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn scratch() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        std::env::temp_dir().join(format!(
            "grok-setup-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    }
    fn report(root: &Path, loaded: bool) -> Value {
        let hooks = if loaded {
            crate::EVENTS.iter().map(|e|json!({"event":e,"target":format!("agentspaces hook grok {e}"),"source":{"path":root.join("hooks")}})).collect::<Vec<_>>()
        } else {
            vec![]
        };
        let skills = if loaded {
            SKILLS.iter().map(|s|json!({"name":s,"source":{"path":root.join(format!("skills/{s}/SKILL.md"))}})).collect::<Vec<_>>()
        } else {
            vec![]
        };
        json!({"grokVersion":"source-fixture","hooks":hooks,"skills":skills,"plugins":[],"projectInstructions":if loaded{json!([{"path":root.join("AGENTS.md")}])}else{json!([])},"mcpServers":if loaded{json!([{"name":"agentspaces","transport":"stdio","target":"agentspaces","source":{"path":root.join("config.toml")}}])}else{json!([])}})
    }
    #[test]
    fn the_global_rule_matches_as_grok_reports_it() {
        let root = Path::new("/home/user/.grok");
        assert!(global_rule(root, Path::new("/home/user/.grok/Agents.md")));
        assert!(global_rule(root, Path::new("/home/user/.grok/AGENTS.md")));
        assert!(!global_rule(root, Path::new("/home/user/project/AGENTS.md")));
        assert!(!global_rule(root, Path::new("/home/user/.grok/OTHER.md")));
    }
    #[test]
    fn an_earlier_build_is_upgraded_and_a_modified_one_is_kept() {
        let home = scratch();
        let root = home.join("native");
        write(&root.join("config.toml"), "model = 'm'\n").unwrap();
        write(&root.join("AGENTS.md"), "Mine.\n").unwrap();
        let mut native = |_: &[String]| Ok(report(&root, root.join("hooks/agentspaces.json").exists()).to_string());
        install(&home, &root, false, &mut native).unwrap();
        // As if an earlier build had installed a different skill: its receipt records that content's digest.
        let skill = root.join("skills/agentspaces-memory/SKILL.md");
        write(&skill, "an earlier build's skill\n").unwrap();
        let mut record: Value = serde_json::from_str(&read(&receipt(&home)).unwrap()).unwrap();
        record["digest"] = json!(digest_of(&installed(&root).unwrap()));
        write(&receipt(&home), &record.to_string()).unwrap();
        let out = install(&home, &root, false, &mut native).unwrap();
        assert!(out[0].contains("replaced"), "{out:?}");
        assert_eq!(read(&skill).unwrap(), files()["skills/agentspaces-memory/SKILL.md"]);
        assert!(read(&root.join("config.toml")).unwrap().starts_with("model = 'm'\n"));
        assert_eq!(read(&root.join("config.toml")).unwrap().matches(CONFIG_BLOCK).count(), 1);
        // An earlier build's installation the user changed since: kept, with a diagnostic.
        write(&skill, "an earlier build's skill\n").unwrap();
        let mut record: Value = serde_json::from_str(&read(&receipt(&home)).unwrap()).unwrap();
        record["digest"] = json!(digest_of(&installed(&root).unwrap()));
        write(&receipt(&home), &record.to_string()).unwrap();
        write(&skill, "the user edited this\n").unwrap();
        assert!(install(&home, &root, false, &mut native).unwrap_err().contains("differs"));
        assert_eq!(read(&skill).unwrap(), "the user edited this\n");
        std::fs::remove_dir_all(home).ok();
    }
    #[test]
    fn owned_install_preserves_toml_comments_rules_and_is_idempotent() {
        let home = scratch();
        let root = home.join("native");
        let original =
            "# keep comment\nmodel = 'user-model'\n[mcp_servers.other]\ncommand = 'other'\n";
        write(&root.join("config.toml"), original).unwrap();
        write(&root.join("AGENTS.md"), "User conventions.\n").unwrap();
        let mut native = |_: &[String]| {
            Ok(report(&root, root.join("hooks/agentspaces.json").exists()).to_string())
        };
        install(&home, &root, true, &mut |_| {
            panic!("dry run invoked native")
        })
        .unwrap();
        assert!(!receipt(&home).exists());
        install(&home, &root, false, &mut native).unwrap();
        let once = read(&root.join("config.toml")).unwrap();
        install(&home, &root, false, &mut native).unwrap();
        assert_eq!(read(&root.join("config.toml")).unwrap(), once);
        assert!(once.starts_with(original));
        assert_eq!(
            parse(&once).unwrap()["mcp_servers"]["other"]["command"].as_str(),
            Some("other")
        );
        uninstall(&home, &root, true).unwrap();
        assert!(receipt(&home).exists());
        uninstall(&home, &root, false).unwrap();
        assert_eq!(read(&root.join("config.toml")).unwrap(), original);
        assert_eq!(
            read(&root.join("AGENTS.md")).unwrap(),
            "User conventions.\n"
        );
        std::fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn conflicts_and_changed_files_are_preserved() {
        let home = scratch();
        let root = home.join("native");
        write(
            &root.join("config.toml"),
            "[mcp_servers.agentspaces]\ncommand='foreign'\n",
        )
        .unwrap();
        let mut native = |_: &[String]| {
            Ok(report(&root, root.join("hooks/agentspaces.json").exists()).to_string())
        };
        assert!(
            install(&home, &root, false, &mut native)
                .unwrap_err()
                .contains("collision")
        );
        assert!(!receipt(&home).exists());
        write(&root.join("config.toml"), "bad = [\n").unwrap();
        assert!(install(&home, &root, false, &mut native).is_err());
        write(&root.join("config.toml"), "").unwrap();
        install(&home, &root, false, &mut native).unwrap();
        write(&root.join("hooks/agentspaces.json"), "user modification").unwrap();
        assert!(
            install(&home, &root, false, &mut native)
                .unwrap_err()
                .contains("modified")
        );
        assert!(
            uninstall(&home, &root, false)
                .unwrap_err()
                .contains("modified")
        );
        assert_eq!(
            read(&root.join("hooks/agentspaces.json")).unwrap(),
            "user modification"
        );
        assert!(receipt(&home).exists());
        std::fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn effective_discovery_detects_compatibility_shadowing_disabled_and_unknown_clients() {
        let root = Path::new("/native");
        let mut r = report(root, true);
        assert!(inspect(&r.to_string(), root, true).is_ok());
        r["hooks"].as_array_mut().unwrap().push(json!({"event":"Stop","target":"user-notification.sh","source":{"path":root.join("hooks")}}));
        assert!(
            inspect(&r.to_string(), root, true).is_ok(),
            "unrelated user hooks coexist with owned hooks"
        );
        r["hooks"][0]["target"] = json!("agentspaces hook claude-code SessionStart");
        assert!(
            inspect(&r.to_string(), root, false)
                .unwrap_err()
                .contains("conflicting")
        );
        r = report(root, true);
        r["mcpServers"][0]["source"] = json!({"path":"/project/.mcp.json"});
        assert!(inspect(&r.to_string(), root, true).is_err());
        r = report(root, true);
        r["skills"][0]["disabled"] = json!(true);
        assert!(inspect(&r.to_string(), root, true).is_err());
        r = report(root, true);
        r["hooks"][0]["disabled"] = json!(true);
        assert!(inspect(&r.to_string(), root, true).is_err());
        assert!(inspect("{}", root, false).is_err());
        assert!(inspect("not JSON", root, false).is_err());
    }
    #[test]
    fn discovery_failure_leaves_owned_pending_receipt_for_retry() {
        let home = scratch();
        let root = home.join("native");
        let mut native = |_: &[String]| Ok(report(&root, false).to_string());
        assert!(
            install(&home, &root, false, &mut native)
                .unwrap_err()
                .contains("not all")
        );
        assert!(receipt(&home).exists());
        let r: Value = serde_json::from_str(&read(&receipt(&home)).unwrap()).unwrap();
        assert_eq!(r["effectiveDiscovery"], false);
        uninstall(&home, &root, false).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }
}
