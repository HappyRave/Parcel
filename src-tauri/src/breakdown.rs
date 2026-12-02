use std::collections::{HashMap, HashSet};

use parcel_ipc::messages::{AppRate, HostRate, Tick};
use serde::{Deserialize, Serialize};

use crate::live::{color_of, exe_of};

/// Seconds behind each row's trace; an app or host with traffic in them gets a row.
const RECENT: usize = 60;
/// How much earlier history the "new host" hint needs before it means anything (ms).
const NEW_NEEDS: u64 = 10 * 60_000;
/// "Many small packets": at least this many packets in the second...
const BUSY_PACKETS: u64 = 400;
/// ...averaging under this many bytes.
const SMALL_PACKET: u64 = 100;

/// The KPI that was clicked: it sets the sort (R13 K3, decided 2026-12-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum By {
    Down,
    Up,
    TodayDown,
    TodayUp,
    Packets,
    Hosts,
}

impl By {
    fn today(self) -> bool {
        matches!(self, Self::TodayDown | Self::TodayUp)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    Apps,
    Hosts,
}

/// The breakdown table at the newest second.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakdownView {
    /// The snapshot second, ms since the epoch; 0 before the first tick.
    pub at: u64,
    pub by: By,
    pub group: Group,
    pub rows: Vec<Row>,
}

/// An app (its hosts as `children`) or a host.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// The app's path, or the hostname.
    pub key: String,
    /// The app's name; empty for hosts.
    pub name: String,
    pub exe: String,
    pub color: Option<u8>,
    /// Hosts: as in `HostRate`, for the tile and the two lines.
    pub service: Option<String>,
    pub device: Option<String>,
    pub maker: Option<String>,
    pub port: Option<String>,
    pub addrs: Vec<String>,
    pub country: Option<String>,
    /// Bytes and packets in the snapshot second; packets `None` without Npcap.
    pub down: u64,
    pub up: u64,
    pub packets: Option<u64>,
    /// Bytes per packet in the snapshot second.
    pub avg_packet: Option<u64>,
    pub small_packets: bool,
    /// Apps: hosts in the snapshot second; hosts: apps talking to it.
    pub count: usize,
    /// Apps: hosts first seen in the last minute; hosts: 1 when the host itself is.
    pub new_count: usize,
    pub today_down: u64,
    pub today_up: u64,
    /// Bytes both ways per second over the last minute, oldest first.
    pub spark: Vec<u64>,
    pub children: Vec<Row>,
}

pub struct Inputs<'a> {
    /// Held ticks, oldest first.
    pub ticks: &'a [&'a Tick],
    /// Today's usage per app and host, live seconds included.
    pub today: &'a [AppRate],
    /// Live's app colours (K2 spread); other apps take their hashed colour.
    pub colors: &'a HashMap<String, Option<u8>>,
    pub npcap: bool,
}

#[must_use]
pub fn build(i: &Inputs, by: By, group: Group) -> BreakdownView {
    let Some(last) = i.ticks.last() else {
        return BreakdownView {
            at: 0,
            by,
            group,
            rows: Vec::new(),
        };
    };
    let recent_ms = RECENT as u64 * 1000;
    let (earlier, recent) = i
        .ticks
        .split_at(i.ticks.partition_point(|t| last.at - t.at >= recent_ms));
    let judged = earlier
        .first()
        .is_some_and(|t| t.at + NEW_NEEDS <= last.at.saturating_sub(recent_ms));
    let cell = |t: &Tick| {
        let ago = usize::try_from((last.at - t.at) / 1000).unwrap_or(usize::MAX);
        (ago < RECENT).then(|| RECENT - 1 - ago)
    };
    let mut rows = match group {
        Group::Apps => app_rows(i, by, last, recent, earlier, judged, cell),
        Group::Hosts => host_rows(i, by, last, recent, earlier, judged, cell),
    };
    for r in &mut rows {
        finish(r, i.npcap);
    }
    sort(&mut rows, by);
    BreakdownView {
        at: last.at,
        by,
        group,
        rows,
    }
}

fn app_rows(
    i: &Inputs,
    by: By,
    last: &Tick,
    recent: &[&Tick],
    earlier: &[&Tick],
    judged: bool,
    cell: impl Fn(&Tick) -> Option<usize>,
) -> Vec<Row> {
    let mut rows: HashMap<&str, Row> = HashMap::new();
    let mut kids: HashMap<&str, HashMap<&str, Row>> = HashMap::new();
    for &t in recent {
        let c = cell(t);
        for a in &t.apps {
            let row = rows.entry(&a.path).or_insert_with(|| app_row(a, i.colors));
            row.name.clone_from(&a.name);
            add_spark(row, c, a.down + a.up);
            let kids = kids.entry(&a.path).or_default();
            for h in &a.hosts {
                let kid = kids.entry(&h.host).or_insert_with(|| host_row(h));
                set_meta(kid, h);
                add_spark(kid, c, h.down + h.up);
            }
        }
    }
    for a in &last.apps {
        let row = rows.entry(&a.path).or_insert_with(|| app_row(a, i.colors));
        row.down = a.down;
        row.up = a.up;
        row.packets = Some(a.packets_down + a.packets_up);
        row.count = a.hosts.len();
        let kids = kids.entry(&a.path).or_default();
        for h in &a.hosts {
            let kid = kids.entry(&h.host).or_insert_with(|| host_row(h));
            kid.down = h.down;
            kid.up = h.up;
            kid.packets = Some(h.packets_down + h.packets_up);
        }
    }
    if judged {
        let before: HashSet<(&str, &str)> = earlier
            .iter()
            .flat_map(|t| &t.apps)
            .flat_map(|a| a.hosts.iter().map(|h| (a.path.as_str(), h.host.as_str())))
            .collect();
        for (path, hosts) in &mut kids {
            for (host, kid) in hosts.iter_mut() {
                if !before.contains(&(*path, *host)) {
                    kid.new_count = 1;
                }
            }
        }
    }
    for a in i.today {
        if !by.today() && !rows.contains_key(a.path.as_str()) {
            continue;
        }
        let row = rows.entry(&a.path).or_insert_with(|| app_row(a, i.colors));
        row.today_down = a.down;
        row.today_up = a.up;
        let kids = kids.entry(&a.path).or_default();
        for h in &a.hosts {
            if !by.today() && !kids.contains_key(h.host.as_str()) {
                continue;
            }
            let kid = kids.entry(&h.host).or_insert_with(|| host_row(h));
            kid.today_down = h.down;
            kid.today_up = h.up;
        }
    }
    rows.into_iter()
        .map(|(path, mut row)| {
            let mut children: Vec<Row> = kids
                .remove(path)
                .unwrap_or_default()
                .into_values()
                .collect();
            for k in &mut children {
                finish(k, i.npcap);
            }
            sort(&mut children, by);
            row.new_count = children.iter().map(|k| k.new_count).sum();
            row.children = children;
            row
        })
        .collect()
}

fn host_rows(
    i: &Inputs,
    by: By,
    last: &Tick,
    recent: &[&Tick],
    earlier: &[&Tick],
    judged: bool,
    cell: impl Fn(&Tick) -> Option<usize>,
) -> Vec<Row> {
    let mut rows: HashMap<&str, Row> = HashMap::new();
    for &t in recent {
        let c = cell(t);
        for h in t.apps.iter().flat_map(|a| &a.hosts) {
            let row = rows.entry(&h.host).or_insert_with(|| host_row(h));
            set_meta(row, h);
            add_spark(row, c, h.down + h.up);
        }
    }
    for a in &last.apps {
        for h in &a.hosts {
            let row = rows.entry(&h.host).or_insert_with(|| host_row(h));
            row.down += h.down;
            row.up += h.up;
            *row.packets.get_or_insert(0) += h.packets_down + h.packets_up;
            row.count += 1;
        }
    }
    if judged {
        let before: HashSet<&str> = earlier
            .iter()
            .flat_map(|t| &t.apps)
            .flat_map(|a| a.hosts.iter().map(|h| h.host.as_str()))
            .collect();
        for (host, row) in &mut rows {
            if !before.contains(host) {
                row.new_count = 1;
            }
        }
    }
    for h in i.today.iter().flat_map(|a| &a.hosts) {
        if !by.today() && !rows.contains_key(h.host.as_str()) {
            continue;
        }
        let row = rows.entry(&h.host).or_insert_with(|| host_row(h));
        row.today_down += h.down;
        row.today_up += h.up;
    }
    rows.into_values().collect()
}

fn app_row(a: &AppRate, colors: &HashMap<String, Option<u8>>) -> Row {
    Row {
        key: a.path.clone(),
        name: a.name.clone(),
        exe: exe_of(&a.path),
        color: colors
            .get(&a.path)
            .copied()
            .unwrap_or_else(|| color_of(&a.path)),
        spark: vec![0; RECENT],
        ..Row::default()
    }
}

fn host_row(h: &HostRate) -> Row {
    let mut row = Row {
        key: h.host.clone(),
        spark: vec![0; RECENT],
        ..Row::default()
    };
    set_meta(&mut row, h);
    row
}

/// Newer ticks carry newer names and places.
fn set_meta(row: &mut Row, h: &HostRate) {
    row.color = h.service.as_deref().and_then(color_of);
    row.service.clone_from(&h.service);
    row.device.clone_from(&h.device);
    row.maker.clone_from(&h.maker);
    if h.port.is_some() {
        row.port.clone_from(&h.port);
    }
    row.addrs.clone_from(&h.addrs);
    row.country.clone_from(&h.country);
}

fn add_spark(row: &mut Row, cell: Option<usize>, bytes: u64) {
    if let Some(v) = cell.and_then(|c| row.spark.get_mut(c)) {
        *v += bytes;
    }
}

fn finish(row: &mut Row, npcap: bool) {
    if !npcap {
        row.packets = None;
    }
    row.avg_packet = row
        .packets
        .filter(|&p| p > 0)
        .map(|p| (row.down + row.up) / p);
    row.small_packets = row.packets.is_some_and(|p| p >= BUSY_PACKETS)
        && row.avg_packet.is_some_and(|b| b < SMALL_PACKET);
}

fn sort(rows: &mut [Row], by: By) {
    let key = |r: &Row| match by {
        By::Down => (r.down, r.up),
        By::Up => (r.up, r.down),
        By::TodayDown => (r.today_down, r.today_up),
        By::TodayUp => (r.today_up, r.today_down),
        By::Packets => (r.packets.unwrap_or(0), r.down + r.up),
        By::Hosts => (r.count as u64, r.new_count as u64),
    };
    rows.sort_by(|a, b| {
        key(b)
            .cmp(&key(a))
            .then(a.name.cmp(&b.name))
            .then(a.key.cmp(&b.key))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_795_440_000_000;

    fn host(name: &str, down: u64, packets: u64) -> HostRate {
        HostRate {
            host: name.into(),
            service: Some(name.to_uppercase()),
            down,
            up: down / 10,
            packets_down: packets,
            ..HostRate::default()
        }
    }

    fn app(path: &str, hosts: Vec<HostRate>) -> AppRate {
        AppRate {
            path: path.into(),
            name: path.rsplit('\\').next().unwrap().into(),
            down: hosts.iter().map(|h| h.down).sum(),
            up: hosts.iter().map(|h| h.up).sum(),
            packets_down: hosts.iter().map(|h| h.packets_down).sum(),
            packets_up: 0,
            hosts,
        }
    }

    fn tick(at: u64, apps: Vec<AppRate>) -> Tick {
        Tick {
            at,
            down: apps.iter().map(|a| a.down).sum(),
            up: apps.iter().map(|a| a.up).sum(),
            apps,
            ends: Vec::new(),
        }
    }

    fn view(ticks: &[Tick], today: &[AppRate], by: By, group: Group) -> BreakdownView {
        let refs: Vec<&Tick> = ticks.iter().collect();
        build(
            &Inputs {
                ticks: &refs,
                today,
                colors: &HashMap::new(),
                npcap: true,
            },
            by,
            group,
        )
    }

    fn keys(v: &BreakdownView) -> Vec<&str> {
        v.rows.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn the_snapshot_is_the_newest_second_sorted_by_the_clicked_number() {
        let ticks = [
            tick(T, vec![app(r"C:\big.exe", vec![host("a", 9000, 9)])]),
            tick(
                T + 1000,
                vec![
                    app(
                        r"C:\steam.exe",
                        vec![host("cdn", 8000, 6), host("api", 700, 1)],
                    ),
                    app(r"C:\chat.exe", vec![host("voice", 60, 800)]),
                ],
            ),
        ];
        let v = view(&ticks, &[], By::Down, Group::Apps);
        assert_eq!(v.at, T + 1000);
        // big.exe was busy a second ago: listed, at 0 B/s now.
        assert_eq!(keys(&v), ["steam.exe", "chat.exe", "big.exe"]);
        let steam = &v.rows[0];
        assert_eq!(
            (steam.down, steam.up, steam.packets, steam.count),
            (8700, 870, Some(7), 2)
        );
        assert_eq!(
            steam
                .children
                .iter()
                .map(|k| k.key.as_str())
                .collect::<Vec<_>>(),
            ["cdn", "api"]
        );
        assert_eq!(steam.spark[RECENT - 1], 8700 + 870);
        assert_eq!(v.rows[2].spark[RECENT - 2], 9000 + 900);

        let v = view(&ticks, &[], By::Packets, Group::Apps);
        assert_eq!(keys(&v), ["chat.exe", "steam.exe", "big.exe"]);
        let chat = &v.rows[0];
        assert_eq!(chat.avg_packet, Some(66 / 800));
        assert!(chat.small_packets);
        assert!(!v.rows[1].small_packets);
    }

    #[test]
    fn apps_quiet_for_a_minute_drop_out_unless_today_is_asked() {
        let mut ticks = vec![tick(T, vec![app(r"C:\old.exe", vec![host("a", 10, 1)])])];
        ticks.push(tick(
            T + 61_000,
            vec![app(r"C:\new.exe", vec![host("b", 5, 1)])],
        ));
        let today = [
            app(r"C:\old.exe", vec![host("a", 5000, 1)]),
            app(r"C:\new.exe", vec![host("b", 50, 1)]),
        ];
        assert_eq!(
            keys(&view(&ticks, &today, By::Down, Group::Apps)),
            ["new.exe"]
        );
        let v = view(&ticks, &today, By::TodayDown, Group::Apps);
        assert_eq!(keys(&v), ["old.exe", "new.exe"]);
        assert_eq!((v.rows[0].today_down, v.rows[0].today_up), (5000, 500));
        assert_eq!(v.rows[0].children[0].today_down, 5000);
    }

    #[test]
    fn new_hosts_need_an_earlier_stretch_to_compare_with() {
        let old = |at| tick(at, vec![app(r"C:\a.exe", vec![host("seen", 1, 1)])]);
        let now = tick(
            T + 20 * 60_000,
            vec![app(
                r"C:\a.exe",
                vec![host("seen", 1, 1), host("fresh", 1, 1)],
            )],
        );
        let v = view(&[old(T), now.clone()], &[], By::Hosts, Group::Apps);
        assert_eq!(v.rows[0].count, 2);
        assert_eq!(v.rows[0].new_count, 1);
        let fresh = v.rows[0]
            .children
            .iter()
            .find(|k| k.key == "fresh")
            .unwrap();
        assert_eq!(fresh.new_count, 1);

        // Two minutes of history say nothing about what's new.
        let v = view(&[old(T + 18 * 60_000), now], &[], By::Hosts, Group::Apps);
        assert_eq!(v.rows[0].new_count, 0);
    }

    #[test]
    fn hosts_add_up_across_apps() {
        let ticks = [tick(
            T,
            vec![
                app(r"C:\a.exe", vec![host("shared", 100, 2)]),
                app(
                    r"C:\b.exe",
                    vec![host("shared", 50, 1), host("solo", 10, 1)],
                ),
            ],
        )];
        let today = [
            app(r"C:\a.exe", vec![host("shared", 1000, 1)]),
            app(r"C:\b.exe", vec![host("shared", 500, 1)]),
        ];
        let v = view(&ticks, &today, By::Hosts, Group::Hosts);
        let shared = &v.rows[0];
        assert_eq!(shared.key, "shared");
        assert_eq!(
            (shared.down, shared.count, shared.packets),
            (150, 2, Some(3))
        );
        assert_eq!(shared.today_down, 1500);
        assert_eq!(shared.service.as_deref(), Some("SHARED"));
    }

    #[test]
    fn no_packets_without_npcap_and_nothing_before_the_first_tick() {
        let ticks = [tick(T, vec![app(r"C:\a.exe", vec![host("x", 10, 3)])])];
        let refs: Vec<&Tick> = ticks.iter().collect();
        let colors = HashMap::from([(r"C:\a.exe".to_owned(), Some(7))]);
        let v = build(
            &Inputs {
                ticks: &refs,
                today: &[],
                colors: &colors,
                npcap: false,
            },
            By::Packets,
            Group::Apps,
        );
        assert_eq!(
            (v.rows[0].packets, v.rows[0].avg_packet, v.rows[0].color),
            (None, None, Some(7))
        );
        assert!(view(&[], &[], By::Down, Group::Apps).rows.is_empty());
    }
}
