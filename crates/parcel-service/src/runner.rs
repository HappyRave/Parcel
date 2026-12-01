use std::collections::VecDeque;
use std::fs::File;
use std::future::Future;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use parcel_core::capture::{CaptureError, CaptureSource};
use parcel_core::event::Event;
use parcel_core::geo::Geo;
use parcel_core::store::{Recorder, Store};
use parcel_ipc::messages::{Capture, Greeting, Tick};
use parcel_ipc::pipe::{self, Greeter, PIPE_NAME};
use tokio::sync::broadcast;

use crate::capture::etw::Etw;
use crate::capture::lan::LanTable;
use crate::capture::npcap::{self, Npcap};
use crate::capture::ports::PortTable;
use crate::favicon::Favicons;
use crate::npcap_fetch::NpcapFetcher;
use crate::process::WinProcesses;
use crate::{data, dbip, history};

/// Seconds of ticks kept for new clients: the Live graph's 5-minute window.
const RECENT: usize = 300;
/// How often a run without Npcap looks for a fresh install.
const NPCAP_POLL: Duration = Duration::from_secs(3);

/// What outlives a restart of the capture: downloads, caches and the live graph's seconds.
struct Shared {
    data: PathBuf,
    geo: Arc<RwLock<Geo>>,
    geo_state: Arc<Mutex<dbip::GeoState>>,
    wake_dbip: mpsc::Sender<()>,
    favicons: Favicons,
    npcap_fetch: NpcapFetcher,
    recent: Arc<Mutex<VecDeque<Tick>>>,
}

enum End {
    Stopped(Result<(), String>),
    /// Npcap was installed while we ran without it: capture again with it.
    NpcapArrived,
}

/// Captures, records and serves the app until `stop` completes. Shared by console mode
/// (Ctrl+C) and the Windows service (the Service Control Manager's stop). When Npcap gets
/// installed meanwhile, the capture restarts with it in this process.
///
/// # Errors
/// A message when setup fails or the pipe server stops on its own.
pub fn run(record: Option<&Path>, stop: impl Future<Output = ()>) -> Result<(), String> {
    let runtime = tokio::runtime::Runtime::new().map_err(|e| format!("tokio runtime: {e}"))?;
    let data = data::dir().map_err(|e| format!("data folder: {e}"))?;
    let geo = Arc::new(RwLock::new(Geo::default()));
    let geo_state = Arc::new(Mutex::new(dbip::GeoState::default()));
    // Dropping every sender stops the updater; the handler holds one to ask for a check.
    let (wake_dbip, dbip_wakes) = mpsc::channel();
    let favicons = Favicons::spawn(data.join("favicons")).map_err(|e| format!("favicons: {e}"))?;
    // Never joined: it may be mid-download at shutdown, and holds nothing that needs closing.
    dbip::spawn(data.clone(), geo.clone(), geo_state.clone(), dbip_wakes);
    let shared = Shared {
        npcap_fetch: NpcapFetcher::new(data.join("npcap")),
        data,
        geo,
        geo_state,
        wake_dbip,
        favicons,
        // The live graph's per-second history, kept in memory only.
        recent: Arc::new(Mutex::new(VecDeque::with_capacity(RECENT))),
    };

    let mut stop = std::pin::pin!(stop);
    let mut append = false;
    loop {
        match session(&runtime, &shared, record, append, stop.as_mut())? {
            End::Stopped(result) => return result,
            End::NpcapArrived => {
                tracing::info!("Npcap is installed: restarting the capture with it");
                append = true;
            }
        }
    }
}

/// One run of the capture, engine and pipe server.
fn session(
    runtime: &tokio::runtime::Runtime,
    shared: &Shared,
    record: Option<&Path>,
    append: bool,
    stop: std::pin::Pin<&mut impl Future<Output = ()>>,
) -> Result<End, String> {
    let (events, rx) = mpsc::channel::<Event>();
    let rx = match record {
        Some(path) => recorder(path, rx, append)
            .map_err(|e| format!("can't record to {}: {e}", path.display()))?,
        None => rx,
    };
    let db = shared.data.join("parcel.db");
    let (clear, clears) = mpsc::channel::<history::ClearRequest>();
    let (store, answer) = Store::open(&db)
        .and_then(|store| {
            let answer = history::handler(
                &db,
                shared.geo_state.clone(),
                shared.wake_dbip.clone(),
                clear,
                shared.favicons.clone(),
                shared.npcap_fetch.clone(),
            )?;
            Ok((store, answer))
        })
        .map_err(|e| format!("history database {}: {e}", db.display()))?;

    let mut npcap = Npcap::default();
    let mut etw = Etw::default();
    let mut ports = PortTable::default();
    let mut lan = LanTable::default();
    let npcap_result = npcap.start(events.clone());
    let npcap_on = npcap_result.is_ok();
    // Only a missing Npcap is worth watching for: any other failure would restart in a loop.
    let npcap_missing = matches!(npcap_result, Err(CaptureError::NotInstalled(_)));
    if let Err(e) = npcap_result {
        tracing::warn!("{e}");
    }
    let etw_on = start(&mut etw, &events);
    start(&mut ports, &events);
    start(&mut lan, &events);
    if !npcap_on && !etw_on {
        tracing::error!("nothing is capturing: install Npcap or run as administrator");
    }

    let (ticks, _) = broadcast::channel(16);
    let engine = std::thread::spawn({
        let (ticks, recent) = (ticks.clone(), shared.recent.clone());
        let (geo, favicons) = (shared.geo.clone(), shared.favicons.clone());
        move || {
            let mut history = Recorder::new(store);
            parcel_core::engine::run(&rx, npcap_on, WinProcesses::new(), geo, |tick| {
                while let Ok((before, done)) = clears.try_recv() {
                    let _ = done.send(history.delete(before).map_err(|e| e.to_string()));
                }
                if let Err(e) = history.add(&tick) {
                    tracing::error!("history: a minute was lost: {e}");
                }
                favicons.see_tick(&tick);
                // Into `recent` before broadcasting, so a client greeted in between can't miss it.
                {
                    let mut recent = recent.lock().expect("recent lock");
                    if recent.len() == RECENT {
                        recent.pop_front();
                    }
                    recent.push_back(tick.clone());
                }
                // No subscribers is normal while the UI is closed.
                let _ = ticks.send(tick);
            });
            if let Err(e) = history.flush() {
                tracing::error!("history: the last minute was lost: {e}");
            }
        }
    });

    let version = concat!("parcel-service ", env!("CARGO_PKG_VERSION"));
    tracing::info!("{version} on {PIPE_NAME}");
    let capture = Capture {
        npcap: npcap_on,
        etw: etw_on,
    };
    let recent = shared.recent.clone();
    let greet: Greeter = Arc::new(move || Greeting {
        service: version.to_owned(),
        capture,
        recent: recent
            .lock()
            .expect("recent lock")
            .iter()
            .cloned()
            .collect(),
    });
    let end = runtime.block_on(async {
        tokio::select! {
            r = pipe::serve(PIPE_NAME, ticks, greet, answer) => End::Stopped(r.map_err(|e| e.to_string())),
            () = stop => End::Stopped(Ok(())),
            () = npcap_arrives(npcap_missing) => End::NpcapArrived,
        }
    });

    tracing::info!("stopping the capture");
    npcap.stop();
    etw.stop();
    ports.stop();
    lan.stop();
    drop(events);
    if engine.join().is_err() {
        return Err("engine thread panicked".into());
    }
    Ok(end)
}

/// Completes once Npcap is ready, if it was missing; never otherwise.
async fn npcap_arrives(missing: bool) {
    if !missing {
        return std::future::pending().await;
    }
    loop {
        tokio::time::sleep(NPCAP_POLL).await;
        if tokio::task::spawn_blocking(npcap::ready)
            .await
            .unwrap_or(false)
        {
            return;
        }
    }
}

fn start(source: &mut dyn CaptureSource, events: &mpsc::Sender<Event>) -> bool {
    match source.start(events.clone()) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("{e}");
            false
        }
    }
}

/// Writes every event to `path` as one JSON line, then passes it on.
fn recorder(path: &Path, rx: Receiver<Event>, append: bool) -> std::io::Result<Receiver<Event>> {
    let file = File::options()
        .create(true)
        .write(true)
        .append(append)
        .truncate(!append)
        .open(path)?;
    let mut out = BufWriter::new(file);
    let (fwd, fwd_rx) = mpsc::channel();
    std::thread::spawn(move || {
        for event in rx {
            let written = serde_json::to_writer(&mut out, &event)
                .map_err(std::io::Error::from)
                .and_then(|()| out.write_all(b"\n"));
            if let Err(e) = written {
                tracing::error!("recording stopped: {e}");
                return;
            }
            if fwd.send(event).is_err() {
                break;
            }
        }
        if let Err(e) = out.flush() {
            tracing::error!("recording: {e}");
        }
    });
    tracing::info!("recording events to {}", path.display());
    Ok(fwd_rx)
}
