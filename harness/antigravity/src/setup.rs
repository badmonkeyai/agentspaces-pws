// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
//! Owned native package staging. Native commands are supplied by the caller (fake in tests).
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const NAME: &str = "agentspaces";
pub const RECEIPT: &str = "receipt.json";
const SKILLS: [&str; 4] = ["agentspaces-coordinate", "agentspaces-memory", "agentspaces-delegate", "agentspaces-review"];

/// The program the shipped MCP config and hooks name by bare name.
const SHIPPED: &str = "agentspaces";

/// A word as a POSIX shell reads it back: as it is when it holds only safe characters, else single-quoted.
fn shell_word(word: &str) -> String {
    if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+:@,=%".contains(c)) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// A string's JSON form without its quotes, to splice into the shipped JSON.
fn json_inner(text: &str) -> String {
    let quoted = serde_json::to_string(text).unwrap_or_default();
    quoted[1..quoted.len() - 1].to_string()
}

/// The package's files, the MCP server and the hooks naming `bin` (the caller's full path to the binary) in
/// place of the bare name: an Antigravity started with a PATH that leaves out the binary's folder still runs them.
/// The bare name gives the shipped files unchanged.
pub fn files(bin: &str) -> BTreeMap<String, String> {
    let mcp = include_str!("../plugin/mcp_config.json")
        .replace(&format!("\"command\": \"{SHIPPED}\""), &format!("\"command\": \"{}\"", json_inner(bin)));
    let hooks = include_str!("../plugin/hooks.json")
        .replace(&format!("\"command\": \"{SHIPPED} "), &format!("\"command\": \"{} ", json_inner(&shell_word(bin))));
    let mut files: BTreeMap<String, String> = BTreeMap::from([
        ("plugin.json".into(), include_str!("../plugin/plugin.json").into()),
        ("mcp_config.json".into(), mcp),
        ("hooks.json".into(), hooks),
        ("rules/agentspaces.md".into(), include_str!("../plugin/rules/agentspaces.md").into()),
        ("assets/logo.svg".into(), include_str!("../plugin/assets/logo.svg").into()),
    ]);
    let contents = [
        include_str!("../plugin/skills/agentspaces-coordinate/SKILL.md"),
        include_str!("../plugin/skills/agentspaces-memory/SKILL.md"),
        include_str!("../plugin/skills/agentspaces-delegate/SKILL.md"),
        include_str!("../plugin/skills/agentspaces-review/SKILL.md"),
    ];
    for (name, content) in SKILLS.into_iter().zip(contents) { files.insert(format!("skills/{name}/SKILL.md"), content.into()); }
    files
}
fn hash(bytes: &[u8]) -> String { Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect() }
fn digest(bin: &str) -> String {
    let mut all = String::new();
    for (path, content) in files(bin) { all.push_str(&path); all.push_str(&hash(content.as_bytes())); }
    hash(all.as_bytes())
}
/// The digest of a staged package directory, hashed as [`digest`] hashes this build's files: an untouched package
/// hashes to the digest its receipt recorded, whichever build staged it.
fn dir_digest(dir: &Path) -> Result<String, String> {
    let mut files = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let (path, kind) = (entry.path(), entry.file_type().map_err(|e| e.to_string())?);
            if kind.is_symlink() {
                return Err(format!("refusing a linked package file: {}", path.display()));
            }
            if kind.is_dir() {
                stack.push(path);
            } else {
                let rel = path.strip_prefix(dir).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
                files.insert(rel, hash(&std::fs::read(&path).map_err(|e| e.to_string())?));
            }
        }
    }
    let mut all = String::new();
    for (path, h) in files { all.push_str(&path); all.push_str(&h); }
    Ok(hash(all.as_bytes()))
}
/// The package a receipt owns, verified: the staged directory it names, under this home, untouched.
fn owned_package(home: &Path, receipt: &Value) -> Result<PathBuf, String> {
    if receipt["schemaVersion"] != 1 || receipt["name"] != NAME {
        return Err("unrecognized Antigravity installation receipt; kept unchanged".into());
    }
    let path = PathBuf::from(receipt["package"].as_str().unwrap_or(""));
    if !path.starts_with(home.join("antigravity/packages")) || receipt["digest"].as_str() != Some(dir_digest(&path)?.as_str()) {
        return Err("the staged package was modified, or differs from what its receipt recorded; nothing removed".into());
    }
    Ok(path)
}
fn read(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Persistent staged packages stay at immutable paths because a client may reference them in place.
pub fn package_path(home: &Path, bin: &str) -> PathBuf { home.join("antigravity/packages").join(digest(bin)) }
pub fn receipt_path(home: &Path) -> PathBuf { home.join("antigravity").join(RECEIPT) }

fn check_package(path: &Path, bin: &str) -> Result<(), String> {
    for (name, content) in files(bin) {
        let file = path.join(name);
        if std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!("refusing a linked package file: {}", file.display()));
        }
        let held = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        if held != content.as_bytes() { return Err(format!("modified package file kept: {}", file.display())); }
    }
    Ok(())
}

/// Parse only the documented plugin identity; an unfamiliar response is a diagnostic, never proof of absence.
pub fn installed(list: &str) -> Result<bool, String> {
    let value: Value = serde_json::from_str(list).map_err(|e| format!("agy plugin list is not JSON: {e}"))?;
    let entries = value.as_array().or_else(|| value.get("plugins").and_then(Value::as_array))
        .ok_or("unrecognized agy plugin list schema; inspect it before installing")?;
    if entries.iter().any(|p| p.get("name").and_then(Value::as_str).is_none()) {
        return Err("unrecognized plugin identity in agy plugin list".into());
    }
    Ok(entries.iter().any(|p| p["name"] == NAME))
}

fn identity(list: &str) -> Result<Option<Value>, String> {
    installed(list)?;
    let value: Value = serde_json::from_str(list).map_err(|e| e.to_string())?;
    let entries = value.as_array().or_else(|| value.get("plugins").and_then(Value::as_array)).unwrap();
    let matching: Vec<_> = entries.iter().filter(|p| p["name"] == NAME).collect();
    if matching.len() > 1 { return Err("multiple agentspaces plugin identities; inspect before changing them".into()); }
    Ok(matching.first().map(|p| (*p).clone()))
}
/// The fields that say which plugin this is. `enabled`, `version` and `skills` change when the user
/// disables the plugin or the client updates, which must not make our own installation look foreign.
const IDENTITY: [&str; 3] = ["name", "path", "source"];
fn verify_identity(receipt: &Value, current: &Value) -> Result<(), String> {
    let held = receipt.get("nativeIdentity").unwrap_or(&Value::Null);
    if IDENTITY.iter().any(|k| held.get(k) != current.get(k)) {
        return Err("native plugin metadata changed since installation; keep it and inspect ownership".into());
    }
    Ok(())
}

/// No user profile is edited directly. `native` invokes agy with each argument passed separately.
pub fn install(home: &Path, bin: &str, dry: bool, native: &mut impl FnMut(&[String]) -> Result<String, String>) -> Result<Vec<String>, String> {
    let path = package_path(home, bin);
    if dry {
        return Ok(vec![format!("would stage owned native package at {}", path.display()),
            "would inspect existing plugins, validate --strict, then install with agy; no files or processes changed".into()]);
    }
    // An earlier build's installation: verified against its receipt, uninstalled, then this build installed.
    let mut upgraded = false;
    if receipt_path(home).exists() && read(&receipt_path(home))?["digest"] != digest(bin) {
        uninstall(home, false, native)?;
        upgraded = true;
    }
    let version = native(&["--version".into()])?;
    let current = identity(&native(&["plugin".into(), "list".into(), "--json".into()])?)?;
    let present = current.is_some();
    let receipt = if receipt_path(home).exists() { Some(read(&receipt_path(home))?) } else { None };
    if present && receipt.is_none() { return Err("an agentspaces plugin is already installed without our receipt; keep it and resolve the collision first".into()); }
    if let Some(old) = &receipt {
        if old["schemaVersion"] != 1 || old["name"] != NAME {
            return Err("unrecognized Antigravity installation receipt; kept unchanged".into());
        }
        if let Some(current) = &current { verify_identity(old, current)?; }
        if old["digest"] != digest(bin) {
            return Err("an older owned package is recorded; uninstall it before installing this build".into());
        }
    }
    if path.exists() { check_package(&path, bin)?; }
    else {
        for (name, content) in files(bin) {
            let file = path.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::write(file, content).map_err(|e| e.to_string())?;
        }
    }
    native(&["plugin".into(), "validate".into(), "--strict".into(), path.to_string_lossy().into_owned()])?;
    if !present { native(&["plugin".into(), "install".into(), path.to_string_lossy().into_owned()])?; }
    let native_identity = identity(&native(&["plugin".into(), "list".into(), "--json".into()])?)?
        .ok_or("agy did not report the plugin installed; no success receipt written")?;
    let receipt = json!({"schemaVersion":1,"name":NAME,"digest":digest(bin),"clientVersion":version.trim(),
        "package":path,"nativeIdentity":native_identity,"nativeValidated":true,"liveCertified":false});
    std::fs::write(receipt_path(home), format!("{}\n", serde_json::to_string_pretty(&receipt).unwrap())).map_err(|e| e.to_string())?;
    let mut out = vec![format!("native package installed: {}", path.display()),
        "native validation passed; live CLI adoption and App/IDE attribution remain unverified".to_string()];
    if upgraded {
        out.insert(0, "the earlier build's package was verified against its receipt and replaced".into());
    }
    Ok(out)
}

pub fn uninstall(home: &Path, dry: bool, native: &mut impl FnMut(&[String]) -> Result<String, String>) -> Result<Vec<String>, String> {
    if !receipt_path(home).exists() { return Ok(vec!["no owned Antigravity installation; other plugins kept".into()]); }
    let receipt = read(&receipt_path(home))?;
    owned_package(home, &receipt)?;
    if dry { return Ok(vec!["would uninstall only our native plugin and remove its owned receipt; no changes".into()]); }
    if let Some(current) = identity(&native(&["plugin".into(), "list".into(), "--json".into()])?)? {
        verify_identity(&receipt, &current)?;
        native(&["plugin".into(), "uninstall".into(), NAME.into()])?;
        if installed(&native(&["plugin".into(), "list".into(), "--json".into()])?)? {
            return Err("plugin is still reported installed; receipt retained".into());
        }
    }
    std::fs::remove_file(receipt_path(home)).map_err(|e| e.to_string())?;
    // Keep immutable staged bytes: older client processes may still reference them.
    Ok(vec!["owned native plugin uninstalled; user profiles and staged package bytes kept".into()])
}

pub fn status(home: &Path, bin: &str) -> Vec<String> {
    let path = package_path(home, bin);
    let owned = receipt_path(home).is_file();
    let intact = path.is_dir() && check_package(&path, bin).is_ok();
    vec![format!("owned receipt: {owned}"), format!("staged package intact: {intact}"),
        "contract: documented 2026-12-12; installed-client version must be validated".into(),
        "live CLI adoption: unverified; App/IDE: not certified".into(),
        "session end: lease expiry; pre-compaction hook: unavailable; plans/final messages: not captured".into(),
        "MCP connection/permissions: inspect in Antigravity /mcp; conversation attribution: PID when unambiguous, otherwise bridge-scoped".into()]
}

#[cfg(test)]
mod tests {
    use super::*;
    const BIN: &str = "/opt/agentspaces/bin/agentspaces";
    #[test]
    fn the_mcp_server_and_hooks_name_the_binary_by_full_path() {
        let shipped = files(SHIPPED);
        assert_eq!(shipped["hooks.json"], include_str!("../plugin/hooks.json"), "the bare name leaves the files as shipped");
        let full = files("/Users/me/My Tools/agentspaces");
        let mcp: Value = serde_json::from_str(&full["mcp_config.json"]).unwrap();
        assert_eq!(mcp["mcpServers"]["agentspaces"]["command"], "/Users/me/My Tools/agentspaces");
        let hooks: Value = serde_json::from_str(&full["hooks.json"]).unwrap();
        assert_eq!(hooks["agentspaces"]["SessionStart"][0]["command"], "'/Users/me/My Tools/agentspaces' hook antigravity SessionStart");
        assert!(!full["hooks.json"].contains("\"agentspaces hook"), "no hook left by bare name");
        assert_ne!(digest(BIN), digest(SHIPPED), "a package per path, so a move installs afresh");
    }
    fn temp() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        std::env::temp_dir().join(format!("antigravity-setup-{}-{}", std::process::id(), NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed)))
    }
    #[test]
    fn install_is_owned_idempotent_and_preserves_modified_files() {
        let home = temp(); let mut present = false; let mut installs = 0;
        let mut native = |args: &[String]| -> Result<String,String> {
            if args == ["--version"] { return Ok("fixture-client".into()); }
            if args.starts_with(&["plugin".into(),"list".into()]) { return Ok(if present {r#"[{"name":"agentspaces"}]"#} else {"[]"}.into()); }
            if args.starts_with(&["plugin".into(),"install".into()]) {present=true;installs+=1;}
            if args.starts_with(&["plugin".into(),"uninstall".into()]) {present=false;}
            Ok(String::new())
        };
        install(&home,BIN,true,&mut native).unwrap(); assert!(!home.exists());
        install(&home,BIN,false,&mut native).unwrap(); install(&home,BIN,false,&mut native).unwrap();
        std::fs::write(package_path(&home,BIN).join("rules/agentspaces.md"),"user edited this").unwrap();
        assert!(install(&home,BIN,false,&mut native).unwrap_err().contains("modified"));
        assert!(uninstall(&home,false,&mut native).unwrap_err().contains("modified"));
        assert_eq!(installs,1);
        std::fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn an_earlier_build_is_upgraded_and_a_modified_package_is_kept() {
        // The earlier build's plugin is installed in the client.
        let home = temp(); let mut present = true;
        let mut native = |args: &[String]| -> Result<String, String> {
            if args.get(1).is_some_and(|s| s == "install") { present = true; }
            if args.get(1).is_some_and(|s| s == "uninstall") { present = false; }
            Ok(if args.get(1).is_some_and(|s| s == "list") { if present { r#"[{"name":"agentspaces","path":"/p","source":"antigravity","enabled":true}]"# } else { "[]" } } else { "fixture" }.into())
        };
        // As if an earlier build had staged a different package: its own directory and digest in the receipt.
        let old = home.join("antigravity/packages/earlier");
        std::fs::create_dir_all(old.join("skills")).unwrap();
        std::fs::write(old.join("plugin.json"), "{}").unwrap();
        std::fs::write(old.join("skills/one.md"), "earlier").unwrap();
        std::fs::write(receipt_path(&home), json!({"schemaVersion":1,"name":NAME,"digest":dir_digest(&old).unwrap(),
            "package":old,"nativeIdentity":{"name":NAME,"path":"/p","source":"antigravity"}}).to_string()).unwrap();
        let out = install(&home, BIN, false, &mut native).unwrap();
        assert!(out[0].contains("replaced"), "{out:?}");
        assert_eq!(read(&receipt_path(&home)).unwrap()["digest"], digest(BIN));
        // A staged package changed since it was recorded: nothing removed.
        std::fs::write(receipt_path(&home), json!({"schemaVersion":1,"name":NAME,"digest":dir_digest(&old).unwrap(),
            "package":old,"nativeIdentity":{"name":NAME,"path":"/p","source":"antigravity"}}).to_string()).unwrap();
        std::fs::write(old.join("skills/one.md"), "edited").unwrap();
        assert!(install(&home, BIN, false, &mut native).unwrap_err().contains("differs"));
        std::fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn collisions_bad_json_failed_validation_and_dry_run_never_overwrite() {
        let home=temp();
        let mut conflict=|args:&[String]| Ok(if args==["--version"] {"fixture"}else{r#"[{"name":"agentspaces"}]"#}.into());
        assert!(install(&home,BIN,false,&mut conflict).unwrap_err().contains("collision")); assert!(!home.exists());
        assert!(installed("{}").is_err()); assert!(installed(r#"[{"id":"unknown"}]"#).is_err());
        let mut fail=|args:&[String]| if args.get(1).is_some_and(|s| s=="validate") {Err("validation failed".into())}else{Ok(if args==["--version"] {"fixture"}else{"[]"}.into())};
        assert!(install(&home,BIN,false,&mut fail).is_err()); assert!(!receipt_path(&home).exists());
        std::fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn replaced_native_metadata_and_duplicate_names_are_not_owned() {
        let original = json!({"name":NAME,"path":"/owned/package"});
        let receipt = json!({"nativeIdentity":original});
        assert!(verify_identity(&receipt, &json!({"name":NAME,"path":"/other/package"})).is_err());
        assert!(verify_identity(&receipt, &original).is_ok());
        // Observed `agy plugin list --json` entries also carry enabled, version and skills.
        let disabled = json!({"name":NAME,"path":"/owned/package","enabled":false,"version":"0.8.1","skills":["x"]});
        assert!(verify_identity(&receipt, &disabled).is_ok());
        assert!(identity(r#"[{"name":"agentspaces"},{"name":"agentspaces"}]"#).is_err());
    }
    #[test]
    fn uninstall_only_removes_our_client_install_and_receipt() {
        let home=temp();let mut present=false;
        let mut native=|args:&[String]| {
            if args.get(1).is_some_and(|s| s=="install") {present=true;}
            if args.get(1).is_some_and(|s| s=="uninstall") {present=false;}
            Ok(if args.get(1).is_some_and(|s| s=="list") {if present {r#"{"plugins":[{"name":"agentspaces"}]}"#}else{"[]"}}else{"fixture"}.into())
        };
        install(&home,BIN,false,&mut native).unwrap(); uninstall(&home,true,&mut native).unwrap(); assert!(receipt_path(&home).exists());
        uninstall(&home,false,&mut native).unwrap(); assert!(!receipt_path(&home).exists()); assert!(package_path(&home,BIN).is_dir());
        std::fs::remove_dir_all(home).unwrap();
    }
}
