use std::collections::{HashMap, HashSet};
use std::net::IpAddr;

use crate::announce::readable;
use crate::event::{DeviceSource, Millis, Neighbor};
use crate::oui;

/// Hardware addresses and names unseen for this long are forgotten.
const TTL: Millis = 60 * 60_000;

/// What the host table shows for a LAN-side address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Identity: the hardware address when known, so a device's IPv4 and IPv6 addresses are one
    /// row; else the address.
    pub key: String,
    /// `Router`, the best name the device goes by, else `<maker> device`.
    pub name: Option<String>,
    /// The registered maker, or `private MAC` for a randomised address.
    pub maker: Option<String>,
    /// Every address of the device, IPv4 first.
    pub addrs: Vec<String>,
}

/// LAN devices, from the neighbour table, the gateways and the names devices go by.
#[derive(Default)]
pub struct Lan {
    macs: HashMap<IpAddr, ([u8; 6], Millis)>,
    names: HashMap<IpAddr, (String, DeviceSource, Millis)>,
    gateways: HashSet<IpAddr>,
}

impl Lan {
    pub fn neighbors(&mut self, at: Millis, entries: &[Neighbor]) {
        for n in entries {
            self.macs.insert(n.ip.to_canonical(), (n.mac, at));
        }
    }

    pub fn gateways(&mut self, ips: &[IpAddr]) {
        self.gateways = ips.iter().map(|ip| ip.to_canonical()).collect();
    }

    /// Keeps `name` unless it is a serial or hardware address, or the address already has one
    /// from a better source.
    pub fn name(&mut self, at: Millis, ip: IpAddr, name: &str, source: DeviceSource) {
        let Some(name) = readable(name) else {
            return;
        };
        let worse = self
            .names
            .get(&ip)
            .is_some_and(|(_, have, _)| *have > source);
        if !worse {
            self.names.insert(ip, (name, source, at));
        }
    }

    /// The address is in the neighbour table: on this LAN, even with a public IPv6 address.
    #[must_use]
    pub fn is_neighbor(&self, ip: IpAddr) -> bool {
        self.macs.contains_key(&ip)
    }

    #[must_use]
    pub fn device(&self, ip: IpAddr) -> Device {
        let mac = self
            .macs
            .get(&ip)
            .map(|&(mac, _)| mac)
            .or_else(|| eui64(ip));
        let mut ips: Vec<IpAddr> = match mac {
            Some(mac) => self
                .macs
                .iter()
                .filter(|(_, (m, _))| *m == mac)
                .map(|(&ip, _)| ip)
                .collect(),
            None => Vec::new(),
        };
        if !ips.contains(&ip) {
            ips.push(ip);
        }
        ips.sort_by_key(|ip| (ip.is_ipv6(), *ip));
        let name = ips
            .iter()
            .filter_map(|ip| self.names.get(ip))
            .max_by_key(|(_, source, at)| (*source, *at))
            .map(|(name, ..)| name.clone());
        let maker = mac.and_then(|mac| {
            if oui::is_private(mac) {
                Some("private MAC".to_owned())
            } else {
                oui::maker(mac).map(str::to_owned)
            }
        });
        let router = ips.iter().any(|ip| self.gateways.contains(ip));
        let name = if router {
            Some("Router".to_owned())
        } else {
            name.or_else(|| {
                let maker = mac.and_then(oui::maker)?;
                Some(format!("{maker} device"))
            })
        };
        Device {
            key: mac.map_or_else(|| ip.to_string(), mac_string),
            name,
            maker,
            addrs: ips.iter().map(ToString::to_string).collect(),
        }
    }

    pub fn prune(&mut self, now: Millis) {
        self.macs.retain(|_, (_, at)| now.saturating_sub(*at) < TTL);
        self.names
            .retain(|_, (.., at)| now.saturating_sub(*at) < TTL);
    }
}

/// The hardware address inside a link-local IPv6 address built from it (EUI-64: `ff:fe` in the
/// middle, the universal/local bit flipped).
fn eui64(ip: IpAddr) -> Option<[u8; 6]> {
    let IpAddr::V6(v6) = ip else {
        return None;
    };
    let b = v6.octets();
    let link_local = b[0] == 0xfe && b[1] & 0xc0 == 0x80;
    (link_local && b[11] == 0xff && b[12] == 0xfe)
        .then(|| [b[8] ^ 0x02, b[9], b[10], b[13], b[14], b[15]])
}

fn mac_string(mac: [u8; 6]) -> String {
    mac.map(|b| format!("{b:02x}")).join(":")
}

/// What well-known port a flow uses, for LAN and loopback rows.
#[must_use]
pub fn port_label(port: u16) -> Option<&'static str> {
    Some(match port {
        20 | 21 => "FTP",
        22 => "SSH",
        23 => "Telnet",
        25 | 587 => "SMTP",
        53 => "DNS",
        67 | 68 => "DHCP",
        80 | 8080 => "HTTP",
        88 => "Kerberos",
        123 => "NTP",
        135 => "RPC",
        137..=139 => "NetBIOS",
        161 | 162 => "SNMP",
        389 => "LDAP",
        443 | 8443 => "HTTPS",
        445 => "File sharing",
        515 | 631 | 9100 => "Printing",
        548 => "AFP",
        554 => "RTSP",
        1400 => "Sonos",
        1883 | 8883 => "MQTT",
        1900 | 2869 => "UPnP",
        3074 => "Xbox Live",
        3389 => "Remote Desktop",
        3478 => "STUN",
        3702 | 5357 | 5358 => "WS-Discovery",
        5353 => "mDNS",
        5355 => "LLMNR",
        6466 | 6467 => "Android TV",
        7000 => "AirPlay",
        8008 | 8009 => "Chromecast",
        10001 => "Ubiquiti discovery",
        27031..=27037 => "Steam Remote Play",
        32400 => "Plex",
        51820 => "WireGuard",
        57621 => "Spotify Connect",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SONOS: [u8; 6] = [0x5c, 0xaa, 0xfd, 1, 2, 3];
    const PHONE: [u8; 6] = [0x3a, 0x11, 0x22, 1, 2, 3];

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn lan(entries: &[(&str, [u8; 6])]) -> Lan {
        let mut lan = Lan::default();
        let entries: Vec<Neighbor> = entries
            .iter()
            .map(|&(a, mac)| Neighbor { ip: ip(a), mac })
            .collect();
        lan.neighbors(0, &entries);
        lan
    }

    #[test]
    fn addresses_of_one_device_share_a_key_and_a_name() {
        let mut lan = lan(&[("fe80::19", SONOS), ("192.168.1.19", SONOS)]);
        lan.name(0, ip("fe80::19"), "Living Room", DeviceSource::MdnsInstance);
        let d = lan.device(ip("192.168.1.19"));
        assert_eq!(d, lan.device(ip("fe80::19")));
        assert_eq!(
            d,
            Device {
                key: "5c:aa:fd:01:02:03".into(),
                name: Some("Living Room".into()),
                maker: Some("Sonos".into()),
                addrs: vec!["192.168.1.19".into(), "fe80::19".into()],
            }
        );
    }

    #[test]
    fn a_better_source_wins_and_a_worse_one_does_not_replace_it() {
        let mut lan = lan(&[]);
        let a = ip("192.168.1.20");
        lan.name(0, a, "desktop-max", DeviceSource::Ptr);
        lan.name(1, a, "DESKTOP-MAX", DeviceSource::Netbios);
        lan.name(2, a, "desktop-max.lan", DeviceSource::Llmnr);
        assert_eq!(lan.device(a).name.as_deref(), Some("DESKTOP-MAX"));
    }

    #[test]
    fn hardware_addresses_given_as_names_are_ignored() {
        let mut lan = lan(&[("192.168.1.40", PHONE)]);
        let a = ip("192.168.1.40");
        lan.name(0, a, "3a:11:22:01:02:03", DeviceSource::Ptr);
        lan.name(0, a, "3A1122010203", DeviceSource::Ptr);
        assert_eq!(lan.device(a).name, None);
    }

    #[test]
    fn a_link_local_address_built_from_a_mac_joins_that_device() {
        let lan = lan(&[("192.168.1.40", PHONE)]);
        let d = lan.device(ip("fe80::3811:22ff:fe01:203"));
        assert_eq!(d.key, "3a:11:22:01:02:03");
        assert_eq!(d.addrs, ["192.168.1.40", "fe80::3811:22ff:fe01:203"]);
        assert_eq!(lan.device(ip("192.168.1.40")).key, d.key);
        assert_eq!(eui64(ip("fe80::1")), None);
        assert_eq!(eui64(ip("2001:db8::3811:22ff:fe01:203")), None);
    }

    #[test]
    fn a_public_ipv6_neighbour_is_on_the_lan() {
        let lan = lan(&[("2001:db8::9", SONOS)]);
        assert!(lan.is_neighbor(ip("2001:db8::9")));
        assert!(!lan.is_neighbor(ip("2001:db8::10")));
    }

    #[test]
    fn unnamed_devices_fall_back_to_their_maker() {
        let lan = lan(&[("192.168.1.19", SONOS)]);
        assert_eq!(
            lan.device(ip("192.168.1.19")).name.as_deref(),
            Some("Sonos device")
        );
    }

    #[test]
    fn private_addresses_say_so_and_name_nothing() {
        let lan = lan(&[("192.168.1.40", PHONE)]);
        let d = lan.device(ip("192.168.1.40"));
        assert_eq!((d.name, d.maker.as_deref()), (None, Some("private MAC")));
    }

    #[test]
    fn the_gateway_is_the_router() {
        let mut lan = lan(&[("192.168.1.1", SONOS)]);
        lan.gateways(&[ip("192.168.1.1")]);
        assert_eq!(
            lan.device(ip("192.168.1.1")).name.as_deref(),
            Some("Router")
        );
    }

    #[test]
    fn unknown_addresses_are_keyed_by_themselves() {
        let lan = lan(&[]);
        let d = lan.device(ip("224.0.0.251"));
        assert_eq!(
            d,
            Device {
                key: "224.0.0.251".into(),
                name: None,
                maker: None,
                addrs: vec!["224.0.0.251".into()],
            }
        );
    }

    #[test]
    fn stale_entries_are_forgotten() {
        let mut lan = lan(&[("192.168.1.19", SONOS)]);
        lan.name(0, ip("192.168.1.19"), "Living Room", DeviceSource::MdnsHost);
        lan.prune(TTL);
        assert_eq!(lan.device(ip("192.168.1.19")).key, "192.168.1.19");
        assert_eq!(lan.device(ip("192.168.1.19")).name, None);
    }

    #[test]
    fn well_known_ports_have_labels() {
        assert_eq!(port_label(53), Some("DNS"));
        assert_eq!(port_label(27036), Some("Steam Remote Play"));
        assert_eq!(port_label(50123), None);
    }
}
