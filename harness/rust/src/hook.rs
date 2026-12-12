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

//! `agentspaces hook <harness> <event>` (agentspaces-harness.md D2 and section 5.3): reads the harness's
//! payload, calls the daemon, and prints what that harness expects. A hook fails open on context: a
//! missing daemon, a refusal, malformed input, or a spent budget prints the quiet output and exits 0,
//! and the whole run is bounded by `AGENTSPACES_HOOK_BUDGET_MS` (default 2,000 ms), inside every
//! harness's timeout.

use std::time::Duration;

use serde_json::Value;

use crate::client::HarnessClient;
use crate::config::{Env, endpoint};
use crate::hooks::handler_for;

/// The default budget of one hook run, in milliseconds.
pub const DEFAULT_BUDGET_MS: u64 = 2_000;

/// The largest payload a hook reads, in bytes.
pub const MAX_PAYLOAD: usize = 1024 * 1024;

/// The budget a run uses: `AGENTSPACES_HOOK_BUDGET_MS` when it is a number from 50 to 60,000.
pub fn budget(env: &Env) -> Duration {
    let raw = env.get("AGENTSPACES_HOOK_BUDGET_MS").map(str::trim).unwrap_or("");
    let ms = raw
        .parse::<f64>()
        .ok()
        .filter(|ms| ms.is_finite() && (50.0..=60_000.0).contains(ms))
        .unwrap_or(DEFAULT_BUDGET_MS as f64);
    Duration::from_secs_f64(ms / 1000.0)
}

/// Runs one hook over its payload text and returns its stdout text, empty to print nothing.
pub async fn run_hook(harness: &str, event: &str, payload: &str, env: &Env) -> String {
    let Some(hook) = handler_for(harness, event) else {
        return String::new();
    };
    let quiet = hook.quiet.to_string();
    if payload.len() > MAX_PAYLOAD {
        return quiet;
    }
    let input = match serde_json::from_str::<Value>(payload) {
        Ok(input @ Value::Object(_)) => input,
        _ => return quiet,
    };
    let budget = budget(env);
    let target = endpoint(env);
    let explicit = target.explicit;
    let client = HarnessClient::new(target, budget);
    let probe = client.clone();
    let debug = env.get("AGENTSPACES_DEBUG").is_some_and(|v| !v.is_empty());
    let owned = env.clone();
    let run = tokio::spawn(async move { hook.run(&input, &client, &owned).await });
    let out = match tokio::time::timeout(budget, run).await {
        Ok(Ok(out)) => out,
        Ok(Err(e)) => {
            if debug {
                eprintln!("agentspaces hook: {e}");
            }
            quiet
        }
        Err(_) => quiet,
    };
    if probe.found_nothing() && !explicit && env.get("AGENTSPACES_AUTOSTART") != Some("0") {
        match start_resident(env) {
            Ok(()) => {
                if debug {
                    eprintln!("agentspaces hook: no resident answered; started one");
                }
            }
            Err(e) => {
                if debug {
                    eprintln!("agentspaces hook: cannot start a resident: {e}");
                }
            }
        }
    }
    out
}

/// The least time between two resident starts from hooks or bridges.
pub const START_EVERY: Duration = Duration::from_secs(30);

/// Starts `agentspaces resident` detached and goes on without waiting for it to join (PWS-H-02): this
/// hook fails open, and the next one finds the resident. Its log goes to the rolled
/// `<home>/logs/resident.log` alone; its raw output (a failure before the log starts) to
/// `<home>/logs/resident.out`, rewritten at each start so it never grows past one start's worth.
pub fn start_resident(env: &Env) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let home = crate::config::home(env);
    std::fs::create_dir_all(&home)?;
    // At most one start every 30 s: a resident that cannot start (a bad setting, no network) is not
    // respawned by every hook and every MCP message.
    let marker = home.join("resident.start");
    if std::fs::metadata(&marker).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < START_EVERY)) {
        return Ok(());
    }
    std::fs::write(&marker, b"")?;
    let logs = home.join("logs");
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(std::fs::DirBuilder::new().recursive(true), 0o700).create(&logs)?;
    #[cfg(not(unix))]
    std::fs::create_dir_all(&logs)?;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let log = options.open(logs.join("resident.out"))?;
    let mut command = std::process::Command::new(exe);
    command
        .arg("resident")
        .env(crate::resident::logfile::DETACHED, "1")
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_is_bounded() {
        let of = |v: &str| budget(&Env::of([("AGENTSPACES_HOOK_BUDGET_MS", v)]));
        assert_eq!(budget(&Env::default()), Duration::from_millis(2_000));
        assert_eq!(of("500"), Duration::from_millis(500));
        assert_eq!(of("49"), Duration::from_millis(2_000));
        assert_eq!(of("60001"), Duration::from_millis(2_000));
        assert_eq!(of("nope"), Duration::from_millis(2_000));
    }
}
