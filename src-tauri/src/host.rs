use std::collections::HashMap;

use parcel_ipc::messages::{
    AppRate, DayUsage, HOST_ADDRS, HOST_PORTS, HostDetail, HostPort, HostRate, Request, Tick,
};
use serde::{Deserialize, Serialize};

use crate::history::day_span;
use crate::home::country_name;
use crate::live::{AppRow, Graph, Range, banded, color_of, exe_of, graph};

/// Days in the drawer's day strip, today included.
pub const DAYS: i64 = 30;
const DAY_MS: u64 = 86_400_000;
const MINUTE_MS: u64 = 60_000;
/// A host with traffic in this many of the newest live seconds counts as active.
const ACTIVE_SECS: u64 = 8;

/// What the drawer's totals and graph span: a Live / Map / Flow range, or History's days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Scope {
    Range {
        range: Range,
    },
    /// Local days, both included.
    Days {
        from: i64,
        to: i64,
    },
}

/// The R10 D1 host drawer (decided 2026-12-01).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostView {
    pub host: String,
    /// Palette index for the letter tile, like the host tables.
    pub color: Option<u8>,
    pub service: Option<String>,
    pub domain: Option<String>,
    pub country: Option<String>,
    /// `Netherlands` for `NL`.
    pub country_name: Option<String>,
    pub city: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub asn: Option<u32>,
    pub network: Option<String>,
    pub device: Option<String>,
    pub maker: Option<String>,
    pub port: Option<String>,
    /// Over the scope.
    pub down: u64,
    pub up: u64,
    pub packets: u64,
    pub today_down: u64,
    pub today_up: u64,
    pub all_down: u64,
    pub all_up: u64,
    pub first_day: Option<i64>,
    /// End of the last second (live) or minute (history) with traffic, ms since the epoch.
    pub last_seen: Option<u64>,
    /// Traffic in the newest few live seconds.
    pub active: bool,
    /// The scope's graph by app, as bytes per second.
    pub graph: Graph,
    /// Apps talking to the host over the scope, by download.
    pub apps: Vec<AppRow>,
    /// The last `DAYS` local days, oldest first, today last.
    pub days: Vec<DayBar>,
    pub today: i64,
    /// Newest first; a LAN device's own addresses lead.
    pub addrs: Vec<String>,
    pub addr_count: u64,
    /// Busiest first.
    pub ports: Vec<HostPort>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayBar {
    pub day: i64,
    pub down: u64,
    pub up: u64,
}

/// Where history is complete up to: the start of the minute 2 s ago, when the service has
/// written the minute before it.
#[must_use]
pub fn as_of(now: u64) -> u64 {
    now.saturating_sub(2000) / MINUTE_MS * MINUTE_MS
}

/// The history request for `scope`, the same for a whole minute so its answer can be kept.
#[must_use]
pub fn request(host: &str, scope: Scope, as_of: u64, today: i64) -> Request {
    let (from, to, step) = match scope {
        Scope::Range {
            range: Range::Minutes5,
        }
        | Scope::Days { .. } => (0, 0, 0),
        Scope::Range { range } => {
            let (step, slots) = range.bins();
            let start = as_of.saturating_sub(1) / step * step;
            (start.saturating_sub((slots as u64 - 1) * step), as_of, step)
        }
    };
    let days_from = match scope {
        Scope::Days { from, .. } => from.min(today - DAYS + 1),
        Scope::Range { .. } => today - DAYS + 1,
    };
    Request::HostDetail {
        host: host.to_owned(),
        from,
        to,
        step,
        days_from,
        days_to: today,
    }
}

/// What the drawer is built from.
pub struct Inputs<'a> {
    pub scope: Scope,
    pub stored: &'a HostDetail,
    /// History is complete up to here; newer live seconds are added on top.
    pub as_of: u64,
    /// Live ticks narrowed to this host (`Live::host_ticks`), oldest first.
    pub live: &'a [Tick],
    /// Live's app colours, so the drawer agrees with the app list.
    pub colors: &'a HashMap<String, Option<u8>>,
    pub now: u64,
    pub offset: i64,
    pub today: i64,
}

/// Builds the drawer for `host`.
#[must_use]
pub fn build(host: &str, i: &Inputs<'_>) -> HostView {
    let tail: Vec<&Tick> = i.live.iter().filter(|t| t.at > i.as_of).collect();
    let meta = i
        .live
        .iter()
        .rev()
        .find_map(|t| t.apps.iter().find_map(|a| a.hosts.first()))
        .or(i.stored.host.as_ref())
        .cloned()
        .unwrap_or_else(|| HostRate {
            host: host.to_owned(),
            ..HostRate::default()
        });

    let (start, step, secs, items) = slots(i);
    let item_refs: Vec<(usize, &Tick)> = items.iter().map(|(k, t)| (*k, t)).collect();
    let mut apps = app_rows(&item_refs, i.colors);
    apps.sort_by(|a, b| {
        b.down
            .cmp(&a.down)
            .then(b.up.cmp(&a.up))
            .then(a.name.cmp(&b.name))
    });
    let top = banded(&apps);
    let g = graph(start, step, &secs, &apps, &top, &item_refs);
    let packets = items
        .iter()
        .flat_map(|(_, t)| &t.apps)
        .map(|a| a.packets_down + a.packets_up)
        .sum();

    let tail_down: u64 = tail.iter().map(|t| t.down).sum();
    let tail_up: u64 = tail.iter().map(|t| t.up).sum();
    let mut days: Vec<DayBar> = (i.today - DAYS + 1..=i.today)
        .map(|day| DayBar {
            day,
            ..DayBar::default()
        })
        .collect();
    for d in &i.stored.days {
        if let Some(bar) = days.iter_mut().find(|b| b.day == d.day) {
            bar.down += d.apps.iter().map(|a| a.down).sum::<u64>();
            bar.up += d.apps.iter().map(|a| a.up).sum::<u64>();
        }
    }
    let today = days.last_mut().expect("DAYS > 0");
    today.down += tail_down;
    today.up += tail_up;

    let last_live = i
        .live
        .iter()
        .rev()
        .find(|t| t.down + t.up > 0)
        .map(|t| t.at);
    let newest = i.live.last().map_or(i.now, |t| t.at);
    let (addrs, addr_count) = addresses(&meta, i.stored, &tail);
    HostView {
        host: meta.host.clone(),
        color: meta.service.as_deref().and_then(color_of),
        service: meta.service,
        domain: meta.domain,
        country_name: meta.country.as_deref().map(|c| country_name(c).to_owned()),
        country: meta.country,
        city: meta.city,
        lat: meta.lat,
        lon: meta.lon,
        asn: meta.asn,
        network: meta.network,
        device: meta.device,
        maker: meta.maker,
        port: meta.port,
        down: apps.iter().map(|a| a.down).sum(),
        up: apps.iter().map(|a| a.up).sum(),
        packets,
        today_down: today.down,
        today_up: today.up,
        all_down: i.stored.all_down + tail_down,
        all_up: i.stored.all_up + tail_up,
        first_day: i.stored.first_day.or_else(|| last_live.map(|_| i.today)),
        last_seen: last_live.or(i.stored.last_seen),
        active: last_live.is_some_and(|at| newest.saturating_sub(at) < ACTIVE_SECS * 1000),
        graph: g,
        apps,
        days,
        today: i.today,
        addrs,
        addr_count,
        ports: ports(i.stored, &tail),
    }
}

/// The scope's first slot, slot length, seconds per slot and (slot, tick) items.
fn slots(i: &Inputs<'_>) -> (u64, u64, Vec<u64>, Vec<(usize, Tick)>) {
    let newest = i.live.last().map_or(i.now, |t| t.at);
    match i.scope {
        Scope::Range {
            range: Range::Minutes5,
        } => {
            let (step, slots) = Range::Minutes5.bins();
            let start = newest.saturating_sub((slots as u64 - 1) * step);
            let items = i
                .live
                .iter()
                .filter_map(|t| Some((slot(t.at, start, step, slots)?, t.clone())))
                .collect();
            (start, step, vec![1; slots], items)
        }
        Scope::Range { range } => {
            let (step, slots) = range.bins();
            // A tick stamped at a bin's start covers the second before it.
            let bin = |at: u64| at.saturating_sub(1) / step * step;
            let span = (slots as u64 - 1) * step;
            let start = bin(newest).saturating_sub(span);
            let mut items: Vec<(usize, Tick)> = i
                .stored
                .bins
                .iter()
                .filter_map(|b| Some((slot(b.at, start, step, slots)?, b.clone())))
                .collect();
            items.extend(
                i.live
                    .iter()
                    .filter(|t| t.at > i.as_of)
                    .filter_map(|t| Some((slot(bin(t.at), start, step, slots)?, t.clone()))),
            );
            let mut secs = vec![step / 1000; slots];
            secs[slots - 1] = newest
                .saturating_sub(start + span)
                .div_ceil(1000)
                .clamp(1, step / 1000);
            (start, step, secs, items)
        }
        Scope::Days { from, to } => {
            let to = to.max(from);
            let slots = usize::try_from(to - from + 1).unwrap_or(1);
            let mut items: Vec<(usize, Tick)> = i
                .stored
                .days
                .iter()
                .filter(|d| (from..=to).contains(&d.day))
                .map(|d| {
                    let s = usize::try_from(d.day - from).expect("day in range");
                    (s, day_tick(d))
                })
                .collect();
            if (from..=to).contains(&i.today) {
                let s = usize::try_from(i.today - from).expect("today in range");
                items.extend(
                    i.live
                        .iter()
                        .filter(|t| t.at > i.as_of)
                        .map(|t| (s, t.clone())),
                );
            }
            let mut secs = vec![DAY_MS / 1000; slots];
            if (from..=to).contains(&i.today) {
                let (midnight, _) = day_span(i.today, i.today, i.offset);
                let s = usize::try_from(i.today - from).expect("today in range");
                secs[s] = i.now.saturating_sub(midnight).div_ceil(1000).max(1);
            }
            (day_span(from, from, i.offset).0, DAY_MS, secs, items)
        }
    }
}

fn day_tick(d: &DayUsage) -> Tick {
    Tick {
        down: d.apps.iter().map(|a| a.down).sum(),
        up: d.apps.iter().map(|a| a.up).sum(),
        apps: d.apps.clone(),
        ..Tick::default()
    }
}

fn slot(at: u64, start: u64, step: u64, slots: usize) -> Option<usize> {
    at.checked_sub(start)
        .and_then(|d| usize::try_from(d / step).ok())
        .filter(|&k| k < slots)
}

/// Per-app totals over `items`, with Live's colours where Live shows the app.
fn app_rows(items: &[(usize, &Tick)], colors: &HashMap<String, Option<u8>>) -> Vec<AppRow> {
    let mut rows: HashMap<&str, AppRow> = HashMap::new();
    for (_, t) in items {
        for a in &t.apps {
            let row = rows.entry(&a.path).or_insert_with(|| AppRow {
                path: a.path.clone(),
                exe: exe_of(&a.path),
                color: colors
                    .get(&a.path)
                    .copied()
                    .unwrap_or_else(|| color_of(&a.path)),
                ..AppRow::default()
            });
            row.name.clone_from(&a.name);
            row.down += a.down;
            row.up += a.up;
        }
    }
    rows.into_values().collect()
}

/// A LAN device's own addresses, then live and recorded ones, newest first; and how many in all.
fn addresses(meta: &HostRate, stored: &HostDetail, tail: &[&Tick]) -> (Vec<String>, u64) {
    let mut list: Vec<String> = meta.addrs.clone();
    let mut fresh = 0;
    for t in tail.iter().rev() {
        for e in &t.ends {
            if !list.contains(&e.ip) {
                if !stored.addrs.iter().any(|a| a.ip == e.ip) {
                    fresh += 1;
                }
                list.push(e.ip.clone());
            }
        }
    }
    for a in &stored.addrs {
        if !list.contains(&a.ip) {
            list.push(a.ip.clone());
        }
    }
    let count = (stored.addr_count + fresh).max(list.len() as u64);
    list.truncate(HOST_ADDRS);
    (list, count)
}

/// Recorded ports plus the live seconds since, busiest first.
fn ports(stored: &HostDetail, tail: &[&Tick]) -> Vec<HostPort> {
    let mut list = stored.ports.clone();
    for e in tail.iter().flat_map(|t| &t.ends) {
        match list
            .iter_mut()
            .find(|p| p.proto == e.proto && p.port == e.port)
        {
            Some(p) => {
                p.down += e.down;
                p.up += e.up;
            }
            None => list.push(HostPort {
                proto: e.proto.clone(),
                port: e.port,
                down: e.down,
                up: e.up,
            }),
        }
    }
    list.sort_by(|a, b| {
        (b.down + b.up)
            .cmp(&(a.down + a.up))
            .then(a.port.cmp(&b.port))
    });
    list.truncate(HOST_PORTS);
    list
}

/// `ticks` narrowed to `host`: each app keeps only its row for the host (as its one host), the
/// tick's totals become the host's, and only the host's ends stay.
#[must_use]
pub fn narrow<'a>(ticks: impl IntoIterator<Item = &'a Tick>, host: &str) -> Vec<Tick> {
    ticks
        .into_iter()
        .map(|t| {
            let apps: Vec<AppRate> = t
                .apps
                .iter()
                .filter_map(|a| {
                    let h = a.hosts.iter().find(|h| h.host == host)?;
                    Some(AppRate {
                        path: a.path.clone(),
                        name: a.name.clone(),
                        down: h.down,
                        up: h.up,
                        packets_down: h.packets_down,
                        packets_up: h.packets_up,
                        hosts: vec![h.clone()],
                    })
                })
                .collect();
            Tick {
                at: t.at,
                down: apps.iter().map(|a| a.down).sum(),
                up: apps.iter().map(|a| a.up).sum(),
                apps,
                ends: t.ends.iter().filter(|e| e.host == host).cloned().collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use parcel_ipc::messages::{HostAddr, HostEnd};

    use super::*;
    use crate::history::day_of;

    /// 2026-11-23 13:20 UTC, on a minute boundary.
    const T: u64 = 1_795_440_000_000;

    fn rate(host: &str, down: u64) -> HostRate {
        HostRate {
            host: host.into(),
            service: Some(host.to_uppercase()),
            down,
            up: down / 10,
            packets_down: 1,
            ..HostRate::default()
        }
    }

    fn app(path: &str, hosts: Vec<HostRate>) -> AppRate {
        AppRate {
            path: path.into(),
            name: path.trim_start_matches(r"C:\").into(),
            hosts,
            ..AppRate::default()
        }
    }

    fn end(ip: &str, port: u16, down: u64) -> HostEnd {
        HostEnd {
            host: "x.com".into(),
            ip: ip.into(),
            proto: "udp".into(),
            port,
            down,
            up: 0,
        }
    }

    fn tick(at: u64, apps: Vec<AppRate>, ends: Vec<HostEnd>) -> Tick {
        Tick {
            at,
            apps,
            ends,
            ..Tick::default()
        }
    }

    fn inputs<'a>(
        scope: Scope,
        stored: &'a HostDetail,
        live: &'a [Tick],
        colors: &'a HashMap<String, Option<u8>>,
    ) -> Inputs<'a> {
        let now = live.last().map_or(T, |t| t.at);
        Inputs {
            scope,
            stored,
            as_of: as_of(now),
            live,
            colors,
            now,
            offset: 0,
            today: day_of(now, 0),
        }
    }

    #[test]
    fn narrowing_keeps_only_the_hosts_rows_and_ends() {
        let t = tick(
            T,
            vec![
                app(r"C:\a.exe", vec![rate("x.com", 100), rate("y.com", 7)]),
                app(r"C:\b.exe", vec![rate("y.com", 5)]),
            ],
            vec![
                end("192.0.2.1", 443, 100),
                HostEnd {
                    host: "y.com".into(),
                    ..end("192.0.2.2", 443, 12)
                },
            ],
        );
        let n = narrow([&t], "x.com");
        assert_eq!((n[0].down, n[0].up), (100, 10));
        assert_eq!(n[0].apps.len(), 1);
        assert_eq!(n[0].apps[0].hosts[0].host, "x.com");
        assert_eq!(n[0].ends.len(), 1);
    }

    #[test]
    fn five_minutes_draw_live_seconds_by_app_in_lives_colours() {
        let ticks: Vec<Tick> = (1..=3)
            .map(|s| {
                tick(
                    T + s * 1000,
                    vec![
                        app(r"C:\a.exe", vec![rate("x.com", 100)]),
                        app(r"C:\b.exe", vec![rate("x.com", 10)]),
                    ],
                    vec![end("192.0.2.1", 443, 110)],
                )
            })
            .collect();
        let live = narrow(&ticks, "x.com");
        let colors = HashMap::from([(r"C:\a.exe".to_owned(), Some(7))]);
        let stored = HostDetail {
            all_down: 5000,
            first_day: Some(day_of(T, 0) - 3),
            ..HostDetail::default()
        };
        let v = build(
            "x.com",
            &inputs(
                Scope::Range {
                    range: Range::Minutes5,
                },
                &stored,
                &live,
                &colors,
            ),
        );
        assert_eq!(v.service.as_deref(), Some("X.COM"));
        assert_eq!((v.down, v.up, v.packets), (330, 33, 6));
        let apps: Vec<_> = v
            .apps
            .iter()
            .map(|a| (a.exe.as_str(), a.down, a.color))
            .collect();
        assert_eq!(
            apps,
            [
                ("a.exe", 300, Some(7)),
                ("b.exe", 30, color_of(r"C:\b.exe"))
            ]
        );
        assert_eq!(v.graph.down.len(), 300);
        assert_eq!(v.graph.down[299], 110);
        assert_eq!(v.graph.bands[0].color, Some(7));
        assert!(v.active);
        assert_eq!(v.last_seen, Some(T + 3000));
        assert_eq!(
            v.all_down,
            5000 + 330,
            "live seconds after the last minute add on"
        );
        assert_eq!(v.days.len(), DAYS as usize);
        assert_eq!(v.days.last().map(|d| (d.day, d.down)), Some((v.today, 330)));
        assert_eq!(v.addrs, ["192.0.2.1"]);
        assert_eq!(v.ports[0].down, 330);
    }

    #[test]
    fn an_hour_joins_history_bins_with_seconds_since() {
        let now = T + 30_000;
        let live = narrow(
            &[
                tick(
                    T - 1000,
                    vec![app(r"C:\a.exe", vec![rate("x.com", 999)])],
                    vec![],
                ),
                tick(
                    now,
                    vec![app(r"C:\a.exe", vec![rate("x.com", 600)])],
                    vec![],
                ),
            ],
            "x.com",
        );
        let stored = HostDetail {
            bins: vec![Tick {
                at: T - MINUTE_MS,
                down: 6000,
                apps: vec![AppRate {
                    path: r"C:\a.exe".into(),
                    name: "a".into(),
                    down: 6000,
                    ..AppRate::default()
                }],
                ..Tick::default()
            }],
            ..HostDetail::default()
        };
        let colors = HashMap::new();
        let v = build(
            "x.com",
            &inputs(Scope::Range { range: Range::Hour }, &stored, &live, &colors),
        );
        assert_eq!(v.graph.down.len(), 60);
        assert_eq!(v.graph.down[58], 100, "history's minute as a rate");
        assert_eq!(v.graph.down[59], 20, "the open minute over its 30 s");
        assert_eq!(v.down, 6600, "the tick before as_of is history's");
    }

    #[test]
    fn history_days_draw_a_bar_per_day() {
        let today = day_of(T, 0);
        let day = |day, down| DayUsage {
            day,
            apps: vec![AppRate {
                path: r"C:\a.exe".into(),
                name: "a".into(),
                down,
                ..AppRate::default()
            }],
        };
        let stored = HostDetail {
            days: vec![day(today - 40, 7), day(today - 2, 864_000), day(today, 50)],
            ..HostDetail::default()
        };
        let colors = HashMap::new();
        let live = narrow(&[tick(T, vec![], vec![])], "x.com");
        let v = build(
            "x.com",
            &inputs(
                Scope::Days {
                    from: today - 2,
                    to: today,
                },
                &stored,
                &live,
                &colors,
            ),
        );
        assert_eq!(v.graph.step, DAY_MS);
        assert_eq!(v.graph.down[..2], [10, 0]);
        assert_eq!(v.down, 864_050, "days in the span only");
        assert_eq!(
            v.days.iter().map(|d| d.down).sum::<u64>(),
            864_050,
            "the strip skips days older than 30"
        );
    }

    #[test]
    fn a_devices_own_addresses_lead_and_nothing_repeats() {
        let stored = HostDetail {
            addrs: vec![
                HostAddr {
                    ip: "192.168.1.1".into(),
                    last: T,
                },
                HostAddr {
                    ip: "192.168.1.9".into(),
                    last: T - 5,
                },
            ],
            addr_count: 2,
            ports: vec![HostPort {
                proto: "udp".into(),
                port: 53,
                down: 10,
                up: 10,
            }],
            ..HostDetail::default()
        };
        let lan = HostRate {
            addrs: vec!["192.168.1.1".into(), "fe80::1".into()],
            ..rate("x.com", 1)
        };
        let live = narrow(
            &[tick(
                T + 5000,
                vec![app(r"C:\a.exe", vec![lan])],
                vec![end("192.168.1.1", 53, 30), end("192.168.1.7", 80, 1)],
            )],
            "x.com",
        );
        let colors = HashMap::new();
        let v = build(
            "x.com",
            &inputs(
                Scope::Range {
                    range: Range::Minutes5,
                },
                &stored,
                &live,
                &colors,
            ),
        );
        assert_eq!(
            v.addrs,
            ["192.168.1.1", "fe80::1", "192.168.1.7", "192.168.1.9"]
        );
        assert_eq!(v.addr_count, 4);
        let ports: Vec<_> = v.ports.iter().map(|p| (p.port, p.down)).collect();
        assert_eq!(ports, [(53, 40), (80, 1)]);
    }

    #[test]
    fn the_request_holds_for_its_minute() {
        let today = day_of(T, 0);
        let scope = Scope::Range { range: Range::Day };
        let a = request("x.com", scope, as_of(T + 3000), today);
        assert_eq!(a, request("x.com", scope, as_of(T + 59_000), today));
        assert_ne!(a, request("x.com", scope, as_of(T + 62_500), today));
        let Request::HostDetail {
            days_from, days_to, ..
        } = request(
            "x.com",
            Scope::Days {
                from: today - 90,
                to: today - 60,
            },
            as_of(T),
            today,
        )
        else {
            panic!("not a host request");
        };
        assert_eq!((days_from, days_to), (today - 90, today));
    }
}
