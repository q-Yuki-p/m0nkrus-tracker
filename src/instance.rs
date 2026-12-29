//! Keeps a second copy of the app from starting while one is already running.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

const LOCK_FILE: &str = "instance.lock";

#[derive(Debug)]
pub enum AcquireError {
    AlreadyRunning,
    Io(std::io::Error),
}

/// Holds the OS file lock until it is dropped. The lock is released when the process
/// dies too, so a lock file left behind by a crash never blocks the next launch.
#[derive(Debug)]
pub struct InstanceGuard {
    _file: File,
}

pub fn acquire(dir: &Path) -> Result<InstanceGuard, AcquireError> {
    std::fs::create_dir_all(dir).map_err(AcquireError::Io)?;
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join(LOCK_FILE))
        .map_err(AcquireError::Io)?;
    match file.try_lock() {
        Ok(()) => Ok(InstanceGuard { _file: file }),
        Err(TryLockError::WouldBlock) => Err(AcquireError::AlreadyRunning),
        Err(TryLockError::Error(error)) => Err(AcquireError::Io(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("m0nkrus-instance-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_second_instance_is_refused_until_the_first_exits() {
        let dir = scratch_dir("twice");
        let first = acquire(&dir).expect("first instance");
        assert!(matches!(acquire(&dir), Err(AcquireError::AlreadyRunning)));
        drop(first);
        assert!(acquire(&dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stale_lock_file_does_not_block_the_next_launch() {
        let dir = scratch_dir("stale");
        std::fs::write(dir.join(LOCK_FILE), "left behind by a crash").unwrap();
        assert!(acquire(&dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_data_directory_is_created() {
        let dir = scratch_dir("create");
        let nested = dir.join("a").join("b");
        assert!(acquire(&nested).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unusable_data_directory_is_an_io_error_not_a_refusal() {
        let dir = scratch_dir("blocked");
        let file = dir.join("not-a-directory");
        std::fs::write(&file, "x").unwrap();
        assert!(matches!(acquire(&file.join("sub")), Err(AcquireError::Io(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
