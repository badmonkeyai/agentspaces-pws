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

//! The resident's log file: `<home>/logs/resident.log`, rolled at 10 MB with three older files kept
//! (`resident.log.1` is the newest of them). A resident run by hand writes to stderr as well; one a
//! hook started ([`DETACHED`]) has no one reading its stderr, so it writes to the file alone.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::Env;

/// The size a log file rolls at.
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;
/// How many rolled files are kept.
pub const KEEP: usize = 3;
/// Set (to anything) on a resident a hook started: its log goes to the file only.
pub const DETACHED: &str = "AGENTSPACES_RESIDENT_DETACHED";

/// A writer that copies to stderr and appends to a file that rolls at a size.
pub struct Rolling {
    path: PathBuf,
    tee: bool,
    max: u64,
    keep: usize,
    file: Option<File>,
    size: u64,
}

impl Rolling {
    /// Opens (or creates, owner-only) the file at `path`; a file it cannot open leaves stderr alone.
    pub fn open(path: &Path, max: u64, keep: usize) -> Rolling {
        Rolling::with_tee(path, max, keep, true)
    }

    /// [`Rolling::open`], copying to stderr only when `tee`.
    pub fn with_tee(path: &Path, max: u64, keep: usize, tee: bool) -> Rolling {
        let mut rolling = Rolling { path: path.to_path_buf(), tee, max, keep, file: None, size: 0 };
        rolling.reopen();
        rolling
    }

    fn reopen(&mut self) {
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        self.file = options.open(&self.path).ok();
        self.size = self.file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
    }

    fn roll(&mut self) {
        self.file = None;
        let numbered = |n: usize| PathBuf::from(format!("{}.{n}", self.path.display()));
        let _ = std::fs::remove_file(numbered(self.keep));
        for n in (1..self.keep).rev() {
            let _ = std::fs::rename(numbered(n), numbered(n + 1));
        }
        let _ = std::fs::rename(&self.path, numbered(1));
        self.reopen();
    }
}

impl Write for Rolling {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.tee {
            let _ = io::stderr().write_all(buf);
        }
        if self.size > 0 && self.size + buf.len() as u64 > self.max {
            self.roll();
        }
        if let Some(file) = self.file.as_mut()
            && file.write_all(buf).is_ok()
        {
            self.size += buf.len() as u64;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = self.file.as_mut() {
            let _ = file.flush();
        }
        io::stderr().flush()
    }
}

/// Where the resident's log goes: `<home>/logs/resident.log`, the logs directory made owner-only.
pub fn path(env: &Env) -> Option<PathBuf> {
    let home = super::serve::home_of(env)?;
    let dir = home.join("logs");
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).ok()?;
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("resident.log"))
}

/// Installs the resident's logger: stderr and, when the home allows, the rolling file.
pub fn init(env: &Env) {
    let filter = tracing_subscriber::EnvFilter::try_from_env("AGENTSPACES_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,agentspaces=warn"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false);
    match path(env) {
        Some(file) => {
            let tee = env.non_blank(DETACHED).is_none();
            builder.with_writer(std::sync::Mutex::new(Rolling::with_tee(&file, MAX_BYTES, KEEP, tee))).init()
        }
        None => builder.with_writer(io::stderr).init(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_rolls_at_its_size_and_keeps_the_newest_files() {
        let dir = std::env::temp_dir().join(format!("as-logfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("resident.log");
        let mut log = Rolling::open(&path, 100, 2);
        for i in 0..10 {
            log.write_all(format!("line {i:02} {}\n", "x".repeat(30)).as_bytes()).unwrap();
        }
        let current = std::fs::read_to_string(&path).unwrap();
        assert!(current.contains("line 09"), "{current}");
        assert!(current.len() <= 100);
        let one = std::fs::read_to_string(dir.join("resident.log.1")).unwrap();
        assert!(one.contains("line 07") || one.contains("line 06"), "{one}");
        assert!(dir.join("resident.log.2").exists());
        assert!(!dir.join("resident.log.3").exists(), "only two rolled files are kept");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
