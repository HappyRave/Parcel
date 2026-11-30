use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use simple_dns::rdata::RData;
use simple_dns::{Name, Packet, PacketFlag, ResourceRecord};

use crate::event::{DeviceSource, Event, Millis};

pub const MDNS_PORT: u16 = 5353;
pub const LLMNR_PORT: u16 = 5355;
pub const NETBIOS_PORT: u16 = 137;

/// Device names from a LAN name-service packet a device sent from `port`.
pub fn names(at: Millis, port: u16, payload: &[u8], emit: &mut impl FnMut(Event)) {
    let mut name = |ip: IpAddr, name: String, source| {
        emit(Event::DeviceName {
            at,
            ip: ip.to_canonical(),
            name,
            source,
        });
    };
    match port {
        MDNS_PORT => mdns(payload, &mut name),
        LLMNR_PORT => llmnr(payload, &mut name),
        NETBIOS_PORT => netbios(payload, &mut name),
        _ => {}
    }
}

fn address(record: &ResourceRecord) -> Option<IpAddr> {
    match &record.rdata {
        RData::A(a) => Some(IpAddr::V4(Ipv4Addr::from(a.address))),
        RData::AAAA(a) => Some(IpAddr::V6(Ipv6Addr::from(a.address))),
        _ => None,
    }
}

fn first_label(name: &Name) -> Option<String> {
    let label = name.get_labels().first()?.to_string();
    Some(label.replace(r"\.", ".").replace(r"\\", r"\"))
}

/// A name worth showing: AirPlay's `5CAAFD0A1B2C@Living Room` becomes `Living Room`; serial
/// numbers, UUIDs and hardware addresses (routers name unnamed DHCP leases after them) are
/// dropped.
#[must_use]
pub fn readable(name: &str) -> Option<String> {
    let name = name.rsplit_once('@').map_or(name, |(_, n)| n).trim();
    let hexish = name
        .chars()
        .all(|c| c.is_ascii_hexdigit() || matches!(c, '-' | '_' | ':'));
    (!name.is_empty() && !(hexish && name.len() >= 8)).then(|| name.to_owned())
}

/// mDNS responses: host names from address records, and service instance names (or a TXT
/// `fn=` friendly name, as Chromecasts send) for the hosts their SRV records point at.
fn mdns(payload: &[u8], name: &mut impl FnMut(IpAddr, String, DeviceSource)) {
    let Ok(packet) = Packet::parse(payload) else {
        return;
    };
    if !packet.has_flags(PacketFlag::RESPONSE) {
        return;
    }
    let records: Vec<&ResourceRecord> = packet
        .answers
        .iter()
        .chain(&packet.additional_records)
        .collect();
    let mut hosts: HashMap<String, Vec<IpAddr>> = HashMap::new();
    for r in &records {
        if let Some(ip) = address(r) {
            hosts
                .entry(r.name.to_string().to_ascii_lowercase())
                .or_default()
                .push(ip);
            if let Some(host) = first_label(&r.name).as_deref().and_then(readable) {
                name(ip, host, DeviceSource::MdnsHost);
            }
        }
    }
    let friendly: HashMap<String, String> = records
        .iter()
        .filter_map(|r| match &r.rdata {
            RData::TXT(txt) => {
                let fname = txt.attributes().remove("fn")??;
                Some((r.name.to_string().to_ascii_lowercase(), fname))
            }
            _ => None,
        })
        .collect();
    for r in &records {
        let RData::SRV(srv) = &r.rdata else {
            continue;
        };
        let Some(ips) = hosts.get(&srv.target.to_string().to_ascii_lowercase()) else {
            continue;
        };
        let instance = friendly
            .get(&r.name.to_string().to_ascii_lowercase())
            .cloned()
            .or_else(|| first_label(&r.name));
        if let Some(instance) = instance.as_deref().and_then(readable) {
            for &ip in ips {
                name(ip, instance.clone(), DeviceSource::MdnsInstance);
            }
        }
    }
}

/// LLMNR replies: the asked name for every address answered.
fn llmnr(payload: &[u8], name: &mut impl FnMut(IpAddr, String, DeviceSource)) {
    let Ok(packet) = Packet::parse(payload) else {
        return;
    };
    if !packet.has_flags(PacketFlag::RESPONSE) {
        return;
    }
    for r in &packet.answers {
        if let (Some(ip), Some(host)) = (address(r), first_label(&r.name)) {
            name(ip, host, DeviceSource::Llmnr);
        }
    }
}

/// NetBIOS name service: positive answers and name registrations carry a unique name with the
/// IPv4 address that holds it. Group names (`WORKGROUP`) are skipped.
fn netbios(p: &[u8], name: &mut impl FnMut(IpAddr, String, DeviceSource)) {
    const NB: u16 = 0x20;
    let be = |at: usize| Some(u16::from_be_bytes([*p.get(at)?, *p.get(at + 1)?]));
    let Some([questions, answers, authority, additional]) =
        (|| Some([be(4)?, be(6)?, be(8)?, be(10)?]))()
    else {
        return;
    };
    let mut at = 12;
    for _ in 0..questions {
        let Some(end) = skip_name(p, at) else {
            return;
        };
        at = end + 4;
    }
    for _ in 0..u32::from(answers) + u32::from(authority) + u32::from(additional) {
        let Some(end) = skip_name(p, at) else {
            return;
        };
        let (Some(kind), Some(len)) = (be(end), be(end + 8)) else {
            return;
        };
        let data = end + 10;
        let next = data + usize::from(len);
        if kind == NB
            && let Some((host, suffix)) = netbios_name(p, at)
            && matches!(suffix, 0x00 | 0x20)
            && let Some(rdata) = p.get(data..next)
        {
            for &[flags, _, a, b, c, d] in rdata.as_chunks::<6>().0 {
                let group = flags & 0x80 != 0;
                let ip = Ipv4Addr::new(a, b, c, d);
                if !group && !ip.is_unspecified() {
                    name(IpAddr::V4(ip), host.clone(), DeviceSource::Netbios);
                }
            }
        }
        at = next;
    }
}

/// The end of the (possibly compressed) name starting at `at`.
fn skip_name(p: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let len = *p.get(at)?;
        if len & 0xC0 == 0xC0 {
            return Some(at + 2);
        }
        if len == 0 {
            return Some(at + 1);
        }
        at += 1 + usize::from(len);
    }
}

/// A NetBIOS name at `at` (following one compression pointer): its 15 characters, trimmed,
/// and its suffix byte.
fn netbios_name(p: &[u8], at: usize) -> Option<(String, u8)> {
    let mut at = at;
    if p.get(at)? & 0xC0 == 0xC0 {
        at = usize::from(u16::from_be_bytes([*p.get(at)? & 0x3F, *p.get(at + 1)?]));
    }
    let encoded = p.get(at + 1..at + 33).filter(|_| p.get(at) == Some(&32))?;
    let mut raw = [0u8; 16];
    for (i, &[hi, lo]) in encoded.as_chunks::<2>().0.iter().enumerate() {
        let half = |c: u8| c.checked_sub(b'A').filter(|v| *v < 16);
        raw[i] = half(hi)? << 4 | half(lo)?;
    }
    let host = String::from_utf8_lossy(&raw[..15]).trim().to_owned();
    (!host.is_empty() && !host.starts_with("__")).then_some((host, raw[15]))
}

#[cfg(test)]
mod tests {
    use simple_dns::rdata::{A, AAAA, SRV, TXT};
    use simple_dns::{CLASS, Question, TYPE};

    use super::*;

    fn collect(port: u16, payload: &[u8]) -> Vec<(IpAddr, String, DeviceSource)> {
        let mut out = Vec::new();
        names(0, port, payload, &mut |e| {
            if let Event::DeviceName {
                ip, name, source, ..
            } = e
            {
                out.push((ip, name, source));
            }
        });
        out
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn rr<'a>(name: &'a str, rdata: RData<'a>) -> ResourceRecord<'a> {
        ResourceRecord::new(Name::new_unchecked(name), CLASS::IN, 120, rdata)
    }

    #[test]
    fn mdns_names_hosts_and_their_service_instances() {
        let mut p = Packet::new_reply(0);
        p.answers.push(rr(
            "Living Room._spotify-connect._tcp.local",
            RData::SRV(SRV {
                priority: 0,
                weight: 0,
                port: 1400,
                target: Name::new_unchecked("Sonos-5CAAFD0A1B2C.local"),
            }),
        ));
        p.additional_records.push(rr(
            "Sonos-5CAAFD0A1B2C.local",
            RData::A(A {
                address: u32::from_be_bytes([192, 168, 1, 19]),
            }),
        ));
        p.additional_records.push(rr(
            "Sonos-5CAAFD0A1B2C.local",
            RData::AAAA(AAAA {
                address: 0xfe80_0000_0000_0000_0000_0000_0000_0019,
            }),
        ));
        let got = collect(MDNS_PORT, &p.build_bytes_vec().unwrap());
        assert_eq!(
            got,
            vec![
                (
                    ip("192.168.1.19"),
                    "Sonos-5CAAFD0A1B2C".into(),
                    DeviceSource::MdnsHost
                ),
                (
                    ip("fe80::19"),
                    "Sonos-5CAAFD0A1B2C".into(),
                    DeviceSource::MdnsHost
                ),
                (
                    ip("192.168.1.19"),
                    "Living Room".into(),
                    DeviceSource::MdnsInstance
                ),
                (
                    ip("fe80::19"),
                    "Living Room".into(),
                    DeviceSource::MdnsInstance
                ),
            ]
        );
    }

    #[test]
    fn mdns_prefers_a_txt_friendly_name_and_drops_serials() {
        let mut p = Packet::new_reply(0);
        let instance = "Chromecast-0a1b2c3d4e5f60718293a4b5c6d7e8f9._googlecast._tcp.local";
        p.answers.push(rr(
            instance,
            RData::SRV(SRV {
                priority: 0,
                weight: 0,
                port: 8009,
                target: Name::new_unchecked("0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9.local"),
            }),
        ));
        p.answers.push(rr(
            instance,
            RData::TXT(TXT::new().with_string("fn=Kitchen TV").unwrap()),
        ));
        p.additional_records.push(rr(
            "0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9.local",
            RData::A(A {
                address: u32::from_be_bytes([192, 168, 1, 30]),
            }),
        ));
        let got = collect(MDNS_PORT, &p.build_bytes_vec().unwrap());
        assert_eq!(
            got,
            vec![(
                ip("192.168.1.30"),
                "Kitchen TV".into(),
                DeviceSource::MdnsInstance
            )]
        );
    }

    #[test]
    fn mdns_queries_name_nothing() {
        let mut p = Packet::new_query(0);
        p.questions.push(Question::new(
            Name::new_unchecked("_googlecast._tcp.local"),
            TYPE::PTR.into(),
            CLASS::IN.into(),
            false,
        ));
        assert!(collect(MDNS_PORT, &p.build_bytes_vec().unwrap()).is_empty());
    }

    #[test]
    fn airplay_instances_keep_the_part_after_the_at() {
        assert_eq!(
            readable("5CAAFD0A1B2C@Living Room").as_deref(),
            Some("Living Room")
        );
        assert_eq!(readable("0a1b2c3d4e5f"), None);
        assert_eq!(readable("C42996C6BB83"), None);
        assert_eq!(readable("62:0e:8c:ee:a4:ae"), None);
        assert_eq!(readable("cafe").as_deref(), Some("cafe"));
    }

    #[test]
    fn llmnr_replies_name_their_answers() {
        let mut p = Packet::new_reply(7);
        p.answers.push(rr(
            "desktop-max",
            RData::A(A {
                address: u32::from_be_bytes([192, 168, 1, 20]),
            }),
        ));
        assert_eq!(
            collect(LLMNR_PORT, &p.build_bytes_vec().unwrap()),
            vec![(
                ip("192.168.1.20"),
                "desktop-max".into(),
                DeviceSource::Llmnr
            )]
        );
    }

    fn nb_name(name: &str, suffix: u8) -> Vec<u8> {
        let mut raw = [b' '; 16];
        raw[..name.len()].copy_from_slice(name.as_bytes());
        raw[15] = suffix;
        let mut out = vec![32];
        for b in raw {
            out.extend([b'A' + (b >> 4), b'A' + (b & 0x0F)]);
        }
        out.push(0);
        out
    }

    /// A registration: one question, then an additional record pointing back at its name.
    fn registration(name: &str, suffix: u8, flags: u8, ip: [u8; 4]) -> Vec<u8> {
        let mut p = vec![0x12, 0x34, 0x29, 0x10, 0, 1, 0, 0, 0, 0, 0, 1];
        p.extend(nb_name(name, suffix));
        p.extend([0, 0x20, 0, 1]);
        p.extend([0xC0, 0x0C, 0, 0x20, 0, 1, 0, 0, 0x0B, 0xB8, 0, 6, flags, 0]);
        p.extend(ip);
        p
    }

    #[test]
    fn netbios_registrations_name_unique_holders() {
        assert_eq!(
            collect(
                NETBIOS_PORT,
                &registration("DESKTOP-MAX", 0x00, 0, [192, 168, 1, 20])
            ),
            vec![(
                ip("192.168.1.20"),
                "DESKTOP-MAX".into(),
                DeviceSource::Netbios
            )]
        );
    }

    #[test]
    fn netbios_group_names_and_odd_suffixes_are_skipped() {
        assert!(
            collect(
                NETBIOS_PORT,
                &registration("WORKGROUP", 0x00, 0x80, [192, 168, 1, 20])
            )
            .is_empty()
        );
        assert!(
            collect(
                NETBIOS_PORT,
                &registration("DESKTOP-MAX", 0x1D, 0, [192, 168, 1, 20])
            )
            .is_empty()
        );
    }

    #[test]
    fn truncated_netbios_packets_are_ignored() {
        let p = registration("DESKTOP-MAX", 0x00, 0, [192, 168, 1, 20]);
        for len in 0..p.len() {
            let _ = collect(NETBIOS_PORT, &p[..len]);
        }
    }
}
