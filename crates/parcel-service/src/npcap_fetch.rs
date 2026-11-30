use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, BufWriter, Read};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use parcel_ipc::messages::{NpcapFetch, Progress};
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    WinVerifyTrust,
};

use crate::counted::Counted;

const SITE: &str = "https://npcap.com";
/// The free installer is about 1 MB.
const MAX_INSTALLER: u64 = 32 * 1024 * 1024;
const MAX_PAGE: u64 = 2 * 1024 * 1024;

/// Downloads the official Npcap installer for the app to open: the free license allows
/// neither bundling it nor a silent install. The app can't go online itself, so the service
/// fetches it (the traffic shows as Parcel's).
#[derive(Clone)]
pub struct NpcapFetcher {
    dir: PathBuf,
    state: Arc<Mutex<NpcapFetch>>,
}

impl NpcapFetcher {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            state: Arc::default(),
        }
    }

    pub fn status(&self) -> NpcapFetch {
        self.state.lock().expect("npcap fetch lock").clone()
    }

    /// Starts a download unless one is running; returns the status right after.
    pub fn start(&self) -> NpcapFetch {
        {
            let mut state = self.state.lock().expect("npcap fetch lock");
            if state.running {
                return state.clone();
            }
            *state = NpcapFetch {
                running: true,
                ..NpcapFetch::default()
            };
        }
        let this = self.clone();
        std::thread::spawn(move || {
            let result = this.fetch();
            let mut state = this.state.lock().expect("npcap fetch lock");
            state.running = false;
            match result {
                Ok(path) => {
                    tracing::info!("Npcap: installer ready at {}", path.display());
                    state.installer = Some(path.to_string_lossy().into_owned());
                }
                Err(e) => {
                    tracing::error!("Npcap: {e}");
                    state.error = Some(e);
                }
            }
        });
        self.status()
    }

    fn fetch(&self) -> Result<PathBuf, String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(5 * 60)))
            .build()
            .into();
        let page = agent
            .get(SITE)
            .call()
            .map_err(|e| format!("can't reach npcap.com: {e}"))?
            .into_body()
            .with_config()
            .limit(MAX_PAGE)
            .read_to_string()
            .map_err(|e| format!("reading npcap.com: {e}"))?;
        let name = installer_name(&page)
            .ok_or_else(|| "npcap.com no longer links an installer Parcel recognizes".to_owned())?;
        std::fs::create_dir_all(&self.dir)
            .map_err(|e| format!("can't create {}: {e}", self.dir.display()))?;
        let path = self.dir.join(&name);
        if path.is_file() && verify_signature(&path).is_ok() {
            return Ok(path);
        }

        let url = format!("{SITE}/dist/{name}");
        tracing::info!("Npcap: downloading {url}");
        let response = agent
            .get(&url)
            .call()
            .map_err(|e| format!("downloading {name}: {e}"))?;
        let total = response.body().content_length().unwrap_or(0);
        if total > MAX_INSTALLER {
            return Err(format!("{name} is {total} bytes, far bigger than expected"));
        }
        let report = |done| {
            self.state.lock().expect("npcap fetch lock").progress = Progress { done, total };
        };
        report(0);
        let part = self.dir.join(format!("{name}.part"));
        let saved = (|| -> io::Result<()> {
            let mut out = BufWriter::new(File::create(&part)?);
            let body = response.into_body().into_reader().take(MAX_INSTALLER);
            io::copy(&mut Counted::new(body, &report), &mut out)?;
            out.into_inner()
                .map_err(io::IntoInnerError::into_error)?
                .sync_all()
        })();
        let checked = saved
            .map_err(|e| format!("downloading {name}: {e}"))
            .and_then(|()| verify_signature(&part).map_err(|e| format!("{name}: {e}")))
            .and_then(|()| {
                std::fs::rename(&part, &path).map_err(|e| format!("saving {name}: {e}"))
            });
        if checked.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        checked.map(|()| path)
    }
}

/// `npcap-1.90.exe` from the first `dist/npcap-<version>.exe` link on npcap.com's home page.
fn installer_name(page: &str) -> Option<String> {
    const LINK: &str = "dist/npcap-";
    page.match_indices(LINK).find_map(|(at, _)| {
        let rest = &page[at + LINK.len()..];
        let version_len = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        let version = rest[..version_len].trim_end_matches('.');
        let valid = !version.is_empty()
            && version.starts_with(|c: char| c.is_ascii_digit())
            && rest[version.len()..].starts_with(".exe");
        valid.then(|| format!("npcap-{version}.exe"))
    })
}

/// Checks the file's Authenticode signature chains to a trusted root.
fn verify_signature(path: &Path) -> Result<(), String> {
    let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        ..WINTRUST_FILE_INFO::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 {
            pFile: &raw mut file,
        },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..WINTRUST_DATA::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `data` points at `file`, which points at `wide`; all outlive both calls.
    let status = unsafe {
        WinVerifyTrust(
            std::ptr::null_mut(),
            &raw mut action,
            (&raw mut data).cast(),
        )
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: as above; this releases the state the first call allocated.
    unsafe {
        WinVerifyTrust(
            std::ptr::null_mut(),
            &raw mut action,
            (&raw mut data).cast(),
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(format!(
            "its signature doesn't check out (0x{:08x})",
            status.cast_unsigned()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_installer_link() {
        let page = r#"<a href="dist/npcap-sdk-1.15.zip">SDK</a> <a href="dist/npcap-1.90.exe">Npcap 1.90 installer</a> <a href="dist/npcap-1.80.exe">"#;
        assert_eq!(installer_name(page).as_deref(), Some("npcap-1.90.exe"));
    }

    #[test]
    fn ignores_links_that_are_not_an_installer() {
        for page in [
            "",
            "dist/npcap-1.90.zip",
            "dist/npcap-.exe",
            "dist/npcap-1.90.msi",
            "dist/npcap-../x.exe",
        ] {
            assert_eq!(installer_name(page), None, "{page:?}");
        }
    }

    #[test]
    fn an_unsigned_file_fails_the_check() {
        let path = std::env::temp_dir().join(format!("parcel-unsigned-{}.exe", std::process::id()));
        std::fs::write(&path, b"MZ not really a program").unwrap();
        let checked = verify_signature(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(checked.is_err());
    }

    /// Goes online: `cargo test -p parcel-service -- --ignored real_installer`.
    #[test]
    #[ignore = "downloads from npcap.com"]
    fn real_installer_downloads_and_checks_out() {
        let dir = std::env::temp_dir().join(format!("parcel-npcap-{}", std::process::id()));
        // `fetch` checks the signature before it answers.
        let fetched = NpcapFetcher::new(dir.clone()).fetch();
        let _ = std::fs::remove_dir_all(&dir);
        let name = fetched
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            name.starts_with("npcap-") && name.ends_with(".exe"),
            "{name}"
        );
    }
}
