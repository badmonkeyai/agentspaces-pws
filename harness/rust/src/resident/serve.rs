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

//! `agentspaces resident`: joins (see [`super::join`]), serves the harness API on `<home>/resident.sock`
//! (mode 0600) and on `127.0.0.1:7470` with the install token, ticks, and on a stop signal retires its
//! sessions and leaves. One resident runs per home: a second finds the first's socket answering and
//! exits at once.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::api::{router, ApiState};
use super::{Resident, Settings};
use crate::config::Env;

/// The resident's own address file: `<home>/resident.json`.
pub const ADDRESS_FILE: &str = "resident.json";

/// The settings the environment gives: `AGENTSPACES_HOME`, `AGENTSPACES_RESIDENT_PORT` (a port, or
/// `off` for the socket only), and `AGENTSPACES_LIVE_DEFAULT` (`on` shares from the start).
pub fn settings_from(env: &Env) -> Result<Settings, String> {
    let mut settings = Settings::new(crate::config::home(env));
    if let Some(port) = env.non_blank("AGENTSPACES_RESIDENT_PORT") {
        settings.api_port = if port.eq_ignore_ascii_case("off") {
            None
        } else {
            Some(port.parse().map_err(|_| format!("AGENTSPACES_RESIDENT_PORT is a port or off, not {port}"))?)
        };
    }
    if let Some(live) = env.non_blank("AGENTSPACES_LIVE_DEFAULT") {
        settings.live_enabled = matches!(live.to_lowercase().as_str(), "on" | "true" | "1");
    }
    if let Some(cache) = env.non_blank("AGENTSPACES_CACHE") {
        settings.cache_enabled = !matches!(cache.to_lowercase().as_str(), "0" | "off" | "false");
    }
    if let Some(minutes) = env.non_blank("AGENTSPACES_CACHE_TTL") {
        let m: u64 = minutes.parse().map_err(|_| format!("AGENTSPACES_CACHE_TTL is minutes, not {minutes}"))?;
        settings.cache_ttl = Duration::from_secs(m.clamp(1, 24 * 60) * 60);
    }
    if let Some(durable) = env.non_blank("AGENTSPACES_DURABLE") {
        settings.durable = !matches!(durable.to_lowercase().as_str(), "0" | "off" | "false");
    }
    if let Some(max) = env.non_blank("AGENTSPACES_CACHE_MAX") {
        settings.cache_max = max.parse().map_err(|_| format!("AGENTSPACES_CACHE_MAX is bytes, not {max}"))?;
    }
    if let Some(keep) = env.non_blank("AGENTSPACES_KEEP_GOING") {
        settings.keep_going = !matches!(keep.to_lowercase().as_str(), "0" | "off" | "false");
    }
    if let Some(patterns) = env.non_blank("AGENTSPACES_REDACT") {
        settings.redact_patterns = patterns.split('\n').map(str::to_string).collect();
    }
    Ok(settings)
}

/// Whether a resident answers on `socket`.
pub async fn answering(socket: &Path) -> bool {
    #[cfg(unix)]
    {
        tokio::net::UnixStream::connect(socket).await.is_ok()
    }
    #[cfg(not(unix))]
    {
        let _ = socket;
        false
    }
}

/// Runs the resident until a stop signal; answers the exit code.
pub async fn run(env: &Env) -> i32 {
    match serve(env).await {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("agentspaces resident: {e}");
            1
        }
    }
}

/// The resident's home under this environment, or `None` when the settings do not parse.
pub fn home_of(env: &Env) -> Option<std::path::PathBuf> {
    settings_from(env).ok().map(|s| s.home)
}

async fn serve(env: &Env) -> Result<(), String> {
    let settings = settings_from(env)?;
    let home = settings.home.clone();
    std::fs::create_dir_all(&home).map_err(|e| format!("{}: {e}", home.display()))?;
    let socket = settings.socket();
    private_directory(&home)?;
    if let Some(dir) = socket.parent() {
        private_directory(dir)?;
    }
    let Some(_lock) = lock(&home.join("resident.lock"))? else {
        eprintln!("agentspaces resident: another resident holds {}", home.display());
        return Ok(());
    };
    if super::trusted_socket(&socket) && answering(&socket).await {
        eprintln!("agentspaces resident: one already answers on {}", socket.display());
        return Ok(());
    }
    let _ = std::fs::remove_file(&socket);
    let token = super::support::load_or_create_token(&home.join("token"))?;
    // Loopback with the token first: a port someone else holds (the Java daemon, another user's resident)
    // leaves this resident on its socket alone rather than failing it, and every hook respawning it.
    let tcp_listener = match settings.api_port {
        Some(port) => match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => Some(listener),
            Err(e) => {
                tracing::warn!(port, error = %e, "127.0.0.1:{port} is taken; serving on the socket only");
                None
            }
        },
        None => None,
    };

    let keystore = super::join::keystore_dir(&home, env);
    let joined = super::join::join(&home, env, Duration::from_secs(30)).await?;
    tracing::info!(group = %joined.group_name, peer = %joined.fleet.peer().peer_id(),
                   through = %joined.source.describe(), "joined");
    let resident = Arc::new(Resident::new(joined.fleet.clone(), joined.group_name.clone(), joined.source.clone(),
                                          settings.clone())?);
    // Before any session registers: what the resident held when it last stopped (DS-06).
    let restored = resident.restore_spaces().await;
    resident.hold_spaces().await;
    if restored > 0 {
        tracing::info!(spaces = restored, "spaces restored from their durable copies");
    }
    // The takes the sessions held before a restart, kept on disk: readopted and renewed when near their lapse
    // (PSP-HD-05), before any session calls again.
    let readopted = resident.readopt_claims().await;
    if readopted > 0 {
        tracing::info!(claims = readopted, "claims readopted after the start");
    }
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let address = home.join(ADDRESS_FILE);
    let _cleanup = Cleanup(vec![socket.clone(), address.clone()]);

    #[cfg(unix)]
    let unix = {
        // Created under a 077 umask, so it is never connectable by others, even before the chmod; and
        // each connection is checked to come from this user.
        let previous = rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o077));
        let bound = tokio::net::UnixListener::bind(&socket);
        rustix::process::umask(previous);
        let listener = bound.map_err(|e| format!("{}: {e}", socket.display()))?;
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| format!("{}: {e}", socket.display()))?;
        }
        let app = router(ApiState { resident: resident.clone(), token: None });
        let mut stop = stop_rx.clone();
        tokio::spawn(async move {
            let _ = axum::serve(OwnerOnly(listener), app)
                .with_graceful_shutdown(async move {
                    let _ = stop.changed().await;
                })
                .await;
        })
    };

    let mut url = None;
    let tcp = match tcp_listener {
        Some(listener) => {
            let bound = listener.local_addr().map_err(|e| e.to_string())?;
            url = Some(format!("http://{bound}"));
            let app = router(ApiState { resident: resident.clone(), token: Some(Arc::new(token)) });
            let mut stop = stop_rx.clone();
            Some(tokio::spawn(async move {
                let _ = axum::serve(listener, app)
                    .with_graceful_shutdown(async move {
                        let _ = stop.changed().await;
                    })
                    .await;
            }))
        }
        None => None,
    };

    write_address(&address, &resident, &socket, url.as_deref())?;
    tracing::info!(socket = %socket.display(), url = ?url, "harness API listening");

    let ticker = tokio::spawn(super::run_ticker(resident.clone(), stop_rx.clone()));
    let period = super::support::parse_duration(env.get("AGENTSPACES_PWS_RECHECK"))?.unwrap_or(PWS_RECHECK)
        .max(Duration::from_secs(1));
    let watch = tokio::spawn(watch_pws(resident.clone(), env.clone(), keystore, period, address.clone(), socket.clone(),
                                       url.clone(), stop_rx.clone()));
    wait_for_stop().await;
    tracing::info!("stopping");
    let _ = stop_tx.send(true);
    resident.close().await;
    let _ = ticker.await;
    let _ = watch.await;
    super::files::flush(&resident, true).await;
    resident.flush_spaces().await;
    #[cfg(unix)]
    let _ = unix.await;
    if let Some(tcp) = tcp {
        let _ = tcp.await;
    }
    let _ = resident.fleet().close().await;
    Ok(())
}

/// Removes the resident's socket and address file when the resident stops, on every path out of `serve`.
struct Cleanup(Vec<std::path::PathBuf>);

impl Drop for Cleanup {
    fn drop(&mut self) {
        for file in &self.0 {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// A directory the resident keeps its socket in: created owner-only when missing; refused when another
/// user owns it, and narrowed when group or others may write it.
fn private_directory(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
        if !dir.exists() {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let meta = std::fs::symlink_metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        if !meta.is_dir() || meta.uid() != rustix::process::getuid().as_raw() {
            return Err(format!("{} is not a directory of this user's; refusing to put the resident's socket there", dir.display()));
        }
        if meta.mode() & 0o022 != 0 {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(meta.mode() & 0o755 & !0o022))
                .map_err(|e| format!("{}: {e}", dir.display()))?;
        }
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(())
}

/// The socket's listener, accepting only connections from this user (the socket's mode is the first gate,
/// the peer's credentials the second).
#[cfg(unix)]
struct OwnerOnly(tokio::net::UnixListener);

#[cfg(unix)]
impl axum::serve::Listener for OwnerOnly {
    type Io = tokio::net::UnixStream;
    type Addr = tokio::net::unix::SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        let me = rustix::process::getuid().as_raw();
        loop {
            match self.0.accept().await {
                Ok((stream, addr)) => {
                    if stream.peer_cred().is_ok_and(|c| c.uid() == me) {
                        return (stream, addr);
                    }
                    tracing::warn!("refused a socket connection from another user");
                }
                Err(e) => {
                    tracing::debug!(error = %e, "accept failed");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.0.local_addr()
    }
}

/// How often a resident without a personal workspace looks for one (PWS-H-07).
pub const PWS_RECHECK: Duration = Duration::from_secs(60);

/// Writes `resident.json`: the process, its socket and URL, and the group it is in now.
fn write_address(address: &Path, resident: &Resident, socket: &Path, url: Option<&str>) -> Result<(), String> {
    let fleet = resident.fleet();
    let record = json!({
        "version": 1,
        "pid": std::process::id(),
        "socket": socket.to_string_lossy(),
        "url": url,
        "peer": fleet.peer().peer_id(),
        "group": resident.group_name(),
        "groupId": fleet.peer().group_id(),
        "through": resident.source().describe(),
        "started": super::support::iso_instant(super::support::now_millis()),
    });
    write_owner_only(address, &format!("{record:#}\n")).map_err(|e| format!("{}: {e}", address.display()))
}

/// Every `period`, while the resident is not in a personal workspace's group, resolves the PWS address
/// and, when a PWS answers and takes this peer, moves the resident there with its sessions (PWS-H-07).
#[allow(clippy::too_many_arguments)]
async fn watch_pws(resident: Arc<Resident>, env: Env, keystore: String, period: Duration, address: std::path::PathBuf,
                   socket: std::path::PathBuf, url: Option<String>, mut stop: tokio::sync::watch::Receiver<bool>) {
    let mut every = tokio::time::interval(period);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    every.tick().await;
    let mut last_failure: Option<String> = None;
    loop {
        tokio::select! {
            _ = every.tick() => {}
            _ = stop.changed() => return,
        }
        if matches!(resident.source(), super::join::Source::Pws(_)) {
            continue;
        }
        let Some(target) = super::join::pws_target(&env) else { continue };
        let pws = target.url.clone();
        let joining = super::join::join_pws(&target, &keystore, &env, Duration::from_secs(30));
        let joined = tokio::select! {
            joined = joining => joined,
            _ = stop.changed() => return,
        };
        if *stop.borrow() {
            if let Ok(joined) = joined {
                let _ = joined.fleet.close().await;
            }
            return;
        }
        match joined {
            Ok(joined) => {
                resident.flush_spaces().await; // the old group's copies, current
                let old = resident.move_to(joined).await;
                let _ = old.close().await;
                resident.restore_spaces().await;
                resident.hold_spaces().await;
                if let Err(e) = write_address(&address, &resident, &socket, url.as_deref()) {
                    tracing::warn!(error = %e, "resident.json not rewritten");
                }
                last_failure = None;
            }
            Err(e) => {
                // Said once per failure, not every minute.
                if last_failure.as_deref() != Some(e.as_str()) {
                    tracing::warn!(pws = %pws, error = %e, "a personal workspace answers but did not take this resident");
                    last_failure = Some(e);
                }
            }
        }
    }
}

/// Writes a file readable by its owner only, from its creation.
fn write_owner_only(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)?.write_all(text.as_bytes())
}

/// The home's lock, held while the resident runs: none when another resident holds it.
fn lock(file: &Path) -> Result<Option<std::fs::File>, String> {
    let handle = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(file)
        .map_err(|e| format!("{}: {e}", file.display()))?;
    #[cfg(unix)]
    {
        match rustix::fs::flock(&handle, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Some(handle)),
            Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
            Err(e) => Err(format!("{}: {e}", file.display())),
        }
    }
    #[cfg(not(unix))]
    {
        Ok(Some(handle))
    }
}

async fn wait_for_stop() {
    #[cfg(unix)]
    {
        let mut term = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(term) => term,
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
                return;
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
