use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use parcel_core::event::now_millis;
use parcel_core::store::{Store, local_offset};
use parcel_ipc::messages::{Reply, Request, Status, Storage};
use parcel_ipc::pipe::Handler;

use crate::dbip::GeoState;
use crate::favicon::Favicons;
use crate::npcap_fetch::NpcapFetcher;

/// How long a clear waits for the engine thread, which takes it between ticks.
const CLEAR_TIMEOUT: Duration = Duration::from_secs(20);

/// A request to the engine thread to delete history from before a local day (all when `None`);
/// it answers on the enclosed sender.
pub type ClearRequest = (Option<i64>, Sender<Result<(), String>>);

/// Answers the app's requests: history from a read-only connection beside the recorder's,
/// the settings sheet's status, DB-IP checks, clearing history, site icons and the Npcap
/// installer download.
///
/// # Errors
/// When the database can't be opened.
pub fn handler(
    db: &Path,
    geo: Arc<Mutex<GeoState>>,
    wake_geo: Sender<()>,
    clear: Sender<ClearRequest>,
    favicons: Favicons,
    npcap: NpcapFetcher,
) -> rusqlite::Result<Handler> {
    let store = Mutex::new(Store::open_read(db)?);
    let db = db.to_owned();
    let db_path = db.clone();
    let fetcher = npcap.clone();
    let status = move || {
        let geo = geo.lock().expect("geo state lock").clone();
        Reply::Status(Status {
            geo_month: geo.month,
            geo_checking: geo.checking,
            geo_error: geo.error,
            geo_progress: geo.progress,
            history_bytes: size_on_disk(&db),
            npcap: fetcher.status(),
        })
    };
    Ok(Arc::new(move |request| match request {
        Request::Usage { from, to, host } => store
            .lock()
            .expect("history store lock")
            .usage(from, to, now_millis(), local_offset(), host.as_deref())
            .map_or_else(
                |e| {
                    tracing::error!("history query failed: {e}");
                    error(e)
                },
                |apps| Reply::Usage { apps },
            ),
        Request::Daily { from, to, host } => store
            .lock()
            .expect("history store lock")
            .daily(from, to, host.as_deref())
            .map_or_else(
                |e| {
                    tracing::error!("daily history query failed: {e}");
                    error(e)
                },
                |days| Reply::Daily { days },
            ),
        Request::Series { step, .. } if step == 0 || step % 60_000 != 0 => {
            error(format!("bad series step {step} ms"))
        }
        Request::Series {
            from,
            to,
            step,
            hosts_of,
        } => store
            .lock()
            .expect("history store lock")
            .series(from, to, step, hosts_of.as_deref())
            .map_or_else(
                |e| {
                    tracing::error!("series history query failed: {e}");
                    error(e)
                },
                |bins| Reply::Series { bins },
            ),
        Request::HostDetail { step, .. } if step % 60_000 != 0 => {
            error(format!("bad host detail step {step} ms"))
        }
        Request::HostDetail {
            host,
            from,
            to,
            step,
            days_from,
            days_to,
        } => store
            .lock()
            .expect("history store lock")
            .host_detail(&host, (from, to, step), (days_from, days_to))
            .map_or_else(
                |e| {
                    tracing::error!("host detail query failed: {e}");
                    error(e)
                },
                |d| Reply::HostDetail(Box::new(d)),
            ),
        Request::Status => status(),
        Request::UpdateGeo => {
            if wake_geo.send(()).is_err() {
                return error("the DB-IP updater has stopped");
            }
            let mut reply = status();
            if let Reply::Status(s) = &mut reply {
                s.geo_checking = true;
            }
            reply
        }
        Request::Storage => {
            let read = store.lock().expect("history store lock").storage();
            read.map_or_else(
                |e| {
                    tracing::error!("storage query failed: {e}");
                    error(e)
                },
                |s| {
                    Reply::Storage(Storage {
                        bytes: size_on_disk(&db_path),
                        ..s
                    })
                },
            )
        }
        Request::ClearHistory { before } => match clear_history(&clear, before) {
            Ok(()) => {
                tracing::info!("history cleared (before day {before:?})");
                status()
            }
            Err(e) => {
                tracing::error!("clearing history failed: {e}");
                error(e)
            }
        },
        Request::Icon { service } => Reply::Icon {
            icon: favicons.get(&service),
        },
        Request::FetchNpcap => {
            npcap.start();
            status()
        }
    }))
}

fn clear_history(clear: &Sender<ClearRequest>, before: Option<i64>) -> Result<(), String> {
    let (done, wait) = mpsc::channel();
    clear
        .send((before, done))
        .map_err(|_| "the engine has stopped".to_owned())?;
    wait.recv_timeout(CLEAR_TIMEOUT)
        .map_err(|_| "the engine didn't answer".to_owned())?
}

fn error(e: impl ToString) -> Reply {
    Reply::Error {
        message: e.to_string(),
    }
}

/// The database plus its write-ahead log.
fn size_on_disk(db: &Path) -> u64 {
    let mut wal = db.as_os_str().to_owned();
    wal.push("-wal");
    [db.to_owned(), PathBuf::from(wal)]
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_counts_the_write_ahead_log() {
        let dir = std::env::temp_dir().join(format!("parcel-history-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("parcel.db");
        std::fs::write(&db, [0; 100]).unwrap();
        std::fs::write(dir.join("parcel.db-wal"), [0; 20]).unwrap();
        let size = size_on_disk(&db);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(size, 120);
    }

    #[test]
    fn a_clear_waits_for_the_engine_answer() {
        let (clear, requests) = mpsc::channel::<ClearRequest>();
        let engine = std::thread::spawn(move || {
            let (before, done) = requests.recv().unwrap();
            assert_eq!(before, Some(20_000));
            done.send(Err("disk full".into())).unwrap();
        });
        assert_eq!(
            clear_history(&clear, Some(20_000)),
            Err("disk full".to_owned())
        );
        engine.join().unwrap();
    }
}
