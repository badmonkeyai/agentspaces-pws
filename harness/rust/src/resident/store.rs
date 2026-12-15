//! The resident's durable copy of its spaces (srad/durable-spaces.md section 3.3, DS-06): one file per group
//! and space, `<home>/spaces/<group id>/<space>.state`, owner-only and replaced atomically. Each file is the
//! space's sync delta (`Peer::export_space`), so a restore checks every writer's signature and every claim
//! exactly as a delta from a member: a changed file is refused entry by entry, and an entry whose lease ended
//! while the resident was down stays gone. Restored as the resident joins, before any session registers;
//! written on the resident's tick when a space's copy changed, and at a clean stop. On by default;
//! `AGENTSPACES_DURABLE=0` turns it off.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use sha2::Digest as _;
use tokio::sync::Mutex;

use super::Resident;

/// The directory under the home.
pub const DIR: &str = "spaces";
/// A space file's suffix.
pub const SUFFIX: &str = ".state";

/// What the store last wrote, by group id and space: the SHA-256 of each file.
#[derive(Debug, Default)]
pub struct Store {
    written: Mutex<HashMap<(String, String), [u8; 32]>>,
}

/// A name used as a file name only when it is plain: no separators, no leading dot.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

impl Store {
    /// The directory of `group_id`'s files under `home`, or `None` for an id that is no plain file name.
    pub fn group_dir(home: &Path, group_id: &str) -> Option<PathBuf> {
        plain(group_id).then(|| home.join(DIR).join(group_id))
    }

    /// Imports every space file of the resident's current group; answers how many spaces took entries.
    pub async fn restore(&self, resident: &Resident) -> usize {
        let fleet = resident.fleet();
        let group_id = fleet.peer().group_id().to_string();
        let Some(dir) = Self::group_dir(&resident.settings().home, &group_id) else {
            return 0;
        };
        let Ok(files) = std::fs::read_dir(&dir) else {
            return 0;
        };
        let mut took = 0;
        let mut written = self.written.lock().await;
        for file in files.flatten() {
            let path = file.path();
            let Some(space) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(SUFFIX))
                .filter(|n| plain(n))
                .map(str::to_string)
            else {
                continue;
            };
            let Ok(state) = std::fs::read(&path) else {
                continue;
            };
            written.insert((group_id.clone(), space.clone()), sha2::Sha256::digest(&state).into());
            if state.is_empty() {
                continue; // the space held nothing when it was written
            }
            match fleet.peer().import_space(&space, state).await {
                Some(applied) => {
                    if applied > 0 {
                        took += 1;
                    }
                    tracing::info!(space = %space, entries = applied, "space restored from its durable copy");
                }
                None => tracing::warn!(space = %space, file = %path.display(), "a durable copy was not restored"),
            }
        }
        took
    }

    /// Writes every space whose copy changed since it was last written; answers how many files it wrote.
    pub async fn flush(&self, resident: &Resident) -> usize {
        let fleet = resident.fleet();
        let group_id = fleet.peer().group_id().to_string();
        let Some(dir) = Self::group_dir(&resident.settings().home, &group_id) else {
            return 0;
        };
        let mut names: BTreeSet<String> = resident.settings().spaces.all().into_iter().collect();
        names.extend(super::created::names(resident).await);
        let mut written = self.written.lock().await;
        names.extend(written.keys().filter(|(g, _)| *g == group_id).map(|(_, s)| s.clone()));
        let mut wrote = 0;
        for space in names.into_iter().filter(|n| plain(n)) {
            let Some(state) = fleet.peer().export_space(&space).await else {
                continue; // not held: nothing used it yet
            };
            let digest: [u8; 32] = sha2::Sha256::digest(&state).into();
            let key = (group_id.clone(), space.clone());
            if written.get(&key) == Some(&digest) {
                continue;
            }
            match write_atomic(&dir, &format!("{space}{SUFFIX}"), &state) {
                Ok(()) => {
                    written.insert(key, digest);
                    wrote += 1;
                }
                Err(e) => tracing::warn!(space = %space, error = %e, "a space's durable copy was not written"),
            }
        }
        wrote
    }
}

/// Writes `bytes` to `dir/name` owner-only, through a temporary file and a rename; `dir` is created owner-only.
fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        if let Some(parent) = dir.parent() {
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, dir.join(name))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_become_files() {
        assert!(plain("harness-notes") && plain("data") && plain("team-upload.retry") && plain("zGroup123"));
        assert!(!plain("") && !plain(".hidden") && !plain("a/b") && !plain("..") && !plain("a b"));
        assert!(!plain(&"x".repeat(129)));
    }

    #[test]
    fn a_write_is_owner_only_and_leaves_no_temporary_file() {
        let home = std::env::temp_dir().join(format!("as-store-{}", std::process::id()));
        let dir = home.join(DIR).join("zGroup");
        write_atomic(&dir, "notes.state", b"one").expect("write");
        write_atomic(&dir, "notes.state", b"two").expect("replace");
        assert_eq!(std::fs::read(dir.join("notes.state")).expect("read"), b"two");
        let names: Vec<String> = std::fs::read_dir(&dir).expect("dir").flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["notes.state"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |p: &Path| std::fs::metadata(p).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode(&dir.join("notes.state")), 0o600);
            assert_eq!(mode(&dir), 0o700);
            assert_eq!(mode(&home.join(DIR)), 0o700);
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}
