use crate::model::{AppState, ProfileStats, Settings, STATE_SCHEMA_VERSION};
use crate::starter_packs::builtin_starter_packs;
use chrono::Utc;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

const APP_DATA_DIR_NAME: &str = "omarchy-kids-spelling-bee";
static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

impl From<StorageError> for String {
    fn from(err: StorageError) -> Self {
        format!("storage error: {err}")
    }
}

pub fn default_state_path() -> PathBuf {
    if let Ok(override_path) = std::env::var("OMARCHY_SPELLING_BEE_STATE") {
        if !override_path.trim().is_empty() {
            return PathBuf::from(override_path);
        }
    }
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_DATA_DIR_NAME).join("state.json")
}

fn is_dedicated_app_dir(dir: &Path) -> bool {
    dir.file_name() == Some(OsStr::new(APP_DATA_DIR_NAME))
}

fn ensure_private_dir(parent: &Path) -> Result<(), std::io::Error> {
    if parent.as_os_str().is_empty() {
        return Ok(());
    }
    if !parent.exists() {
        let mut builder = DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(parent)?;
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Only tighten permissions on an already-existing directory when it is
        // the dedicated app-owned data directory; preserve caller-owned override parents.
        if is_dedicated_app_dir(parent) {
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }
    Ok(())
}

fn tighten_file_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.file_type().is_file() {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
            }
        }
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn is_shared_writable_dir(dir: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(dir) {
            return (meta.permissions().mode() & 0o022) != 0;
        }
    }
    let _ = dir;
    false
}

fn private_lock_dir() -> PathBuf {
    dirs::runtime_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_DATA_DIR_NAME)
        .join("locks")
}

fn lock_path_for(path: &Path) -> Result<PathBuf, std::io::Error> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.json");
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    if is_shared_writable_dir(parent) {
        let lock_dir = private_lock_dir();
        if !lock_dir.exists() {
            let mut builder = DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(&lock_dir)?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&lock_dir, fs::Permissions::from_mode(0o700));
        }
        let canonical_parent = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        let key = format!("{}/{file_name}", canonical_parent.to_string_lossy());
        return Ok(lock_dir.join(format!("{:016x}.lock", fnv1a64(key.as_bytes()))));
    }

    Ok(parent.join(format!(".{file_name}.lock")))
}

fn open_lock_file(path: &Path) -> Result<File, StorageError> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let lock_path = lock_path_for(path)?;
    if let Ok(meta) = fs::symlink_metadata(&lock_path) {
        if meta.file_type().is_symlink() {
            return Err(StorageError::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "refusing to follow symlink at lock path",
            )));
        }
    }
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(&lock_path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
    }
    Ok(file)
}

fn load_or_init_unlocked(path: &Path) -> Result<AppState, StorageError> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    if path.is_file() {
        tighten_file_permissions(path);
        let raw = fs::read_to_string(path)?;
        let mut state: AppState = serde_json::from_str(&raw)?;
        state.normalize_today(Utc::now().date_naive());
        return Ok(state);
    }

    let now = Utc::now();
    let mut state = AppState {
        schema_version: STATE_SCHEMA_VERSION,
        parent_pin_hash: None,
        lists: builtin_starter_packs(now),
        progress: BTreeMap::new(),
        stats: ProfileStats::default(),
        settings: Settings::default(),
    };
    state.normalize_today(now.date_naive());
    save_atomic_unlocked(path, &state)?;
    Ok(state)
}

fn save_atomic_unlocked(path: &Path, state: &AppState) -> Result<(), StorageError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure_private_dir(parent)?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.json");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(
        ".{file_name}.tmp.{}.{}.{}",
        std::process::id(),
        nanos,
        seq
    ));

    let serialized = serde_json::to_vec_pretty(state)?;

    let write_res = (|| -> Result<(), std::io::Error> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp_path)?;
        file.write_all(&serialized)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(StorageError::Io(err));
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(StorageError::Io(err));
    }

    tighten_file_permissions(path);
    Ok(())
}

pub fn load_or_init(path: &Path) -> Result<AppState, StorageError> {
    let lock_file = open_lock_file(path)?;
    lock_file.lock()?;
    load_or_init_unlocked(path)
}

pub fn save_atomic(path: &Path, state: &AppState) -> Result<(), StorageError> {
    let lock_file = open_lock_file(path)?;
    lock_file.lock()?;
    save_atomic_unlocked(path, state)
}

/// Serialize a read -> transform -> optional atomic save transaction against
/// the latest on-disk state using an exclusive advisory file lock.
pub fn with_locked_state<T, E, F>(path: &Path, f: F) -> Result<(AppState, T), E>
where
    E: From<StorageError>,
    F: FnOnce(&mut AppState) -> Result<(T, bool), E>,
{
    let lock_file = open_lock_file(path).map_err(E::from)?;
    lock_file.lock().map_err(|e| E::from(StorageError::Io(e)))?;

    let mut staged = load_or_init_unlocked(path).map_err(E::from)?;
    let (output, dirty) = f(&mut staged)?;
    if dirty {
        save_atomic_unlocked(path, &staged).map_err(E::from)?;
    }
    Ok((staged, output))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn enforces_private_permissions_on_app_dir_and_state_file() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("omarchy-spelling-bee-perms-{nanos}"));
        let dir = root.join(APP_DATA_DIR_NAME);
        let path = dir.join("state.json");

        // Initial creation sets 0700 on dedicated app data dir and 0600 on state file.
        let state = load_or_init(&path).unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);

        // Simulate permissive pre-upgrade permissions and verify load tightens them.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        let _ = load_or_init(&path).unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);

        save_atomic(&path, &state).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preserves_existing_caller_owned_override_parent_permissions() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let override_dir =
            std::env::temp_dir().join(format!("omarchy-spelling-bee-shared-{nanos}"));
        fs::create_dir_all(&override_dir).unwrap();
        fs::set_permissions(&override_dir, fs::Permissions::from_mode(0o750)).unwrap();

        let path = override_dir.join("state.json");
        let _ = load_or_init(&path).unwrap();

        // Caller-owned override parent retains its mode while state file is 0600.
        assert_eq!(
            fs::metadata(&override_dir).unwrap().permissions().mode() & 0o777,
            0o750
        );
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);

        let _ = fs::remove_dir_all(&override_dir);
    }
}
