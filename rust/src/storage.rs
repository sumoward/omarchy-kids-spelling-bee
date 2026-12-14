use crate::model::{AppState, ProfileStats, Settings, STATE_SCHEMA_VERSION};
use crate::starter_packs::builtin_starter_packs;
use chrono::Utc;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{Read, Write};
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
    #[error("insecure permissions: {0}")]
    InsecurePermissions(String),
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

#[cfg(unix)]
const fn o_nofollow_flag() -> i32 {
    #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
    {
        0o100000
    }
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm"))
    ))]
    {
        0o400000
    }
    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd"
    ))]
    {
        0x0100
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd"
    )))]
    {
        0
    }
}

fn tighten_open_file_permissions(file: &File) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = file.metadata() {
            if meta.is_file() {
                let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
            }
        }
    }
}

fn lock_path_for(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.json");
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    parent.join(format!(".{file_name}.lock"))
}

fn open_lock_file(path: &Path) -> Result<File, StorageError> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let lock_path = lock_path_for(path);
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
        opts.custom_flags(o_nofollow_flag());
    }
    let file = opts.open(&lock_path)?;
    tighten_open_file_permissions(&file);
    Ok(file)
}

fn tighten_existing_app_dir_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(parent) = path.parent() {
            if is_dedicated_app_dir(parent) {
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }
    }
}

fn verify_private_file_permissions(file: &File, path: &Path) -> Result<(), StorageError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = file.metadata()?;
        if meta.is_file() {
            let mode = meta.permissions().mode() & 0o777;
            if mode & 0o077 != 0 {
                return Err(StorageError::InsecurePermissions(format!(
                    "state file {} remains accessible to other users (mode {:04o}); refusing to load",
                    path.display(),
                    mode
                )));
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (file, path);
    }
    Ok(())
}

fn verify_private_app_dir_permissions(path: &Path) -> Result<(), StorageError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(parent) = path.parent() {
            if is_dedicated_app_dir(parent) {
                let meta = fs::metadata(parent)?;
                let mode = meta.permissions().mode() & 0o777;
                if mode & 0o077 != 0 {
                    return Err(StorageError::InsecurePermissions(format!(
                        "app data directory {} remains accessible to other users (mode {:04o}); refusing to load",
                        parent.display(),
                        mode
                    )));
                }
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn load_existing_read_only_inner(
    path: &Path,
    attempt_tighten: bool,
) -> Result<Option<AppState>, StorageError> {
    if !path.is_file() {
        return Ok(None);
    }
    let mut file = File::open(path)?;
    let mut raw = String::new();
    file.read_to_string(&mut raw)?;
    let mut state: AppState = serde_json::from_str(&raw)?;
    // Tighten legacy permissions after validating the JSON as AppState, then
    // verify the resulting mode so we never load state accessible to other users.
    if attempt_tighten {
        tighten_open_file_permissions(&file);
        tighten_existing_app_dir_permissions(path);
    }
    verify_private_file_permissions(&file, path)?;
    verify_private_app_dir_permissions(path)?;
    state.normalize_today(Utc::now().date_naive());
    Ok(Some(state))
}

pub fn load_existing_read_only(path: &Path) -> Result<Option<AppState>, StorageError> {
    load_existing_read_only_inner(path, true)
}

fn load_or_init_unlocked(path: &Path) -> Result<AppState, StorageError> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    if path.is_file() {
        let mut file = File::open(path)?;
        let mut raw = String::new();
        file.read_to_string(&mut raw)?;
        let mut state: AppState = serde_json::from_str(&raw)?;
        // Tighten permissions via the opened fd only after validating the JSON as AppState,
        // then verify resulting permissions before returning state.
        tighten_open_file_permissions(&file);
        verify_private_file_permissions(&file, path)?;
        verify_private_app_dir_permissions(path)?;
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
        tighten_open_file_permissions(&file);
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

    Ok(())
}

pub fn load_or_init(path: &Path) -> Result<AppState, StorageError> {
    let lock_file = open_lock_file(path)?;
    lock_file.lock()?;
    load_or_init_unlocked(path)
}

#[cfg(test)]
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

    #[test]
    fn refuses_symlink_lock_path_without_changing_target_permissions() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("omarchy-spelling-bee-locklink-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        let target = dir.join("unrelated.txt");
        fs::write(&target, "hello").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();

        let state_path = dir.join("state.json");
        let lock_path = lock_path_for(&state_path);
        std::os::unix::fs::symlink(&target, &lock_path).unwrap();

        assert!(open_lock_file(&state_path).is_err());
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o644
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_symlinked_state_does_not_change_target_permissions_and_valid_state_tightens() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("omarchy-spelling-bee-statelink-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        // Non-state file behind a symlink must fail JSON parse without chmod.
        let unrelated = dir.join("unrelated.txt");
        fs::write(&unrelated, "not json").unwrap();
        fs::set_permissions(&unrelated, fs::Permissions::from_mode(0o644)).unwrap();
        let bad_link = dir.join("bad-state.json");
        std::os::unix::fs::symlink(&unrelated, &bad_link).unwrap();

        assert!(load_or_init(&bad_link).is_err());
        assert_eq!(
            fs::metadata(&unrelated).unwrap().permissions().mode() & 0o777,
            0o644
        );

        // Valid state file behind a symlink is tightened to 0600 after validation.
        let real_state = dir.join("real-state.json");
        let _ = load_or_init(&real_state).unwrap();
        fs::set_permissions(&real_state, fs::Permissions::from_mode(0o644)).unwrap();
        let good_link = dir.join("good-state.json");
        std::os::unix::fs::symlink(&real_state, &good_link).unwrap();

        let _ = load_or_init(&good_link).unwrap();
        assert_eq!(
            fs::metadata(&real_state).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_existing_read_only_works_in_read_only_directory_without_lock_file() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("omarchy-spelling-bee-ro-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        let state_path = dir.join("state.json");
        let created = load_or_init(&state_path).unwrap();
        let _ = fs::remove_file(lock_path_for(&state_path));

        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let loaded = load_existing_read_only(&state_path).unwrap().unwrap();
        assert_eq!(loaded.schema_version, created.schema_version);
        assert_eq!(loaded.lists.len(), created.lists.len());

        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_existing_read_only_migrates_pre_upgrade_permissions_without_lock_file() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("omarchy-spelling-bee-migrate-{nanos}"));
        let app_dir = root.join("omarchy-kids-spelling-bee");
        fs::create_dir_all(&app_dir).unwrap();

        let state_path = app_dir.join("state.json");
        let _ = load_or_init(&state_path).unwrap();
        let lock_path = lock_path_for(&state_path);
        let _ = fs::remove_file(&lock_path);

        // Simulate pre-upgrade permissive permissions on the dedicated app dir and state file.
        fs::set_permissions(&app_dir, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&state_path, fs::Permissions::from_mode(0o644)).unwrap();

        let loaded = load_existing_read_only(&state_path).unwrap().unwrap();
        assert_eq!(loaded.schema_version, STATE_SCHEMA_VERSION);
        assert!(!lock_path.exists());
        assert_eq!(
            fs::metadata(&app_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&state_path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn load_existing_read_only_declines_state_if_file_remains_accessible_to_other_users() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("omarchy-spelling-bee-permfail-file-{nanos}"));
        let app_dir = root.join(APP_DATA_DIR_NAME);
        fs::create_dir_all(&app_dir).unwrap();

        let state_path = app_dir.join("state.json");
        let _ = load_or_init(&state_path).unwrap();
        fs::set_permissions(&app_dir, fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(&state_path, fs::Permissions::from_mode(0o644)).unwrap();

        // Simulate tightening failure (e.g. read-only mount or non-owned file): must decline to load.
        let err = load_existing_read_only_inner(&state_path, false).unwrap_err();
        assert!(matches!(err, StorageError::InsecurePermissions(_)));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn load_existing_read_only_declines_state_if_app_dir_remains_accessible_to_other_users() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("omarchy-spelling-bee-permfail-dir-{nanos}"));
        let app_dir = root.join(APP_DATA_DIR_NAME);
        fs::create_dir_all(&app_dir).unwrap();

        let state_path = app_dir.join("state.json");
        let _ = load_or_init(&state_path).unwrap();
        fs::set_permissions(&state_path, fs::Permissions::from_mode(0o600)).unwrap();
        fs::set_permissions(&app_dir, fs::Permissions::from_mode(0o755)).unwrap();

        // Simulate tightening failure on dedicated app dir: must decline to load.
        let err = load_existing_read_only_inner(&state_path, false).unwrap_err();
        assert!(matches!(err, StorageError::InsecurePermissions(_)));

        // Once permissions are private (0700 / 0600), read-only load succeeds even without chmod.
        fs::set_permissions(&app_dir, fs::Permissions::from_mode(0o700)).unwrap();
        let loaded = load_existing_read_only_inner(&state_path, false)
            .unwrap()
            .unwrap();
        assert_eq!(loaded.schema_version, STATE_SCHEMA_VERSION);

        let _ = fs::remove_dir_all(&root);
    }
}
