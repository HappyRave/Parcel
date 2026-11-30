use std::path::Path;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime, State};
use tauri_plugin_updater::{Update, UpdaterExt};

pub const UPDATE_PROGRESS: &str = "update-progress";
const RELEASES: &str = "https://github.com/HappyRave/Parcel/releases/tag/v";

/// The update found by the last check, kept for `update_install`.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    current: String,
    notes: Option<String>,
    /// An installed copy has `uninstall.exe` beside the exe; uninstalled runs open the release page.
    installed: bool,
    page: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
}

/// Whether this executable sits in an NSIS-installed folder (`uninstall.exe` present).
#[must_use]
pub fn is_installed(exe_dir: &Path) -> bool {
    exe_dir.join("uninstall.exe").is_file()
}

fn build_info(
    version: String,
    current: String,
    body: Option<String>,
    installed: bool,
) -> UpdateInfo {
    let notes = body.filter(|b| !b.trim().is_empty());
    let page = format!("{RELEASES}{version}");
    UpdateInfo {
        version,
        current,
        notes,
        installed,
        page,
    }
}

/// The newer release, if any. Debug builds only check when asked (`manual`), so dev runs stay off
/// the network.
///
/// # Errors
/// When the update endpoint cannot be reached or its manifest is invalid.
#[tauri::command]
pub async fn update_check<R: Runtime>(
    app: AppHandle<R>,
    pending: State<'_, PendingUpdate>,
    manual: bool,
) -> Result<Option<UpdateInfo>, String> {
    if cfg!(debug_assertions) && !manual {
        return Ok(None);
    }
    let update = app
        .updater_builder()
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| format!("cannot check for updates: {e}"))?;
    let exe_dir = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .map(Path::to_path_buf)
        .ok_or("Parcel's own folder is unknown")?;
    let installed = is_installed(&exe_dir);
    let found = update.as_ref().map(|u| {
        build_info(
            u.version.clone(),
            u.current_version.clone(),
            u.body.clone(),
            installed,
        )
    });
    *pending.0.lock().expect("update lock") = update;
    Ok(found)
}

/// Downloads and runs the NSIS installer, which stops/updates the service and restarts Parcel.
///
/// # Errors
/// When no update is pending, or the download / signature check / installer launch fails.
#[tauri::command]
pub async fn update_install<R: Runtime>(
    app: AppHandle<R>,
    pending: State<'_, PendingUpdate>,
) -> Result<(), String> {
    let update = pending
        .0
        .lock()
        .expect("update lock")
        .take()
        .ok_or("no update to install; check again")?;
    let mut downloaded = 0u64;
    update
        .download_and_install(
            |chunk, total| {
                downloaded += chunk as u64;
                if let Err(e) = app.emit(UPDATE_PROGRESS, Progress { downloaded, total }) {
                    eprintln!("parcel: cannot emit {UPDATE_PROGRESS}: {e}");
                }
            },
            || {},
        )
        .await
        .map_err(|e| format!("cannot install the update: {e}"))?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_when_uninstaller_is_present() {
        let dir = std::env::temp_dir().join(format!("parcel-updater-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!is_installed(&dir));
        std::fs::write(dir.join("uninstall.exe"), b"").unwrap();
        assert!(is_installed(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn builds_update_info_and_trims_blank_notes() {
        let blank = build_info("0.2.0".into(), "0.1.0".into(), Some("   \n".into()), true);
        assert_eq!(
            blank,
            UpdateInfo {
                version: "0.2.0".into(),
                current: "0.1.0".into(),
                notes: None,
                installed: true,
                page: "https://github.com/HappyRave/Parcel/releases/tag/v0.2.0".into(),
            }
        );

        let with_notes = build_info(
            "0.2.0".into(),
            "0.1.0".into(),
            Some("Bug fixes.".into()),
            false,
        );
        assert_eq!(with_notes.notes.as_deref(), Some("Bug fixes."));
        assert!(!with_notes.installed);
    }
}
