use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use parcel_ipc::messages::{Request, Status};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::elevate::{self, Elevated};
use crate::{Link, ServiceState, ask_status, requester};

const DECLINED: &str = "Windows' permission was declined.";

/// One step of the first-run wizard (R7 W1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Step {
    Ready,
    /// Waiting for the user; `error` says why the last try failed.
    Needed {
        error: Option<String>,
    },
    /// Something is running; `total` is 0 when unknown.
    Busy {
        phase: Phase,
        done: u64,
        total: u64,
    },
    /// Can't tell until the service answers.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// Windows' permission prompt is up.
    Permission,
    Download,
    /// Npcap's own installer is open.
    Installer,
    /// Installed; waiting for the service to (re)start with it.
    Starting,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupView {
    /// Open the wizard: first launch, and something to do.
    pub wizard: bool,
    pub service: Step,
    pub npcap: Step,
    pub geo: Step,
    /// `YYYY-MM` of the location data in use.
    pub geo_month: Option<String>,
}

/// What the app itself is doing for a step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Job {
    #[default]
    Idle,
    Busy(Phase),
    Failed(String),
}

/// The wizard's state: whether first run is done, and the installs under way.
pub struct Setup {
    done_marker: PathBuf,
    service: Mutex<Job>,
    npcap: Mutex<Job>,
}

impl Setup {
    pub fn new(config_dir: &Path) -> Self {
        Self {
            done_marker: config_dir.join("setup-done"),
            service: Mutex::default(),
            npcap: Mutex::default(),
        }
    }

    fn first_run(&self) -> bool {
        !self.done_marker.exists()
    }

    fn finish(&self) -> Result<(), String> {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = self.done_marker.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&self.done_marker, b"")
        };
        write().map_err(|e| format!("can't save {}: {e}", self.done_marker.display()))
    }
}

fn set(job: &Mutex<Job>, to: Job) {
    *job.lock().expect("setup lock") = to;
}

fn job_step(job: &Job, done: u64, total: u64) -> Step {
    match job {
        Job::Idle => Step::Needed { error: None },
        Job::Failed(e) => Step::Needed {
            error: Some(e.clone()),
        },
        Job::Busy(phase) => Step::Busy {
            phase: *phase,
            done,
            total,
        },
    }
}

/// The wizard's steps from the link to the service, its status and the app's own jobs.
pub fn view(
    first_run: bool,
    link: &ServiceState,
    status: Option<&Status>,
    service_job: &Job,
    npcap_job: &Job,
) -> SetupView {
    let (service, npcap) = match link {
        ServiceState::Connected { capture, .. } => {
            let npcap = if capture.npcap {
                Step::Ready
            } else {
                let p = status.map(|s| s.npcap.progress).unwrap_or_default();
                job_step(npcap_job, p.done, p.total)
            };
            (Step::Ready, npcap)
        }
        // Npcap went in: the service restarts its capture, dropping the link for a moment.
        _ if *npcap_job == Job::Busy(Phase::Starting) => {
            let restarting = job_step(npcap_job, 0, 0);
            (restarting.clone(), restarting)
        }
        ServiceState::Connecting if *service_job == Job::Idle => (Step::Unknown, Step::Unknown),
        _ => (job_step(service_job, 0, 0), Step::Unknown),
    };
    let geo = match (link, status) {
        (ServiceState::Connected { .. }, Some(s)) => {
            if s.geo_month.is_some() {
                Step::Ready
            } else if let (Some(e), false) = (&s.geo_error, s.geo_checking) {
                Step::Needed {
                    error: Some(e.clone()),
                }
            } else {
                Step::Busy {
                    phase: Phase::Download,
                    done: s.geo_progress.done,
                    total: s.geo_progress.total,
                }
            }
        }
        _ => Step::Unknown,
    };
    let todo = |s: &Step| matches!(s, Step::Needed { .. } | Step::Busy { .. });
    SetupView {
        wizard: first_run
            && service != Step::Unknown
            && (todo(&service) || todo(&npcap) || todo(&geo)),
        service,
        npcap,
        geo,
        geo_month: status.and_then(|s| s.geo_month.clone()),
    }
}

/// The wizard's state; polled while it's open. First run ends by itself when nothing is left.
#[tauri::command]
pub async fn setup_view(app: AppHandle) -> Result<SetupView, String> {
    let link = app.state::<Link>().state.lock().expect("link lock").clone();
    let status = match (&link, requester(&app.state::<Link>())) {
        (ServiceState::Connected { .. }, Ok(r)) => ask_status(&r, Request::Status).await.ok(),
        _ => None,
    };
    let setup = app.state::<Setup>();
    // Once a step is done, a job's leftover state would only mislead a later look.
    if let ServiceState::Connected { capture, .. } = &link {
        set(&setup.service, Job::Idle);
        if capture.npcap {
            set(&setup.npcap, Job::Idle);
        }
    }
    let first_run = setup.first_run();
    let service_job = setup.service.lock().expect("setup lock").clone();
    let npcap_job = setup.npcap.lock().expect("setup lock").clone();
    let mut view = view(first_run, &link, status.as_ref(), &service_job, &npcap_job);
    let all_ready = [&view.service, &view.npcap, &view.geo]
        .iter()
        .all(|s| **s == Step::Ready);
    if first_run && all_ready {
        setup.finish()?;
        view.wizard = false;
    }
    Ok(view)
}

#[tauri::command]
pub fn finish_setup(app: AppHandle) -> Result<(), String> {
    app.state::<Setup>().finish()
}

/// `parcel-service.exe` ships next to the app (a Tauri sidecar; in dev, the same target folder).
fn service_exe() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("can't find Parcel's own folder: {e}"))?
        .with_file_name("parcel-service.exe");
    if exe.is_file() {
        Ok(exe)
    } else {
        Err(format!("{} is missing.", exe.display()))
    }
}

/// Installs (or repairs) and starts the service with one UAC prompt; `setup_view` follows it.
#[tauri::command]
pub fn install_service(app: AppHandle) {
    let setup = app.state::<Setup>();
    if matches!(*setup.service.lock().expect("setup lock"), Job::Busy(_)) {
        return;
    }
    set(&setup.service, Job::Busy(Phase::Permission));
    tauri::async_runtime::spawn_blocking(move || {
        let result = service_exe().and_then(|exe| elevate::run(&exe, "install", false));
        let job = match result {
            Ok(Elevated::Exited(0)) => Job::Busy(Phase::Starting),
            Ok(Elevated::Exited(code)) => Job::Failed(format!(
                "Installing the service failed (exit code {code}). Running parcel-service.exe install as administrator shows why."
            )),
            Ok(Elevated::Declined) => Job::Failed(format!(
                "{DECLINED} Parcel can't record without the service."
            )),
            Err(e) => Job::Failed(e),
        };
        set(&app.state::<Setup>().service, job);
    });
}

fn npcap_installed() -> bool {
    let system =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    system.join(r"System32\Npcap\wpcap.dll").is_file()
}

/// Has the service download Npcap's installer, then opens it (one UAC prompt) and waits for
/// it; the service switches to Npcap by itself. `setup_view` follows it.
#[tauri::command]
pub fn install_npcap(app: AppHandle) {
    let setup = app.state::<Setup>();
    if matches!(*setup.npcap.lock().expect("setup lock"), Job::Busy(_)) {
        return;
    }
    set(&setup.npcap, Job::Busy(Phase::Download));
    tauri::async_runtime::spawn(async move {
        let job = match fetch_and_run(&app).await {
            Ok(job) => job,
            Err(e) => Job::Failed(e),
        };
        set(&app.state::<Setup>().npcap, job);
    });
}

async fn fetch_and_run(app: &AppHandle) -> Result<Job, String> {
    let requester = requester(&app.state::<Link>())?;
    let mut status = ask_status(&requester, Request::FetchNpcap).await?;
    let installer = loop {
        if let Some(path) = status.npcap.installer {
            break PathBuf::from(path);
        }
        if let Some(e) = status.npcap.error {
            return Err(format!("Couldn't download Npcap: {e}."));
        }
        if !status.npcap.running {
            return Err("The Npcap download stopped.".into());
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        status = ask_status(&requester, Request::Status).await?;
    };
    set(&app.state::<Setup>().npcap, Job::Busy(Phase::Installer));
    let ran = tauri::async_runtime::spawn_blocking(move || elevate::run(&installer, "", true))
        .await
        .map_err(|e| e.to_string())??;
    Ok(match ran {
        Elevated::Declined => Job::Failed(DECLINED.into()),
        Elevated::Exited(_) if npcap_installed() => Job::Busy(Phase::Starting),
        Elevated::Exited(_) => {
            Job::Failed("The Npcap installer closed before Npcap was installed.".into())
        }
    })
}

#[cfg(test)]
mod tests {
    use parcel_ipc::messages::{Capture, NpcapFetch, Progress};

    use super::*;

    fn connected(npcap: bool) -> ServiceState {
        ServiceState::Connected {
            service: "parcel-service 0.1.0".into(),
            capture: Capture { npcap, etw: true },
        }
    }

    fn status(month: Option<&str>) -> Status {
        Status {
            geo_month: month.map(str::to_owned),
            ..Status::default()
        }
    }

    const NEEDED: Step = Step::Needed { error: None };

    #[test]
    fn nothing_to_do_opens_no_wizard() {
        let v = view(
            true,
            &connected(true),
            Some(&status(Some("2026-11"))),
            &Job::Idle,
            &Job::Idle,
        );
        assert_eq!(
            (v.service, v.npcap, v.geo),
            (Step::Ready, Step::Ready, Step::Ready)
        );
        assert!(!v.wizard);
        assert_eq!(v.geo_month.as_deref(), Some("2026-11"));
    }

    #[test]
    fn missing_npcap_opens_the_wizard_on_first_run_only() {
        let s = status(Some("2026-11"));
        let first = view(true, &connected(false), Some(&s), &Job::Idle, &Job::Idle);
        assert_eq!(first.npcap, NEEDED);
        assert!(first.wizard);
        assert!(!view(false, &connected(false), Some(&s), &Job::Idle, &Job::Idle).wizard);
    }

    #[test]
    fn no_service_needs_the_service_and_hides_the_rest() {
        let offline = ServiceState::Offline {
            reason: "the service isn't running".into(),
        };
        let v = view(true, &offline, None, &Job::Idle, &Job::Idle);
        assert_eq!(
            (v.service, v.npcap, v.geo),
            (NEEDED, Step::Unknown, Step::Unknown)
        );
        assert!(v.wizard);
    }

    #[test]
    fn still_connecting_decides_nothing() {
        let v = view(
            true,
            &ServiceState::Connecting,
            None,
            &Job::Idle,
            &Job::Idle,
        );
        assert_eq!(v.service, Step::Unknown);
        assert!(!v.wizard);
    }

    #[test]
    fn a_service_install_shows_its_phase_and_failure() {
        let offline = ServiceState::Offline { reason: "x".into() };
        let asking = view(
            true,
            &offline,
            None,
            &Job::Busy(Phase::Permission),
            &Job::Idle,
        );
        assert_eq!(
            asking.service,
            Step::Busy {
                phase: Phase::Permission,
                done: 0,
                total: 0
            }
        );
        // Between the install and the first connection, the link may still say connecting.
        let starting = view(
            true,
            &ServiceState::Connecting,
            None,
            &Job::Busy(Phase::Starting),
            &Job::Idle,
        );
        assert!(matches!(
            starting.service,
            Step::Busy {
                phase: Phase::Starting,
                ..
            }
        ));
        let failed = view(true, &offline, None, &Job::Failed("no".into()), &Job::Idle);
        assert_eq!(
            failed.service,
            Step::Needed {
                error: Some("no".into())
            }
        );
    }

    #[test]
    fn the_restart_after_npcap_is_not_a_missing_service() {
        let gone = ServiceState::Offline {
            reason: "the service stopped".into(),
        };
        let v = view(true, &gone, None, &Job::Idle, &Job::Busy(Phase::Starting));
        assert!(matches!(
            v.service,
            Step::Busy {
                phase: Phase::Starting,
                ..
            }
        ));
        assert!(matches!(
            v.npcap,
            Step::Busy {
                phase: Phase::Starting,
                ..
            }
        ));
    }

    #[test]
    fn the_npcap_download_reports_its_bytes() {
        let s = Status {
            npcap: NpcapFetch {
                running: true,
                progress: Progress {
                    done: 300,
                    total: 1000,
                },
                ..NpcapFetch::default()
            },
            ..status(Some("2026-11"))
        };
        let v = view(
            true,
            &connected(false),
            Some(&s),
            &Job::Idle,
            &Job::Busy(Phase::Download),
        );
        assert_eq!(
            v.npcap,
            Step::Busy {
                phase: Phase::Download,
                done: 300,
                total: 1000
            }
        );
    }

    #[test]
    fn location_data_downloads_then_fails_or_lands() {
        let downloading = Status {
            geo_checking: true,
            geo_progress: Progress { done: 5, total: 60 },
            ..status(None)
        };
        let v = view(
            true,
            &connected(true),
            Some(&downloading),
            &Job::Idle,
            &Job::Idle,
        );
        assert_eq!(
            v.geo,
            Step::Busy {
                phase: Phase::Download,
                done: 5,
                total: 60
            }
        );
        assert!(v.wizard);
        let failed = Status {
            geo_error: Some("offline".into()),
            ..status(None)
        };
        let v = view(
            true,
            &connected(true),
            Some(&failed),
            &Job::Idle,
            &Job::Idle,
        );
        assert_eq!(
            v.geo,
            Step::Needed {
                error: Some("offline".into())
            }
        );
        // A retry under way shows as a download again, not the old error.
        let retrying = Status {
            geo_checking: true,
            ..failed
        };
        let v = view(
            true,
            &connected(true),
            Some(&retrying),
            &Job::Idle,
            &Job::Idle,
        );
        assert!(matches!(v.geo, Step::Busy { .. }));
    }

    #[test]
    fn first_run_ends_with_the_marker() {
        let dir = std::env::temp_dir().join(format!("parcel-setup-{}", std::process::id()));
        let setup = Setup::new(&dir);
        let before = setup.first_run();
        setup.finish().unwrap();
        let after = setup.first_run();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(before && !after);
    }
}
