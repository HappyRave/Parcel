use std::collections::HashSet;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

use parcel_core::capture::{CaptureError, CaptureSource};
use parcel_core::event::{Event, now_millis};
use parcel_core::packet::Decoder;
use pcap::{Capture, Device};
use windows_service::service::{ServiceAccess, ServiceState};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW;

use crate::adapters;

const NAME: &str = "Npcap";

/// Packet capture on every hardware adapter that is up, one thread per adapter.
#[derive(Default)]
pub struct Npcap {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    /// GUIDs of the hardware adapters that were up at start, opened or not.
    adapters: HashSet<String>,
    /// A capture thread stopped on an error, e.g. its adapter was unplugged.
    failed: Arc<AtomicBool>,
}

/// Tells when the capture no longer matches the adapters: one of them failed, or one came up
/// (or Npcap arrived) since the start.
pub struct AdapterWatch {
    adapters: HashSet<String>,
    failed: Arc<AtomicBool>,
}

impl AdapterWatch {
    /// Blocking: reads the service list and the interface table.
    pub fn changed(&self) -> bool {
        if self.failed.load(Ordering::Relaxed) {
            return true;
        }
        if !ready() {
            return false;
        }
        adapters::hardware_up().is_ok_and(|up| has_new(&self.adapters, &up))
    }
}

/// An adapter is up that the capture didn't see at its start. Adapters that went down are left
/// alone: their thread waits for them.
fn has_new(seen: &HashSet<String>, up: &HashSet<String>) -> bool {
    !up.is_subset(seen)
}

fn failed(message: impl ToString) -> CaptureError {
    CaptureError::Failed {
        source_name: NAME,
        message: message.to_string(),
    }
}

fn npcap_dir() -> PathBuf {
    let system =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    system.join("System32").join("Npcap")
}

/// Npcap's library is in place and its driver is running: a capture can start.
pub fn ready() -> bool {
    npcap_dir().join("wpcap.dll").is_file() && driver_running()
}

fn driver_running() -> bool {
    let Ok(manager) = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
    else {
        return false;
    };
    manager
        .open_service("npcap", ServiceAccess::QUERY_STATUS)
        .and_then(|s| s.query_status())
        .is_ok_and(|s| s.current_state == ServiceState::Running)
}

/// Points the delay-loaded `wpcap.dll` at Npcap's folder. Without this check, a missing Npcap
/// would crash the process at the first pcap call.
fn load_npcap() -> Result<(), CaptureError> {
    let dir = npcap_dir();
    if !dir.join("wpcap.dll").is_file() {
        return Err(CaptureError::NotInstalled(NAME));
    }
    let wide: Vec<u16> = dir
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated and outlives the call.
    if unsafe { SetDllDirectoryW(wide.as_ptr()) } == 0 {
        return Err(failed(std::io::Error::last_os_error()));
    }
    Ok(())
}

impl Npcap {
    pub fn watch(&self) -> AdapterWatch {
        AdapterWatch {
            adapters: self.adapters.clone(),
            failed: self.failed.clone(),
        }
    }
}

impl CaptureSource for Npcap {
    fn start(&mut self, events: Sender<Event>) -> Result<(), CaptureError> {
        load_npcap()?;
        let hardware = adapters::hardware_up().map_err(|e| failed(format!("GetIfTable2: {e}")))?;
        self.adapters.clone_from(&hardware);
        let devices: Vec<Device> = Device::list()
            .map_err(failed)?
            .into_iter()
            .filter(|d| hardware.iter().any(|g| d.name.ends_with(g.as_str())))
            .collect();
        if devices.is_empty() {
            return Err(failed("no network adapter to capture on"));
        }
        let local: Vec<IpAddr> = devices
            .iter()
            .flat_map(|d| d.addresses.iter().map(|a| a.addr))
            .collect();

        self.stop.store(false, Ordering::Relaxed);
        for device in devices {
            let label = device.desc.clone().unwrap_or_else(|| device.name.clone());
            let cap = Capture::from_device(device)
                .and_then(|c| c.snaplen(65535).timeout(200).buffer_size(16 << 20).open());
            let mut cap = match cap {
                Ok(cap) => cap,
                Err(e) => {
                    tracing::error!("{NAME}: can't open {label}: {e}");
                    continue;
                }
            };
            let (stop, events, local) = (self.stop.clone(), events.clone(), local.clone());
            let failed = self.failed.clone();
            tracing::info!("{NAME}: capturing on {label}");
            self.threads.push(std::thread::spawn(move || {
                let mut decoder = Decoder::new(local);
                let mut closed = false;
                while !stop.load(Ordering::Relaxed) && !closed {
                    match cap.next_packet() {
                        Ok(p) => decoder.decode(now_millis(), p.data, p.header.len, &mut |e| {
                            closed |= events.send(e).is_err();
                        }),
                        Err(pcap::Error::TimeoutExpired) => {}
                        Err(e) => {
                            tracing::error!("{NAME}: {label}: {e}");
                            failed.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
            }));
        }
        if self.threads.is_empty() {
            return Err(failed("no adapter could be opened"));
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            if t.join().is_err() {
                tracing::error!("{NAME}: a capture thread panicked");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(guids: &[&str]) -> HashSet<String> {
        guids.iter().map(|&g| g.to_owned()).collect()
    }

    #[test]
    fn an_adapter_coming_up_is_new() {
        assert!(has_new(&set(&["{A}"]), &set(&["{A}", "{B}"])));
    }

    #[test]
    fn the_first_adapter_after_none_is_new() {
        assert!(has_new(&set(&[]), &set(&["{A}"])));
    }

    #[test]
    fn an_adapter_going_down_is_not_new() {
        assert!(!has_new(&set(&["{A}", "{B}"]), &set(&["{A}"])));
        assert!(!has_new(&set(&["{A}"]), &set(&[])));
    }

    #[test]
    fn the_same_adapters_are_not_new() {
        assert!(!has_new(&set(&["{A}"]), &set(&["{A}"])));
    }

    #[test]
    fn a_failed_thread_is_a_change() {
        let watch = AdapterWatch {
            adapters: set(&[]),
            failed: Arc::new(AtomicBool::new(true)),
        };
        assert!(watch.changed());
    }
}
