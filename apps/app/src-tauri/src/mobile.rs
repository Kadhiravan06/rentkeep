//! Android-only bridge: app-private paths, plugin registration and cache file checks.
//! Desktop builds keep the same command surface but fail closed with a clear error.

use crate::error::AppError;
use crate::session::Session;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(target_os = "android")]
use tauri::plugin::PluginHandle;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Wry};

#[cfg(target_os = "android")]
const ANDROID_PACKAGE: &str = "dev.tenantevidence.app";
#[cfg(target_os = "android")]
const ANDROID_PLUGIN_CLASS: &str = "TenantMobilePlugin";

/// App-private data and cache roots resolved once at startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl AppPaths {
    pub fn from_roots(data_dir: PathBuf, cache_dir: PathBuf) -> Self {
        Self {
            data_dir,
            cache_dir,
        }
    }

    pub fn live_vault_path(&self) -> PathBuf {
        Session::live_vault_path(&self.data_dir)
    }

    pub fn incoming_dir(&self) -> PathBuf {
        self.cache_dir.join("incoming")
    }

    pub fn share_dir(&self) -> PathBuf {
        self.cache_dir.join("share")
    }

    pub fn export_work_root(&self) -> PathBuf {
        self.cache_dir.join("export-work")
    }
}

/// Handle to the local Kotlin plugin. Empty on desktop.
pub struct AndroidMobile {
    #[cfg(target_os = "android")]
    handle: PluginHandle<Wry>,
}

/// Registers the local Kotlin `TenantMobilePlugin` on Android and a no-op state elsewhere.
pub fn init() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("tenant-mobile")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            let handle = api.register_android_plugin(ANDROID_PACKAGE, ANDROID_PLUGIN_CLASS)?;
            #[cfg(not(target_os = "android"))]
            let _ = &api;
            app.manage(AndroidMobile {
                #[cfg(target_os = "android")]
                handle,
            });
            Ok(())
        })
        .build()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformInfo {
    pub platform: String,
    pub mobile: bool,
    pub live_vault_path: Option<String>,
    pub live_vault_exists: bool,
}

fn regular_file_exists(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_file())
        .unwrap_or(false)
}

/// Pure platform report used by the `platform_info` command and unit tests.
pub fn platform_info_for(android: bool, data_dir: Option<&Path>) -> PlatformInfo {
    if android {
        if let Some(data_dir) = data_dir {
            let live = Session::live_vault_path(data_dir);
            return PlatformInfo {
                platform: "android".to_string(),
                mobile: true,
                live_vault_exists: regular_file_exists(&live),
                live_vault_path: Some(live.to_string_lossy().into_owned()),
            };
        }
    }
    PlatformInfo {
        platform: "desktop".to_string(),
        mobile: false,
        live_vault_path: None,
        live_vault_exists: false,
    }
}

pub fn ensure_android() -> Result<(), AppError> {
    if cfg!(target_os = "android") {
        Ok(())
    } else {
        Err(AppError::Mobile("available on Android only".to_string()))
    }
}

pub fn ensure_desktop() -> Result<(), AppError> {
    if cfg!(target_os = "android") {
        Err(AppError::Mobile("available on desktop only".to_string()))
    } else {
        Ok(())
    }
}

/// On Android, media paths come only from the plugin's app-cache incoming copies.
/// Desktop picks use native dialog paths, so the check is a no-op there.
pub fn validate_media_paths(paths: &AppPaths, media_paths: &[String]) -> Result<(), AppError> {
    if cfg!(target_os = "android") {
        validate_paths_in_dir(&paths.incoming_dir(), media_paths)?;
    }
    Ok(())
}

/// Validate every candidate path as a regular non-symlink file under `allowed_dir`.
pub fn validate_paths_in_dir(allowed_dir: &Path, candidates: &[String]) -> Result<(), AppError> {
    for candidate in candidates {
        validate_cache_file(allowed_dir, Path::new(candidate))?;
    }
    Ok(())
}

/// Check that `candidate` is a regular, non-symlink file whose canonical path is inside
/// `allowed_dir` (the app cache or one of its subdirectories).
pub fn validate_cache_file(allowed_dir: &Path, candidate: &Path) -> Result<PathBuf, AppError> {
    let metadata = fs::symlink_metadata(candidate)
        .map_err(|_| AppError::Mobile("file is not available in the app cache".to_string()))?;
    if !metadata.file_type().is_file() {
        return Err(AppError::Mobile(
            "file is not a regular app cache file".to_string(),
        ));
    }
    let canonical_dir = fs::canonicalize(allowed_dir)
        .map_err(|_| AppError::Mobile("app cache directory is unavailable".to_string()))?;
    let canonical = fs::canonicalize(candidate)
        .map_err(|_| AppError::Mobile("file is not available in the app cache".to_string()))?;
    if !canonical.starts_with(&canonical_dir) {
        return Err(AppError::Mobile(
            "file is outside the app cache".to_string(),
        ));
    }
    Ok(canonical)
}

fn validated_incoming_file(paths: &AppPaths, candidate: &str) -> Result<String, AppError> {
    let canonical = validate_cache_file(&paths.incoming_dir(), Path::new(candidate))?;
    Ok(canonical.to_string_lossy().into_owned())
}

#[derive(Debug, Default, Deserialize)]
struct PhotoResponse {
    #[serde(default)]
    path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct ImagesResponse {
    #[serde(default)]
    paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct VaultPickResponse {
    #[serde(default)]
    path: Option<String>,
}

#[derive(Serialize)]
struct ShareRequest<'a> {
    path: &'a str,
    mime: &'a str,
    title: Option<&'a str>,
}

#[cfg(target_os = "android")]
fn run_mobile<T: serde::de::DeserializeOwned>(
    mobile: &AndroidMobile,
    command: &str,
    payload: impl Serialize,
) -> Result<T, AppError> {
    mobile
        .handle
        .run_mobile_plugin(command, payload)
        .map_err(|err| AppError::Mobile(err.to_string()))
}

#[cfg(not(target_os = "android"))]
fn run_mobile<T: serde::de::DeserializeOwned>(
    _mobile: &AndroidMobile,
    command: &str,
    _payload: impl Serialize,
) -> Result<T, AppError> {
    Err(AppError::Mobile(format!(
        "{command} is available on Android only"
    )))
}

/// Cleanup helper for a raw path returned by the plugin when later validation failed.
/// Only removes entries whose parent resolves inside the incoming cache directory.
fn cleanup_incoming_unvalidated(paths: &AppPaths, raw: &str) {
    let candidate = Path::new(raw);
    let Ok(incoming) = fs::canonicalize(paths.incoming_dir()) else {
        return;
    };
    let Some(parent) = candidate.parent() else {
        return;
    };
    let Ok(canonical_parent) = fs::canonicalize(parent) else {
        return;
    };
    if canonical_parent == incoming || !canonical_parent.starts_with(&incoming) {
        return;
    }
    if let Ok(metadata) = fs::symlink_metadata(candidate) {
        if metadata.file_type().is_dir() {
            return;
        }
        let _ = fs::remove_file(candidate);
    }
    if fs::read_dir(&canonical_parent)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(false)
    {
        let _ = fs::remove_dir(&canonical_parent);
    }
}

/// Ask the native plugin for a camera photo or gallery images copied into the app cache.
pub fn pick_media(
    paths: &AppPaths,
    mobile: &AndroidMobile,
    source: &str,
) -> Result<Vec<String>, AppError> {
    ensure_android()?;
    match source {
        "camera" => {
            let response: PhotoResponse = run_mobile(mobile, "takePhoto", serde_json::json!({}))?;
            match response.path {
                Some(path) => match validated_incoming_file(paths, &path) {
                    Ok(validated) => Ok(vec![validated]),
                    Err(err) => {
                        cleanup_incoming_unvalidated(paths, &path);
                        Err(err)
                    }
                },
                None => Ok(vec![]),
            }
        }
        "gallery" => {
            let response: ImagesResponse = run_mobile(mobile, "pickImages", serde_json::json!({}))?;
            if response.paths.len() > 20 {
                for path in &response.paths {
                    cleanup_incoming_unvalidated(paths, path);
                }
                return Err(AppError::Mobile(
                    "too many photos selected (limit 20)".to_string(),
                ));
            }
            let mut out = Vec::with_capacity(response.paths.len());
            for path in &response.paths {
                match validated_incoming_file(paths, path) {
                    Ok(validated) => out.push(validated),
                    Err(err) => {
                        for raw in &response.paths {
                            cleanup_incoming_unvalidated(paths, raw);
                        }
                        return Err(err);
                    }
                }
            }
            Ok(out)
        }
        _ => Err(AppError::Mobile(format!("unknown photo source: {source}"))),
    }
}

/// Ask the native plugin to copy the chosen vault document into the app cache.
pub fn pick_vault_file(
    paths: &AppPaths,
    mobile: &AndroidMobile,
) -> Result<Option<String>, AppError> {
    ensure_android()?;
    let response: VaultPickResponse = run_mobile(mobile, "pickVaultFile", serde_json::json!({}))?;
    match response.path {
        Some(path) => match validated_incoming_file(paths, &path) {
            Ok(validated) => Ok(Some(validated)),
            Err(err) => {
                cleanup_incoming_unvalidated(paths, &path);
                Err(err)
            }
        },
        None => Ok(None),
    }
}

/// Remove a picked candidate and its timestamped incoming directory when empty.
pub fn cleanup_incoming_file(paths: &AppPaths, candidate: &Path) {
    let _ = fs::remove_file(candidate);
    let incoming = fs::canonicalize(paths.incoming_dir()).ok();
    if let (Some(incoming), Some(parent)) = (incoming, candidate.parent()) {
        if let Ok(canonical_parent) = fs::canonicalize(parent) {
            if canonical_parent != incoming && canonical_parent.starts_with(&incoming) {
                let _ = fs::remove_dir(parent);
            }
        }
    }
}

/// Validate and remove a discarded incoming draft photo or picked vault candidate.
pub fn discard_incoming(paths: &AppPaths, candidate: &str) -> Result<(), AppError> {
    let canonical = validate_cache_file(&paths.incoming_dir(), Path::new(candidate))?;
    cleanup_incoming_file(paths, &canonical);
    Ok(())
}

/// Validate that a share target is a regular file inside the share cache directory.
pub fn validated_share_file(paths: &AppPaths, path: &str) -> Result<PathBuf, AppError> {
    validate_cache_file(&paths.share_dir(), Path::new(path))
}

/// Hand a generated share output to the Android share sheet after validating it stays
/// inside the share cache directory (never incoming drafts or other cache files).
pub fn share_file(
    paths: &AppPaths,
    mobile: &AndroidMobile,
    path: &str,
    mime: &str,
    title: Option<&str>,
) -> Result<(), AppError> {
    ensure_android()?;
    let canonical = validated_share_file(paths, path)?;
    let canonical_text = canonical.to_string_lossy().into_owned();
    let _: serde_json::Value = run_mobile(
        mobile,
        "shareFile",
        ShareRequest {
            path: &canonical_text,
            mime,
            title,
        },
    )?;
    Ok(())
}

fn clear_directory_contents(dir: &Path) {
    let Ok(metadata) = fs::symlink_metadata(dir) else {
        return;
    };
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_dir() && !metadata.file_type().is_symlink() => {
                let _ = fs::remove_dir_all(&path);
            }
            Ok(_) => {
                let _ = fs::remove_file(&path);
            }
            Err(_) => {}
        }
    }
}

fn clear_stale_data_temps(data_dir: &Path) {
    let Ok(entries) = fs::read_dir(data_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !(name.starts_with(".vault-import-") || name.starts_with(".vault-copy-")) {
            continue;
        }
        let path = entry.path();
        if let Ok(metadata) = fs::symlink_metadata(&path) {
            if metadata.file_type().is_dir() && !metadata.file_type().is_symlink() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// Remove leftover cache drafts, share copies, export staging and stale vault temp files
/// from a prior process/activity. Called once on Android startup.
pub fn sweep_stale_cache(paths: &AppPaths) {
    clear_directory_contents(&paths.incoming_dir());
    clear_directory_contents(&paths.share_dir());
    clear_directory_contents(&paths.export_work_root());
    clear_stale_data_temps(&paths.data_dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_info_desktop_and_android_paths() {
        let desktop = platform_info_for(false, None);
        assert_eq!(desktop.platform, "desktop");
        assert!(!desktop.mobile);
        assert_eq!(desktop.live_vault_path, None);
        assert!(!desktop.live_vault_exists);
        let value = serde_json::to_value(&desktop).unwrap();
        assert_eq!(value["platform"], "desktop");
        assert_eq!(value["mobile"], false);
        assert_eq!(value["liveVaultPath"], serde_json::Value::Null);
        assert_eq!(value["liveVaultExists"], false);

        let dir = tempfile::tempdir().unwrap();
        let android = platform_info_for(true, Some(dir.path()));
        let live = Session::live_vault_path(dir.path());
        assert_eq!(android.platform, "android");
        assert!(android.mobile);
        assert_eq!(
            android.live_vault_path.as_deref(),
            Some(live.to_string_lossy().as_ref())
        );
        assert!(!android.live_vault_exists);
        fs::write(&live, b"placeholder").unwrap();
        assert!(platform_info_for(true, Some(dir.path())).live_vault_exists);
        // A directory at the live path is not reported as an existing vault file.
        let other = tempfile::tempdir().unwrap();
        fs::create_dir(Session::live_vault_path(other.path())).unwrap();
        assert!(!platform_info_for(true, Some(other.path())).live_vault_exists);
        // Android without a data dir falls back to the desktop report.
        assert_eq!(
            platform_info_for(true, None),
            platform_info_for(false, None)
        );
    }

    #[test]
    fn app_paths_derive_live_and_cache_locations() {
        let paths = AppPaths::from_roots(
            PathBuf::from("/data/app/files"),
            PathBuf::from("/data/app/cache"),
        );
        assert_eq!(
            paths.live_vault_path(),
            PathBuf::from("/data/app/files/vault.sqlite3")
        );
        assert_eq!(
            paths.incoming_dir(),
            PathBuf::from("/data/app/cache/incoming")
        );
        assert_eq!(paths.share_dir(), PathBuf::from("/data/app/cache/share"));
        assert_eq!(
            paths.export_work_root(),
            PathBuf::from("/data/app/cache/export-work")
        );
    }

    #[test]
    fn desktop_only_helpers_fail_closed() {
        if cfg!(target_os = "android") {
            return;
        }
        let paths = AppPaths::from_roots(PathBuf::from("/tmp/d"), PathBuf::from("/tmp/c"));
        let mobile = AndroidMobile {};
        for err in [
            pick_media(&paths, &mobile, "camera").unwrap_err(),
            pick_media(&paths, &mobile, "gallery").unwrap_err(),
            pick_vault_file(&paths, &mobile).unwrap_err(),
            share_file(&paths, &mobile, "/tmp/x", "application/zip", None).unwrap_err(),
            ensure_android().unwrap_err(),
        ] {
            assert!(
                err.to_string().contains("available on Android only"),
                "unexpected error: {err}"
            );
        }
    }

    #[test]
    fn validate_cache_file_enforces_regular_files_inside_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let incoming = cache.join("incoming");
        fs::create_dir_all(&incoming).unwrap();
        let inside = incoming.join("photo.jpg");
        fs::write(&inside, b"bytes").unwrap();
        assert_eq!(
            validate_cache_file(&cache, &inside).unwrap(),
            fs::canonicalize(&inside).unwrap()
        );
        assert_eq!(
            validate_cache_file(&incoming, &inside).unwrap(),
            fs::canonicalize(&inside).unwrap()
        );

        let outside = dir.path().join("outside.jpg");
        fs::write(&outside, b"bytes").unwrap();
        assert!(validate_cache_file(&cache, &outside).is_err());
        assert!(matches!(
            validate_cache_file(&cache, &incoming),
            Err(AppError::Mobile(_))
        ));
        assert!(matches!(
            validate_cache_file(&cache, &cache.join("missing.jpg")),
            Err(AppError::Mobile(_))
        ));
        assert!(matches!(
            validate_cache_file(&cache, &outside),
            Err(AppError::Mobile(msg)) if msg.contains("outside the app cache")
        ));
    }

    #[cfg(unix)]
    #[test]
    fn validate_cache_file_rejects_symlink_escapes_but_allows_contained_file() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        fs::create_dir_all(&cache).unwrap();
        let outside = dir.path().join("secret.sqlite3");
        fs::write(&outside, b"secret").unwrap();
        let link = cache.join("link.sqlite3");
        symlink(&outside, &link).unwrap();
        assert!(validate_cache_file(&cache, &link).is_err());

        let inside = cache.join("real.sqlite3");
        fs::write(&inside, b"vault").unwrap();
        let inside_link = cache.join("real-link.sqlite3");
        symlink(&inside, &inside_link).unwrap();
        // Symlinks themselves are never treated as regular cache files.
        assert!(validate_cache_file(&cache, &inside_link).is_err());
    }

    #[test]
    fn share_validation_only_accepts_share_outputs_not_incoming_or_other_cache_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_roots(dir.path().join("data"), dir.path().join("cache"));
        let incoming = paths.incoming_dir();
        let share = paths.share_dir();
        fs::create_dir_all(&incoming).unwrap();
        fs::create_dir_all(&share).unwrap();
        let draft = incoming.join("photo.jpg");
        let shared = share.join("pack.zip");
        fs::write(&draft, b"draft").unwrap();
        fs::write(&shared, b"zip").unwrap();
        assert!(validated_share_file(&paths, &draft.to_string_lossy()).is_err());
        assert_eq!(
            validated_share_file(&paths, &shared.to_string_lossy()).unwrap(),
            fs::canonicalize(&shared).unwrap()
        );
    }

    #[test]
    fn discard_incoming_removes_validated_cache_file_and_rejects_outside_paths() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_roots(dir.path().join("data"), dir.path().join("cache"));
        let stamp = paths.incoming_dir().join("555");
        fs::create_dir_all(&stamp).unwrap();
        let candidate = stamp.join("photo.jpg");
        fs::write(&candidate, b"photo").unwrap();
        discard_incoming(&paths, &candidate.to_string_lossy()).unwrap();
        assert!(!candidate.exists());
        assert!(!stamp.exists());

        let outside = dir.path().join("outside.txt");
        fs::write(&outside, b"keep").unwrap();
        assert!(discard_incoming(&paths, &outside.to_string_lossy()).is_err());
        assert!(outside.exists());
    }

    #[test]
    fn validate_paths_in_dir_checks_every_candidate() {
        let dir = tempfile::tempdir().unwrap();
        let allowed = dir.path().join("incoming");
        fs::create_dir_all(&allowed).unwrap();
        let good = allowed.join("a.jpg");
        fs::write(&good, b"a").unwrap();
        let outside = dir.path().join("b.jpg");
        fs::write(&outside, b"b").unwrap();
        validate_paths_in_dir(&allowed, &[good.to_string_lossy().into_owned()]).unwrap();
        assert!(validate_paths_in_dir(
            &allowed,
            &[
                good.to_string_lossy().into_owned(),
                outside.to_string_lossy().into_owned()
            ]
        )
        .is_err());
    }

    #[test]
    fn sweep_stale_cache_clears_leftovers_but_preserves_vault_and_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_roots(dir.path().join("data"), dir.path().join("cache"));
        fs::create_dir_all(paths.incoming_dir().join("1")).unwrap();
        fs::create_dir_all(paths.share_dir()).unwrap();
        fs::create_dir_all(paths.export_work_root().join(".share-export-1")).unwrap();
        fs::write(paths.incoming_dir().join("1/photo.jpg"), b"p").unwrap();
        fs::write(paths.share_dir().join("pack.zip"), b"z").unwrap();
        fs::write(paths.share_dir().join(".pack.zip.partial-1-0"), b"p").unwrap();
        fs::write(paths.export_work_root().join(".share-export-1/a"), b"s").unwrap();
        fs::create_dir_all(&paths.data_dir).unwrap();
        let live = paths.live_vault_path();
        let keep = paths.data_dir.join("notes.txt");
        let stale = paths.data_dir.join(".vault-import-1-0.tmp");
        let stale_copy = paths.data_dir.join(".vault-copy-1-0.tmp");
        fs::write(&live, b"live").unwrap();
        fs::write(&keep, b"keep").unwrap();
        fs::write(&stale, b"old").unwrap();
        fs::write(&stale_copy, b"old").unwrap();

        sweep_stale_cache(&paths);
        assert!(paths.incoming_dir().is_dir());
        assert!(!paths.incoming_dir().join("1").exists());
        assert!(!paths.share_dir().join("pack.zip").exists());
        assert!(!paths.share_dir().join(".pack.zip.partial-1-0").exists());
        assert!(!paths.export_work_root().join(".share-export-1").exists());
        assert!(paths.export_work_root().is_dir());
        assert_eq!(fs::read(&live).unwrap(), b"live");
        assert_eq!(fs::read(&keep).unwrap(), b"keep");
        assert!(!stale.exists());
        assert!(!stale_copy.exists());
    }

    #[test]
    fn cleanup_incoming_file_removes_candidate_and_empty_timestamp_dir() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_roots(dir.path().join("data"), dir.path().join("cache"));
        let stamp = paths.incoming_dir().join("12345");
        fs::create_dir_all(&stamp).unwrap();
        let candidate = stamp.join("vault.sqlite3");
        fs::write(&candidate, b"x").unwrap();
        cleanup_incoming_file(&paths, &candidate);
        assert!(!candidate.exists());
        assert!(!stamp.exists());
        assert!(paths.incoming_dir().is_dir());

        // A sibling file keeps the directory and is never removed.
        let stamp2 = paths.incoming_dir().join("67890");
        fs::create_dir_all(&stamp2).unwrap();
        let candidate = stamp2.join("a.sqlite3");
        let sibling = stamp2.join("b.jpg");
        fs::write(&candidate, b"x").unwrap();
        fs::write(&sibling, b"y").unwrap();
        cleanup_incoming_file(&paths, &candidate);
        assert!(!candidate.exists());
        assert!(sibling.exists());
    }
}
