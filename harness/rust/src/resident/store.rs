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
/// The first bytes of a copy written in parts: each part a delta of its own, under the frame cap (8 MiB) no
/// decoder reads past. A copy without them is one delta, as every copy was before parts.
pub const PARTS_MAGIC: &[u8] = b"ASDS-PARTS-1\n";
/// The largest part, well under the frame cap.
pub const PART_MAX: usize = 4 * 1024 * 1024;

/// A copy's bytes: one delta when it fits in one part, else [`PARTS_MAGIC`] and each part as a big-endian
/// 32-bit length and its bytes.
pub fn encode_parts(parts: &[Vec<u8>]) -> Vec<u8> {
    match parts {
        [] => Vec::new(),
        [one] => one.clone(),
        many => {
            let mut out = PARTS_MAGIC.to_vec();
            for part in many {
                out.extend_from_slice(&(part.len() as u32).to_be_bytes());
                out.extend_from_slice(part);
            }
            out
        }
    }
}

/// The deltas in a copy [`encode_parts`] wrote; `None` when a part's length runs past the end.
pub fn decode_parts(bytes: &[u8]) -> Option<Vec<Vec<u8>>> {
    let Some(mut rest) = bytes.strip_prefix(PARTS_MAGIC) else {
        return Some(if bytes.is_empty() { Vec::new() } else { vec![bytes.to_vec()] });
    };
    let mut parts = Vec::new();
    while !rest.is_empty() {
        let len = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        parts.push(rest.get(4..4 + len)?.to_vec());
        rest = &rest[4 + len..];
    }
    Some(parts)
}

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
            let Some(parts) = decode_parts(&state) else {
                tracing::warn!(space = %space, file = %path.display(), "a durable copy is cut short; not restored");
                continue;
            };
            let (mut applied, mut refused) = (0, 0);
            for part in parts {
                match fleet.peer().import_space(&space, part).await {
                    Some(n) => applied += n,
                    None => refused += 1,
                }
            }
            if applied > 0 {
                took += 1;
            }
            if refused > 0 {
                tracing::warn!(space = %space, file = %path.display(), parts = refused, "parts of a durable copy were not restored");
            } else {
                tracing::info!(space = %space, entries = applied, "space restored from its durable copy");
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
        // the file history's heads, so a restarted resident knows its trees before any member answers it
        names.insert(super::files::REF_SPACE.to_string());
        let mut written = self.written.lock().await;
        names.extend(written.keys().filter(|(g, _)| *g == group_id).map(|(_, s)| s.clone()));
        let mut wrote = 0;
        for space in names.into_iter().filter(|n| plain(n)) {
            let Some(parts) = fleet.peer().export_space_parts(&space, PART_MAX).await else {
                continue; // not held: nothing used it yet
            };
            let state = encode_parts(&parts);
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
    fn a_copy_in_parts_round_trips_and_an_old_single_delta_still_reads() {
        let parts = vec![b"one".to_vec(), b"two two".to_vec(), Vec::new(), b"3".to_vec()];
        let bytes = encode_parts(&parts);
        assert!(bytes.starts_with(PARTS_MAGIC));
        assert_eq!(decode_parts(&bytes).unwrap(), parts);
        assert_eq!(encode_parts(&[b"single".to_vec()]), b"single", "one part is written as the plain delta");
        assert_eq!(decode_parts(b"single").unwrap(), vec![b"single".to_vec()], "an old copy reads as one part");
        assert!(decode_parts(b"").unwrap().is_empty());
        assert!(decode_parts(&bytes[..bytes.len() - 1]).is_none(), "a cut copy is refused");
    }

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
