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

//! Which group the resident joins, and how (PWS-A-01 to A-03): the personal workspace's home group when a
//! PWS address resolves (`AGENTSPACES_PWS`, else a live `~/.agentspaces/pws.json`), through its signed
//! beacon document and the bootstrap chain's URL locator; else the fleet configuration (`fleet.yaml` or
//! the `ASPACE_*` variables); else a group of its own, founded with the text
//! `agentspaces-harness/<user>` and listening on loopback, as the Java daemon's first start wrote it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentspaces::config::{Config, Overrides};
use agentspaces::keystore;
use agentspaces::space::Fleet;

use crate::config::Env;

/// The peer port of a resident with a group of its own, the Java daemon's.
pub const PEER_PORT: u16 = 7471;

/// The PWS's home group name.
pub const PWS_HOME: &str = "home";

/// How the resident joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Through the PWS at this URL.
    Pws(String),
    /// Through the fleet configuration.
    Fleet,
    /// A group of its own, founded with this text.
    Founded(String),
}

impl Source {
    /// A line for the log and `status`.
    pub fn describe(&self) -> String {
        match self {
            Source::Pws(url) => format!("the personal workspace at {url}"),
            Source::Fleet => "the fleet configuration".into(),
            Source::Founded(text) => format!("a group of its own ({text})"),
        }
    }
}

/// A joined fleet.
pub struct Joined {
    pub fleet: Fleet,
    pub group_name: String,
    pub source: Source,
}

/// A personal workspace to join, and what this machine knows about it from the PWS's own address file:
/// the PeerID that must sign its beacon document, its home group's id, and its directory (where its local
/// invites are). A target known only by `AGENTSPACES_PWS` carries no pin, unless `AGENTSPACES_PWS_PEER`
/// names the PeerID; an unpinned target is fetched over plain HTTP only on loopback and gets no local invite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PwsTarget {
    pub url: String,
    pub peer: Option<String>,
    pub home: Option<String>,
    pub directory: Option<PathBuf>,
}

/// The PWS address file's fields, from a file this user owns that no one else can write, version 1, whose
/// process lives; none otherwise.
fn pws_file(home: &Path) -> Option<PwsTarget> {
    let file = home.join(".agentspaces/pws.json");
    if !owned_privately(&file) {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).ok()?).ok()?;
    if value.get("version").and_then(serde_json::Value::as_i64) != Some(1) {
        return None;
    }
    let text = |k: &str| value.get(k).and_then(serde_json::Value::as_str).filter(|v| !v.is_empty()).map(str::to_string);
    let pid = value.get("pid").and_then(serde_json::Value::as_i64)?;
    let url = text("url")?.trim_end_matches('/').to_string();
    alive(pid).then(|| PwsTarget {
        url,
        peer: text("peer"),
        home: text("home").map(|h| h.trim_start_matches("aspace://").to_string()),
        directory: text("directory").map(PathBuf::from),
    })
}

/// Whether `file` exists, is this user's, and is not writable by group or others.
pub fn owned_privately(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::symlink_metadata(file).is_ok_and(|m| {
            m.is_file() && m.uid() == rustix::process::getuid().as_raw() && m.mode() & 0o022 == 0
        })
    }
    #[cfg(not(unix))]
    {
        file.is_file()
    }
}

/// Whether a URL's host is loopback (`127.0.0.1`, `[::1]`, `localhost`).
pub fn loopback_url(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let name = if let Some(v6) = host.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { host.split(':').next().unwrap_or("") };
    name.eq_ignore_ascii_case("localhost") || name == "::1"
        || name.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
}

/// The PWS to join (PWS-A-01): `AGENTSPACES_PWS` (a URL, or `off`), else `~/.agentspaces/pws.json` while
/// its process lives, else none. A URL that names the PWS of the address file takes the file's pins.
pub fn pws_target(env: &Env) -> Option<PwsTarget> {
    let home = env.get("HOME").map(PathBuf::from).or_else(std::env::home_dir)?;
    let file = pws_file(&home);
    let Some(value) = env.non_blank("AGENTSPACES_PWS") else { return file };
    if value.eq_ignore_ascii_case("off") {
        return None;
    }
    let url = value.trim_end_matches('/').to_string();
    if let Some(known) = file.filter(|f| f.url == url) {
        return Some(known);
    }
    Some(PwsTarget { url, peer: env.non_blank("AGENTSPACES_PWS_PEER"), home: None, directory: None })
}

/// Whether a PWS is installed on this machine, so a resident starting while it restarts waits for it: its
/// directory (`AGENTSPACES_PWS_HOME`, else `~/.agentspaces/pws`) exists, and `AGENTSPACES_PWS` is not `off`.
pub fn pws_installed(env: &Env) -> bool {
    if env.non_blank("AGENTSPACES_PWS").is_some_and(|v| v.eq_ignore_ascii_case("off")) {
        return false;
    }
    let home = env.get("HOME").map(PathBuf::from).or_else(std::env::home_dir);
    env.non_blank("AGENTSPACES_PWS_HOME").map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".agentspaces/pws")))
        .is_some_and(|dir| dir.is_dir())
}

/// Whether a process runs.
pub fn alive(pid: i64) -> bool {
    #[cfg(unix)]
    {
        let Ok(pid) = i32::try_from(pid) else { return false };
        let Some(pid) = rustix::process::Pid::from_raw(pid) else { return false };
        match rustix::process::test_kill_process(pid) {
            Ok(()) => true,
            Err(e) => e == rustix::io::Errno::PERM,
        }
    }
    #[cfg(not(unix))]
    {
        pid > 0
    }
}

/// The PWS's local invite for `group` (PWS-N-09), for a target whose signer is pinned: `local/<group>.invite`
/// in the PWS's directory (the address file's, else `AGENTSPACES_PWS_HOME`), owned by this user and
/// writable by no one else. None for an open group, which has none, and for an unpinned target, which could
/// be anyone's.
pub fn local_invite(env: &Env, target: &PwsTarget, group: &str) -> Option<String> {
    if target.peer.is_none() || group.is_empty() || group.contains(['/', '\\']) || group.starts_with('.') {
        return None;
    }
    let dir = target.directory.clone().or_else(|| env.non_blank("AGENTSPACES_PWS_HOME").map(PathBuf::from))?;
    let file = dir.join("local").join(format!("{group}.invite"));
    if !owned_privately(&file) {
        return None;
    }
    std::fs::read_to_string(file).ok().map(|key| key.trim().to_string()).filter(|key| key.starts_with("aspace-inv1-"))
}

/// The user's name for the founding text: lower case, runs of other characters as dashes.
pub fn user_slug(env: &Env) -> String {
    let user = env.get("USER").or_else(|| env.get("USERNAME")).unwrap_or("");
    let mut slug = String::new();
    for c in user.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() { "user".into() } else { slug }
}

fn fleet_configured(env: &Env) -> bool {
    let lookup = |name: &str| env.get(name).map(str::to_string);
    ["ASPACE_CONFIG", "ASPACE_SEEDS", "ASPACE_GROUP", "ASPACE_JOIN", "ASPACE_BEACON"]
        .iter()
        .any(|v| env.non_blank(v).is_some())
        || agentspaces::config::default_config_path(&lookup).is_some_and(|p| p.is_file())
}

/// The keystore directory: `ASPACE_KEYSTORE`, else `<home>/keys`.
pub fn keystore_dir(home: &Path, env: &Env) -> String {
    env.non_blank("ASPACE_KEYSTORE").unwrap_or_else(|| home.join("keys").to_string_lossy().into_owned())
}

/// How long a starting resident keeps trying its PWS before it goes on without one (`AGENTSPACES_PWS_JOIN_WAIT`):
/// a PWS that is restarting, or slow for a moment, is joined instead of leaving the resident in a group of its
/// own until the next re-check ([`super::serve::PWS_RECHECK`]).
pub const PWS_JOIN_WAIT: Duration = Duration::from_secs(20);

/// Calls `attempt` (numbered from 1) until it succeeds or `budget` is spent, waiting 1 s, then 2, 4, 8 s
/// between tries, never past the budget. A zero budget is one try. The last error when none succeeds.
pub async fn retrying<T, F, Fut>(budget: Duration, mut attempt: F) -> Result<T, String>
where
    F: FnMut(u32) -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let deadline = std::time::Instant::now() + budget;
    let mut pause = Duration::from_secs(1);
    let mut n = 1;
    loop {
        let error = match attempt(n).await {
            Ok(value) => return Ok(value),
            Err(e) => e,
        };
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(error);
        }
        tokio::time::sleep(pause.min(left)).await;
        pause = (pause * 2).min(Duration::from_secs(8));
        n += 1;
    }
}

/// Joins as PWS-A-03 orders it.
pub async fn join(home: &Path, env: &Env, join_timeout: Duration) -> Result<Joined, String> {
    let keystore = keystore_dir(home, env);
    // A PWS that is running, or installed here and restarting (its address file is rewritten only once it is
    // up), is waited for; a machine without one starts at once.
    if pws_target(env).is_some() || pws_installed(env) {
        let wait = super::support::parse_duration(env.get("AGENTSPACES_PWS_JOIN_WAIT"))?.unwrap_or(PWS_JOIN_WAIT);
        let joined = retrying(wait, |attempt| {
            let keystore = &keystore;
            async move {
                let result = match pws_target(env) {
                    Some(target) => join_pws(&target, keystore, env, join_timeout).await,
                    None => Err("no personal workspace is running yet: its address file is absent or names a stopped process".into()),
                };
                if let Err(e) = &result {
                    tracing::info!(attempt, error = %e, "the personal workspace did not take this resident yet");
                }
                result
            }
        }).await;
        match joined {
            Ok(joined) => return Ok(joined),
            Err(e) => tracing::warn!(error = %e, "the personal workspace did not take this resident; going on without it"),
        }
    }
    if fleet_configured(env) {
        let overrides = Overrides { keystore: Some(keystore), ..Overrides::default() };
        let lookup = |name: &str| env.get(name).map(str::to_string);
        let config = Config::from_vars(&overrides, lookup).map_err(|e| e.to_string())?;
        let group_name = config.group_name.clone();
        let fleet = start(config, false, join_timeout).await?;
        let group_name = group_name.unwrap_or_else(|| fleet.peer().group_id().to_string());
        return Ok(Joined { fleet, group_name, source: Source::Fleet });
    }
    let text = format!("agentspaces-harness/{}", user_slug(env));
    let listen = env.non_blank("AGENTSPACES_RESIDENT_LISTEN").unwrap_or_else(|| format!("tcp://127.0.0.1:{PEER_PORT}"));
    let overrides = Overrides {
        keystore: Some(keystore),
        group: Some(text.clone()),
        profile: Some("dev-local".into()),
        listening: true,
        listen: vec![listen],
        ..Overrides::default()
    };
    let config = Config::from_vars(&overrides, |_| None).map_err(|e| e.to_string())?;
    let fleet = start(config, true, join_timeout).await?;
    Ok(Joined { fleet, group_name: "harness".into(), source: Source::Founded(text) })
}

/// Joins the group of the PWS `target` (its home group, or `AGENTSPACES_PWS_GROUP`) through its beacon
/// document: signed by the pinned PeerID when the target has one (and then the home group must be the one
/// the address file names), fetched over plain HTTP only on loopback or with a pin, with the local invite
/// when the group admits by invite.
pub async fn join_pws(target: &PwsTarget, keystore: &str, env: &Env, join_timeout: Duration) -> Result<Joined, String> {
    let url = &target.url;
    let loopback = loopback_url(url);
    if url.starts_with("http://") && !loopback && target.peer.is_none() {
        return Err(format!("{url} is plain HTTP off this machine: name the PWS's PeerID in AGENTSPACES_PWS_PEER, or use https"));
    }
    let document = format!("{url}{}", agentspaces::wire::beacon::WELL_KNOWN);
    let options = agentspaces_bootstrap::UrlOptions {
        allow_plain: loopback || target.peer.is_some(),
        allow_private: true,
        pin: target.peer.clone(),
        ..Default::default()
    };
    let locator = agentspaces_bootstrap::UrlLocator::new(Vec::new(), options).map_err(|e| e.0)?;
    let named = env.non_blank("AGENTSPACES_PWS_GROUP");
    let name = named.clone().unwrap_or_else(|| PWS_HOME.to_string());
    let found = locator.discover(&document, Some(&name)).await.map_err(|e| e.0)?;
    if let Some(home) = target.home.as_deref().filter(|_| named.is_none())
        && found.join.trim_start_matches("aspace://") != home
    {
        return Err(format!("the beacon's {name} group is {}, not the PWS's home group {home}", found.join));
    }
    // An invite group admits this machine's own clients through the PWS's local invite (PWS-N-09).
    let invite = local_invite(env, target, &found.name);
    if invite.is_some() {
        tracing::info!(group = %found.name, "joining with the PWS's local invite");
    }
    let mut overrides = Overrides {
        keystore: Some(keystore.to_string()),
        join: Some(found.join.clone()),
        profile: Some("dev-local".into()),
        invite,
        ..Overrides::default()
    };
    // The bootstrap chain asks the beacon again when the seeds go away; only a pinned or loopback beacon.
    if loopback || target.peer.is_some() {
        overrides.beacon = Some(document);
    }
    let mut config = Config::from_vars(&overrides, |_| None).map_err(|e| e.to_string())?;
    if let Some(bootstrap) = config.bootstrap.as_mut() {
        // A re-ask of the beacon is held to the same signer.
        bootstrap.beacon_peer = target.peer.clone();
    }
    let fleet = start(config, false, join_timeout).await?;
    Ok(Joined { fleet, group_name: found.name, source: Source::Pws(url.to_string()) })
}

async fn start(config: Config, listening: bool, join_timeout: Duration) -> Result<Fleet, String> {
    let identity = match config.settings.keystore.as_deref() {
        Some(dir) => keystore::load_or_create(dir).map_err(|e| format!("the keystore {}: {e}", dir.display()))?,
        None => agentspaces::wire::identity::Identity::generate().map_err(|e| format!("cannot mint an identity: {e}"))?,
    };
    let mut peer_config = config.peer_config(identity).map_err(|e| e.to_string())?;
    peer_config.bootstrap = agentspaces_bootstrap::bootstrap_for(&config).map_err(|e| e.to_string())?;
    let started = if listening {
        tokio::time::timeout(join_timeout, Fleet::listen(peer_config)).await
    } else {
        tokio::time::timeout(join_timeout, Fleet::join(peer_config)).await
    };
    match started {
        Ok(Ok(fleet)) => Ok(fleet),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err(format!("joining did not complete within {} s", join_timeout.as_secs())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pws_directory_means_one_is_installed_unless_turned_off() {
        let dir = std::env::temp_dir().join(format!("pws-installed-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".agentspaces")).unwrap();
        let home = dir.to_str().unwrap();
        assert!(!pws_installed(&Env::of([("HOME", home)])), "no PWS directory");
        std::fs::create_dir_all(dir.join(".agentspaces/pws")).unwrap();
        assert!(pws_installed(&Env::of([("HOME", home)])));
        assert!(!pws_installed(&Env::of([("HOME", home), ("AGENTSPACES_PWS", "off")])));
        assert!(!pws_installed(&Env::of([("HOME", home), ("AGENTSPACES_PWS_HOME", "/nonexistent/pws")])));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_join_is_tried_again_until_the_budget_is_spent() {
        // Succeeds on the third try: waits of 1 s and 2 s.
        let started = std::time::Instant::now();
        let tries = std::cell::Cell::new(0);
        let joined = retrying(Duration::from_secs(10), |n| {
            tries.set(n);
            async move { if n < 3 { Err(format!("try {n}")) } else { Ok(n) } }
        }).await;
        assert_eq!(joined, Ok(3));
        let took = started.elapsed();
        eprintln!("measured: joined on the third try after {} ms", took.as_millis());
        assert!(took >= Duration::from_secs(3) && took < Duration::from_secs(6), "{took:?}");

        // Never succeeds: a last try at the deadline, then the last error; a zero budget is one try.
        let started = std::time::Instant::now();
        let failed: Result<(), String> = retrying(Duration::from_millis(1_500), |n| async move { Err(format!("try {n}")) }).await;
        assert_eq!(failed, Err("try 3".into()), "tries at 0, 1 s, and the deadline");
        assert!(started.elapsed() < Duration::from_secs(3));
        let once: Result<(), String> = retrying(Duration::ZERO, |n| async move { Err(format!("try {n}")) }).await;
        assert_eq!(once, Err("try 1".into()));
        assert_eq!(tries.get(), 3);
    }

    fn private(file: &Path, text: &str) {
        std::fs::write(file, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    #[test]
    fn the_pws_target_resolves_in_order_and_pins_from_the_address_file() {
        let dir = std::env::temp_dir().join(format!("agentspaces-pws-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".agentspaces")).unwrap();
        let home = Env::of([("HOME", dir.to_str().unwrap())]);
        assert_eq!(pws_target(&home.clone().with("AGENTSPACES_PWS", "off")), None);
        let bare = pws_target(&home.clone().with("AGENTSPACES_PWS", "http://127.0.0.1:7670/")).unwrap();
        assert_eq!((bare.url.as_str(), bare.peer.as_deref()), ("http://127.0.0.1:7670", None));
        assert_eq!(pws_target(&home), None);
        let file = dir.join(".agentspaces/pws.json");
        let record = format!(r#"{{"version":1,"url":"http://127.0.0.1:7670","pid":{},"peer":"zPeer","home":"zHome","directory":"/d"}}"#,
                             std::process::id());
        private(&file, &record);
        let pinned = pws_target(&home).unwrap();
        assert_eq!((pinned.peer.as_deref(), pinned.home.as_deref()), (Some("zPeer"), Some("zHome")));
        assert_eq!(pws_target(&home.clone().with("AGENTSPACES_PWS", "http://127.0.0.1:7670")).unwrap().peer.as_deref(),
                   Some("zPeer"), "a URL naming the file's PWS takes its pins");
        assert_eq!(pws_target(&home.clone().with("AGENTSPACES_PWS", "http://127.0.0.1:9999")).unwrap().peer, None,
                   "another PWS takes none");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
            assert_eq!(pws_target(&home), None, "an address file others can write is not trusted");
        }
        private(&file, &record.replace(&std::process::id().to_string(), "999999999"));
        assert_eq!(pws_target(&home), None, "a PWS whose process is gone");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn plain_http_is_only_for_loopback() {
        assert!(loopback_url("http://127.0.0.1:7670"));
        assert!(loopback_url("http://localhost:7670/x"));
        assert!(loopback_url("http://[::1]:7670"));
        assert!(!loopback_url("http://127.0.0.1.attacker.example:7670"));
        assert!(!loopback_url("http://192.168.1.5:7670"));
    }

    #[test]
    fn the_local_invite_needs_a_pinned_pws_and_a_private_file() {
        let dir = std::env::temp_dir().join(format!("agentspaces-invite-{}", std::process::id()));
        let pws = dir.join("pws");
        std::fs::create_dir_all(pws.join("local")).unwrap();
        let file = pws.join("local/team.invite");
        private(&file, "aspace-inv1-AAAA-BBBB-CCCC@127.0.0.1:7670\n");
        let env = Env::default();
        let pinned = PwsTarget { url: "http://127.0.0.1:7670".into(), peer: Some("zPeer".into()), home: None, directory: Some(pws.clone()) };
        assert_eq!(local_invite(&env, &pinned, "team").as_deref(), Some("aspace-inv1-AAAA-BBBB-CCCC@127.0.0.1:7670"));
        assert_eq!(local_invite(&env, &PwsTarget { peer: None, ..pinned.clone() }, "team"), None, "an unpinned PWS gets no invite");
        assert_eq!(local_invite(&env, &pinned, "../team"), None);
        let named = PwsTarget { directory: None, ..pinned.clone() };
        assert!(local_invite(&env.clone().with("AGENTSPACES_PWS_HOME", pws.to_str().unwrap()), &named, "team").is_some());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(local_invite(&env, &pinned, "team").is_some(), "group/other read is the file's business, not a forgery");
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
            assert_eq!(local_invite(&env, &pinned, "team"), None, "a file others can write is not trusted");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_founding_text_names_the_user() {
        assert_eq!(user_slug(&Env::of([("USER", "Al.Baker")])), "al-baker");
        assert_eq!(user_slug(&Env::default()), "user");
    }
}
