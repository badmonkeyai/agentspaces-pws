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

//! Where the resident (or the Java daemon) is and the token to reach it (agentspaces-harness.md D2):
//! `AGENTSPACES_URL` and `AGENTSPACES_TOKEN` win; else the resident's socket, `<home>/resident.sock`, when
//! it exists, which needs no token; else `~/.agentspaces/config.json` (`url`, `tokenFile`), then the
//! defaults: the loopback API on 7470 and the token file written on first start.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// The default API address.
pub const DEFAULT_URL: &str = "http://127.0.0.1:7470";

/// A snapshot of the environment the command reads, so tests pass their own without touching the
/// process's.
#[derive(Debug, Clone, Default)]
pub struct Env(BTreeMap<String, String>);

impl Env {
    /// The process's environment (variables whose names or values are not UTF-8 are left out).
    pub fn from_process() -> Self {
        Env(std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
            .collect())
    }

    /// An environment of exactly these variables.
    pub fn of<K: Into<String>, V: Into<String>>(pairs: impl IntoIterator<Item = (K, V)>) -> Self {
        Env(pairs.into_iter().map(|(k, v)| (k.into(), v.into())).collect())
    }

    /// This environment with one variable set.
    pub fn with(mut self, key: &str, value: &str) -> Self {
        self.0.insert(key.to_string(), value.to_string());
        self
    }

    /// A variable's value, as set (an empty value is a value).
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    /// A variable's value, trimmed, when it is set and not blank.
    pub fn non_blank(&self, key: &str) -> Option<String> {
        self.get(key).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)
    }
}

/// The daemon's harness API and its token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonEndpoint {
    /// The API's base URL, such as `http://127.0.0.1:7470`.
    pub url: String,
    /// The bearer token, or none when none is configured or readable.
    pub token: Option<String>,
    /// The file the token was read from, or would be.
    pub token_file: String,
    /// The resident's Unix socket, when the command calls it there; `url` is then `http://localhost`.
    pub socket: Option<PathBuf>,
    /// Whether `AGENTSPACES_URL` named the endpoint, so no resident is started for it.
    pub explicit: bool,
}

impl DaemonEndpoint {
    /// Where the command calls, for messages: `unix:<socket>` or the URL.
    pub fn display(&self) -> String {
        match &self.socket {
            Some(socket) => format!("unix:{}", socket.display()),
            None => self.url.clone(),
        }
    }
}

/// The command an installer writes into a client's MCP config and hooks: `AGENTSPACES_BIN`, else this binary's
/// own path, else the bare name. A full path, because a client started from the Dock or an editor often runs with
/// a PATH that leaves out `~/.cargo/bin` (Codex in VS Code: `/usr/bin:/bin:/usr/sbin:/sbin`), and a bare name
/// then fails to start, silently.
pub fn binary(env: &Env) -> String {
    env.non_blank("AGENTSPACES_BIN")
        .or_else(|| std::env::current_exe().ok().and_then(|p| p.into_os_string().into_string().ok()))
        .unwrap_or_else(|| "agentspaces".into())
}

/// A word as a POSIX shell reads it back: as it is when it holds only safe characters, else single-quoted.
pub fn shell_word(word: &str) -> String {
    if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+:@,=%".contains(c)) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// The daemon's home: `AGENTSPACES_HOME` or `~/.agentspaces`.
pub fn home(env: &Env) -> PathBuf {
    match env.get("AGENTSPACES_HOME") {
        Some(configured) if !configured.trim().is_empty() => PathBuf::from(configured),
        _ => user_home().join(".agentspaces"),
    }
}

fn user_home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// The endpoint the command calls.
pub fn endpoint(env: &Env) -> DaemonEndpoint {
    let dir = home(env);
    let (config_url, config_token_file) = read_config(&dir.join("config.json"));
    let explicit = env.non_blank("AGENTSPACES_URL");
    let socket = crate::resident::socket_path(&dir);
    let socket = (explicit.is_none() && crate::resident::trusted_socket(&socket)).then_some(socket);
    let url = match &socket {
        Some(_) => "http://localhost".to_string(),
        None => strip_slash(explicit.clone().or(config_url).unwrap_or_else(|| DEFAULT_URL.to_string())),
    };
    let token_file = env
        .non_blank("AGENTSPACES_TOKEN_FILE")
        .or(config_token_file)
        .unwrap_or_else(|| dir.join("token").to_string_lossy().into_owned());
    let token = env.non_blank("AGENTSPACES_TOKEN").or_else(|| read_token(&token_file));
    DaemonEndpoint { url, token, token_file, socket, explicit: explicit.is_some() }
}


fn read_config(file: &std::path::Path) -> (Option<String>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(file) else {
        return (None, None);
    };
    let Ok(serde_json::Value::Object(value)) = serde_json::from_str::<serde_json::Value>(&text) else {
        return (None, None);
    };
    let field = |name: &str| value.get(name).and_then(|v| v.as_str()).map(str::to_string);
    (field("url"), field("tokenFile"))
}

fn read_token(file: &str) -> Option<String> {
    let token = std::fs::read_to_string(file).ok()?;
    let token = token.trim();
    (!token.is_empty()).then(|| token.to_string())
}

fn strip_slash(url: String) -> String {
    match url.strip_suffix('/') {
        Some(stripped) => stripped.to_string(),
        None => url,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_win_over_the_config_file_and_the_defaults() {
        let dir = std::env::temp_dir().join(format!("agentspaces-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), r#"{"url":"http://127.0.0.1:9000/","tokenFile":"/nope"}"#).unwrap();
        std::fs::write(dir.join("token"), " t0k \n").unwrap();
        let home = Env::of([("AGENTSPACES_HOME", dir.to_str().unwrap())]);

        let from_file = endpoint(&home);
        assert_eq!(from_file.url, "http://127.0.0.1:9000");
        assert_eq!(from_file.token_file, "/nope");
        assert_eq!(from_file.token, None);

        let overridden = endpoint(&home.clone()
            .with("AGENTSPACES_URL", " http://h:1/ ")
            .with("AGENTSPACES_TOKEN_FILE", dir.join("token").to_str().unwrap()));
        assert_eq!(overridden.url, "http://h:1");
        assert_eq!(overridden.token.as_deref(), Some("t0k"));

        std::fs::remove_file(dir.join("config.json")).unwrap();
        let defaults = endpoint(&home.with("AGENTSPACES_TOKEN", "abc"));
        assert_eq!(defaults.url, DEFAULT_URL);
        assert_eq!(defaults.token_file, dir.join("token").to_string_lossy());
        assert_eq!(defaults.token.as_deref(), Some("abc"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
