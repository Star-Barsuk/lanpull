//! Atomic file writes.
//!
//! Every file lanpull generates is first written to a unique sibling temporary
//! file on the same filesystem and then `rename()`d over the destination, so a
//! reader never observes a partially written file. The temporary name carries
//! the process id and a per-process counter, and is opened with `O_EXCL`, so
//! two concurrent writers can never clobber each other's temporary file.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::Result;

/// Per-process counter that makes sibling temporary names unique.
static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Build a unique sibling temporary path used for an atomic write.
fn tmp_path(path: &Path) -> PathBuf {
    let sequence = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".tmp.{}.{sequence}", std::process::id()));
    PathBuf::from(name)
}

/// Return the owner and group the destination file should keep.
///
/// An existing destination keeps its owner. A new file inherits the owner of
/// its parent directory. This matters when a root process rewrites operator
/// state: without it, `arm.json`, accounts, policy, and manifests would become
/// `root`-owned and the unprivileged service could no longer read them.
fn destination_owner(path: &Path) -> Option<(u32, u32)> {
    if let Ok(metadata) = fs::metadata(path) {
        return Some((metadata.uid(), metadata.gid()));
    }
    let parent = path.parent()?;
    fs::metadata(parent)
        .ok()
        .map(|metadata| (metadata.uid(), metadata.gid()))
}

/// Return whether the current process has an effective UID of zero.
fn running_as_root() -> bool {
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status.lines().find_map(|line| {
                line.strip_prefix("Uid:")?
                    .split_whitespace()
                    .nth(1)?
                    .parse::<u32>()
                    .ok()
            })
        })
        .is_some_and(|uid| uid == 0)
}

/// Give a root-written temporary file the destination's owner before rename.
fn preserve_owner(tmp: &Path, path: &Path) -> Result<()> {
    if !running_as_root() {
        return Ok(());
    }
    if let Some((uid, gid)) = destination_owner(path) {
        std::os::unix::fs::chown(tmp, Some(uid), Some(gid))?;
    }
    Ok(())
}

/// Write `bytes` to `path` atomically with the given creation `mode`.
///
/// The parent directory must exist. The temporary file is removed if writing
/// or renaming fails, so a failed write leaves no residue behind.
fn write_with_mode(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let tmp = tmp_path(path);
    let write = || -> Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        preserve_owner(&tmp, path)?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Write `bytes` to `path` atomically.
///
/// The parent directory must exist.
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    write_with_mode(path, bytes, 0o666)
}

/// Write `bytes` to `path` atomically with mode `0600`.
///
/// Used for files that hold secrets or private state.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    write_with_mode(path, bytes, 0o600)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::missing_assert_message)]

    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    fn effective_uid() -> u32 {
        fs::read_to_string("/proc/self/status")
            .unwrap()
            .lines()
            .find_map(|line| {
                line.strip_prefix("Uid:")?
                    .split_whitespace()
                    .nth(1)?
                    .parse::<u32>()
                    .ok()
            })
            .unwrap()
    }

    #[test]
    fn destination_owner_follows_the_existing_file_or_its_parent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let parent = fs::metadata(dir.path()).unwrap();
        assert_eq!(destination_owner(&path), Some((parent.uid(), parent.gid())));

        fs::write(&path, b"x").unwrap();
        let file = fs::metadata(&path).unwrap();
        assert_eq!(destination_owner(&path), Some((file.uid(), file.gid())));
    }

    #[test]
    fn running_as_root_matches_the_effective_uid() {
        assert_eq!(running_as_root(), effective_uid() == 0);
    }

    #[test]
    fn write_replaces_the_content_and_private_write_uses_mode_600() {
        let dir = tempfile::tempdir().unwrap();
        let public = dir.path().join("public");
        let private = dir.path().join("private");

        write(&public, b"first").unwrap();
        write(&public, b"second").unwrap();
        assert_eq!(fs::read(&public).unwrap(), b"second");

        write_private(&private, b"secret").unwrap();
        assert_eq!(fs::read(&private).unwrap(), b"secret");
        let mode = fs::metadata(&private).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
