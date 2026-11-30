use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use parcel_core::capture::{CaptureError, CaptureSource};
use parcel_core::event::{DeviceSource, Event, Millis, Neighbor, now_millis};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIpForwardTable2, GetIpNetTable2, MIB_IPFORWARD_TABLE2, MIB_IPNET_TABLE2,
};
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, GetNameInfoW, IN_ADDR, IN_ADDR_0, NI_NAMEREQD, NI_NOFQDN,
    NlnsProbe, SOCKADDR, SOCKADDR_IN, SOCKADDR_INET, WSADATA, WSAStartup,
};

const EVERY: Duration = Duration::from_secs(10);
/// A LAN address is looked up again after this long, hit or miss.
const LOOKUP_AGAIN: Millis = 60 * 60_000;

/// Polls the neighbour table (hardware address per LAN address) and the default gateways, and
/// asks the OS resolver for the name of each new IPv4 neighbour (DNS PTR, else NetBIOS / LLMNR:
/// these lookups show up as Parcel's own traffic).
#[derive(Default)]
pub struct LanTable {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl CaptureSource for LanTable {
    fn start(&mut self, events: Sender<Event>) -> Result<(), CaptureError> {
        let (stop, stopped) = channel();
        self.stop = Some(stop);
        self.thread = Some(std::thread::spawn(move || {
            let mut wsa = WSADATA::default();
            // SAFETY: `wsa` is a valid out pointer. Winsock counts startups; this one is never
            // undone, which only keeps ws2_32 initialised for the process's lifetime.
            let err = unsafe { WSAStartup(0x0202, &raw mut wsa) };
            if err != 0 {
                tracing::error!("LAN names: WSAStartup failed: {err}");
            }
            poll(&events, &stopped, err == 0);
        }));
        Ok(())
    }

    fn stop(&mut self) {
        drop(self.stop.take());
        if let Some(t) = self.thread.take()
            && t.join().is_err()
        {
            tracing::error!("LAN table thread panicked");
        }
    }
}

fn poll(events: &Sender<Event>, stopped: &Receiver<()>, lookups: bool) {
    let mut looked: HashMap<Ipv4Addr, Millis> = HashMap::new();
    loop {
        let at = now_millis();
        let entries = neighbors();
        let v4: Vec<Ipv4Addr> = entries
            .iter()
            .filter_map(|n| match n.ip {
                IpAddr::V4(v4) if v4.is_private() => Some(v4),
                _ => None,
            })
            .collect();
        let snapshot = [
            Event::Neighbors { at, entries },
            Event::Gateways {
                at,
                ips: gateways(),
            },
        ];
        for event in snapshot {
            if events.send(event).is_err() {
                return;
            }
        }
        for ip in v4 {
            if !lookups || looked.get(&ip).is_some_and(|&t| at - t < LOOKUP_AGAIN) {
                continue;
            }
            looked.insert(ip, at);
            if let Some(name) = reverse(ip) {
                let event = Event::DeviceName {
                    at: now_millis(),
                    ip: IpAddr::V4(ip),
                    name,
                    source: DeviceSource::Ptr,
                };
                if events.send(event).is_err() {
                    return;
                }
            }
            if !matches!(stopped.try_recv(), Err(TryRecvError::Empty)) {
                return;
            }
        }
        match stopped.recv_timeout(EVERY) {
            Err(RecvTimeoutError::Timeout) => {}
            Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn ip_of(addr: &SOCKADDR_INET) -> Option<IpAddr> {
    // SAFETY: `si_family` is valid in every variant and says which one is filled in.
    unsafe {
        match addr.si_family {
            AF_INET => Some(IpAddr::V4(Ipv4Addr::from(u32::from_be(
                addr.Ipv4.sin_addr.S_un.S_addr,
            )))),
            AF_INET6 => Some(IpAddr::V6(Ipv6Addr::from(addr.Ipv6.sin6_addr.u.Byte))),
            _ => None,
        }
    }
}

/// Unicast neighbours with a real hardware address, IPv4 and IPv6.
fn neighbors() -> Vec<Neighbor> {
    let mut table: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
    // SAFETY: on success `table` points to a table we free below.
    let err = unsafe { GetIpNetTable2(AF_UNSPEC, &raw mut table) };
    if err != 0 {
        tracing::error!("neighbour table read failed: {err}");
        return Vec::new();
    }
    // SAFETY: GetIpNetTable2 succeeded, so `table` holds `NumEntries` rows.
    let rows = unsafe {
        std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize)
    };
    let out = rows
        .iter()
        .filter(|r| r.PhysicalAddressLength == 6 && r.State >= NlnsProbe)
        .filter_map(|r| {
            let mut mac = [0u8; 6];
            mac.copy_from_slice(&r.PhysicalAddress[..6]);
            let ip = ip_of(&r.Address)?.to_canonical();
            let unicast = mac[0] & 1 == 0 && mac != [0; 6];
            (unicast && !ip.is_loopback() && !ip.is_multicast()).then_some(Neighbor { ip, mac })
        })
        .collect();
    // SAFETY: `table` came from GetIpNetTable2 and is not used after this.
    unsafe { FreeMibTable(table.cast()) };
    out
}

/// Next hops of the default routes.
fn gateways() -> Vec<IpAddr> {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
    // SAFETY: on success `table` points to a table we free below.
    let err = unsafe { GetIpForwardTable2(AF_UNSPEC, &raw mut table) };
    if err != 0 {
        tracing::error!("route table read failed: {err}");
        return Vec::new();
    }
    // SAFETY: GetIpForwardTable2 succeeded, so `table` holds `NumEntries` rows.
    let rows = unsafe {
        std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize)
    };
    let mut out: Vec<IpAddr> = rows
        .iter()
        .filter(|r| r.DestinationPrefix.PrefixLength == 0)
        .filter_map(|r| ip_of(&r.NextHop))
        .map(|ip| ip.to_canonical())
        .filter(|ip| !ip.is_unspecified())
        .collect();
    // SAFETY: `table` came from GetIpForwardTable2 and is not used after this.
    unsafe { FreeMibTable(table.cast()) };
    out.sort_unstable();
    out.dedup();
    out
}

/// The OS resolver's name for `ip`, its first label only.
fn reverse(ip: Ipv4Addr) -> Option<String> {
    let addr = SOCKADDR_IN {
        sin_family: AF_INET,
        sin_port: 0,
        sin_addr: IN_ADDR {
            S_un: IN_ADDR_0 {
                S_addr: u32::from(ip).to_be(),
            },
        },
        sin_zero: [0; 8],
    };
    let mut host = [0u16; 256];
    // SAFETY: `addr` is a valid IPv4 socket address of the given size, `host` a buffer of the
    // given length; no service buffer is asked for.
    let err = unsafe {
        GetNameInfoW(
            (&raw const addr).cast::<SOCKADDR>(),
            size_of::<SOCKADDR_IN>() as i32,
            host.as_mut_ptr(),
            host.len() as u32,
            std::ptr::null_mut(),
            0,
            (NI_NAMEREQD | NI_NOFQDN) as i32,
        )
    };
    if err != 0 {
        return None;
    }
    let len = host.iter().position(|&c| c == 0).unwrap_or(host.len());
    let name = String::from_utf16_lossy(&host[..len]);
    let label = name.split('.').next().unwrap_or_default().trim();
    (!label.is_empty() && label.parse::<u8>().is_err()).then(|| label.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_live_tables() {
        // Any machine with a network has a default route, and its router is a neighbour.
        let gateways = gateways();
        assert!(!gateways.is_empty(), "no default gateway?");
        let neighbors = neighbors();
        assert!(
            gateways
                .iter()
                .any(|g| neighbors.iter().any(|n| n.ip == *g)),
            "{gateways:?} not in {neighbors:?}"
        );
    }

    #[test]
    fn loopback_reverse_looks_up_to_this_machine() {
        let mut wsa = WSADATA::default();
        // SAFETY: as in `start`.
        assert_eq!(unsafe { WSAStartup(0x0202, &raw mut wsa) }, 0);
        let me = reverse(Ipv4Addr::LOCALHOST);
        assert!(me.is_some_and(|n| !n.is_empty()));
    }
}
