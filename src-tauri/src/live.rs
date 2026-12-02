use std::collections::{HashMap, HashSet, VecDeque};

use parcel_ipc::messages::{AppRate, HostRate, Tick};
use serde::{Deserialize, Serialize};

/// Seconds in the Live window (graph, app and host totals).
pub const WINDOW: usize = 300;
/// Seconds of ticks kept so the 5m graph can be dragged back (the owner picked "Keep 1 h").
const HELD: usize = 3600;
const MINUTE_MS: u64 = 60_000;

/// What the Live tab spans: the last 5 minutes from live ticks, or a longer range from history
/// with live ticks after its last recorded minute.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Range {
    #[default]
    #[serde(rename = "5m")]
    Minutes5,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "30d")]
    Month,
}

impl Range {
    /// Bin length in ms and bin count (decided 2026-11-30: 1 m / 10 m / 4 h past 5 minutes).
    #[must_use]
    pub fn bins(self) -> (u64, usize) {
        match self {
            Self::Minutes5 => (1000, WINDOW),
            Self::Hour => (MINUTE_MS, 60),
            Self::Day => (10 * MINUTE_MS, 144),
            Self::Month => (240 * MINUTE_MS, 180),
        }
    }

    /// How far back history keeps this range's resolution: minute rows 24 h, hour rows 30 days.
    fn kept(self) -> u64 {
        match self {
            Self::Minutes5 => 0,
            Self::Hour | Self::Day => 24 * 60 * MINUTE_MS,
            Self::Month => 30 * 24 * 60 * MINUTE_MS,
        }
    }
}
/// Apps with their own band in the graph; the rest fold into "other" (decided 2026-11-23).
const BANDS: usize = 4;
/// Seconds in a host's sparkline.
const SPARK: usize = 60;
/// Size of the app colour palette; the colours themselves live in the CSS.
const PALETTE: u64 = 10;

/// Everything the Live tab draws, rebuilt every second.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveView {
    pub range: Range,
    /// When the graph ends, ms since the epoch: the newest tick, or where it was dragged to.
    pub end: u64,
    /// Held at `end` instead of following the newest tick.
    pub paused: bool,
    pub kpis: Kpis,
    pub graph: Graph,
    /// Busiest first, over the window.
    pub apps: Vec<AppRow>,
    /// The app whose hosts are listed: the picked one, else the busiest.
    pub selected: Option<String>,
    pub hosts: Vec<HostRow>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kpis {
    /// Bytes in the last second.
    pub down: u64,
    pub up: u64,
    /// Since local midnight.
    pub today_down: u64,
    pub today_up: u64,
    /// `None` without Npcap, which is what counts packets.
    pub packets_per_min: Option<u64>,
    pub apps_now: usize,
    pub hosts_now: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Graph {
    /// Time of the first slot (ms since the epoch).
    pub start: u64,
    /// Slot length in ms.
    pub step: u64,
    /// Highest slot in the window, for the ▲ / ▼ scales.
    pub down_max: u64,
    pub up_max: u64,
    /// Bytes per second, averaged over each slot; totals for the 2-colour graph.
    pub down: Vec<u64>,
    pub up: Vec<u64>,
    /// Stacked from the axis outwards: the top apps, then "other".
    pub bands: Vec<Band>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Band {
    pub name: String,
    /// Palette index; `None` is grey ("other", Unknown app).
    pub color: Option<u8>,
    pub down: Vec<u64>,
    pub up: Vec<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRow {
    pub path: String,
    pub name: String,
    /// File name of the executable, e.g. `chrome.exe`; empty for System and stand-ins.
    pub exe: String,
    pub color: Option<u8>,
    pub down: u64,
    pub up: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostRow {
    pub host: String,
    /// Palette index for the letter tile that stands in for the favicon.
    pub color: Option<u8>,
    pub service: Option<String>,
    pub domain: Option<String>,
    pub country: Option<String>,
    pub city: Option<String>,
    pub asn: Option<u32>,
    pub network: Option<String>,
    /// LAN and loopback rows: see `HostRate`.
    pub device: Option<String>,
    pub maker: Option<String>,
    pub port: Option<String>,
    pub addrs: Vec<String>,
    pub packets: u64,
    pub down: u64,
    pub up: u64,
    /// Bytes both ways in `SPARK` cells: the last 60 seconds, else the whole range.
    pub spark: Vec<u64>,
}

/// A stable colour for a key (an app's path, a host's service): hashed into the palette with
/// FNV-1a, so it never changes across sessions.
#[must_use]
pub fn color_of(path: &str) -> Option<u8> {
    if path.is_empty() {
        return None;
    }
    let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    u8::try_from(hash % PALETTE).ok()
}

/// Indices of the apps that get their own band, busiest both ways first, so a big uploader
/// gets one too. Unknown app never does.
pub(crate) fn banded(apps: &[AppRow]) -> Vec<usize> {
    let mut top: Vec<usize> = (0..apps.len())
        .filter(|&k| !apps[k].path.is_empty())
        .collect();
    top.sort_by(|&a, &b| {
        let (a, b) = (&apps[a], &apps[b]);
        (b.down + b.up)
            .cmp(&(a.down + a.up))
            .then(a.name.cmp(&b.name))
    });
    top.truncate(BANDS);
    top
}

/// K2 (decided 2026-11-30): a banded app whose colour a busier banded app already has takes the
/// next free palette colour, while both are shown.
pub(crate) fn spread_colors(apps: &mut [AppRow], top: &[usize]) {
    let mut used = [false; PALETTE as usize];
    for &k in top {
        let Some(c) = apps[k].color else {
            continue;
        };
        let free = (0..PALETTE)
            .map(|d| u8::try_from((u64::from(c) + d) % PALETTE).expect("palette index fits u8"))
            .find(|&i| !used[usize::from(i)])
            .expect("the palette has more colours than bands");
        used[usize::from(free)] = true;
        apps[k].color = Some(free);
    }
}

/// Stable + K2-spread palette colours for `(path, down, up)` apps, matching the Live tab.
pub(crate) fn app_colors<'a>(
    apps: impl IntoIterator<Item = (&'a str, u64, u64)>,
) -> HashMap<String, Option<u8>> {
    let mut rows: Vec<AppRow> = apps
        .into_iter()
        .map(|(path, down, up)| AppRow {
            path: path.to_owned(),
            name: path.to_owned(),
            exe: String::new(),
            color: color_of(path),
            down,
            up,
        })
        .collect();
    rows.sort_by(|a, b| {
        b.down
            .cmp(&a.down)
            .then(b.up.cmp(&a.up))
            .then(a.path.cmp(&b.path))
    });
    let top = banded(&rows);
    spread_colors(&mut rows, &top);
    rows.into_iter().map(|r| (r.path, r.color)).collect()
}

/// Local midnight before `now_ms`, for a UTC offset in seconds.
#[must_use]
pub fn local_midnight(now_ms: u64, offset: i64) -> u64 {
    let local = i64::try_from(now_ms / 1000).unwrap_or(i64::MAX) + offset;
    let midnight = local - local.rem_euclid(86_400) - offset;
    u64::try_from(midnight).unwrap_or(0) * 1000
}

pub(crate) fn exe_of(path: &str) -> String {
    if !path.contains('\\') {
        return String::new();
    }
    path.rsplit('\\').next().unwrap_or_default().to_owned()
}

/// The last `HELD` seconds of ticks and what the user picked.
#[derive(Default)]
pub struct Live {
    ticks: VecDeque<Tick>,
    selected: Option<String>,
    /// Where the paused graph ends; `None` follows the newest tick.
    pan: Option<u64>,
    npcap: bool,
    /// Today's usage per app from history, complete up to `today_as_of`.
    today: Vec<AppRate>,
    today_as_of: u64,
    range: Range,
    /// The range's bins from history, complete up to `history_as_of`; hosts only for the app
    /// asked for.
    history: Vec<Tick>,
    history_as_of: u64,
}

impl Live {
    /// Starts over for a new connection.
    pub fn reset(&mut self, npcap: bool) {
        self.ticks.clear();
        self.npcap = npcap;
        self.today.clear();
        self.today_as_of = 0;
        self.history.clear();
        self.history_as_of = 0;
        self.pan = None;
    }

    #[must_use]
    pub fn range(&self) -> Range {
        self.range
    }

    /// Where the paused graph ends; `None` while it follows the newest tick.
    #[must_use]
    pub fn pan(&self) -> Option<u64> {
        self.pan
    }

    /// Switches range, following the newest tick again; its history arrives through `set_history`.
    pub fn set_range(&mut self, range: Range) {
        self.range = range;
        self.pan = None;
        self.history.clear();
        self.history_as_of = 0;
    }

    /// Holds the graph so it ends at `at`, kept within what the range can show; past the newest
    /// tick (or `None`) it follows the newest tick again.
    pub fn set_pan(&mut self, at: Option<u64>) {
        let (Some(at), Some(newest)) = (at, self.ticks.back().map(|t| t.at)) else {
            self.pan = None;
            return;
        };
        if at > newest {
            self.pan = None;
            return;
        }
        let (step, slots) = self.range.bins();
        let span = (slots as u64 - 1) * step;
        let oldest = if self.range == Range::Minutes5 {
            self.ticks.front().map_or(newest, |t| t.at)
        } else {
            newest.saturating_sub(self.range.kept())
        };
        self.pan = Some(at.max(oldest + span).min(newest));
    }

    /// History bins for `range` ending at `pan`, complete up to `as_of`; dropped when the range or
    /// the pan has changed since.
    pub fn set_history(&mut self, range: Range, pan: Option<u64>, bins: Vec<Tick>, as_of: u64) {
        if range != self.range || pan != self.pan {
            return;
        }
        self.history = bins;
        self.history_as_of = as_of;
    }

    /// Live `(down, up)` bytes in the newest tick.
    #[must_use]
    pub fn current_rates(&self) -> (u64, u64) {
        self.ticks.back().map_or((0, 0), |t| (t.down, t.up))
    }

    /// 60-second graph, merged app/host totals, live rates, and today's totals for the tray flyout.
    #[must_use]
    pub(crate) fn tray_window(&self) -> (Graph, Vec<AppRate>, (u64, u64), (u64, u64)) {
        let Some(last) = self.ticks.back() else {
            return (Graph::default(), Vec::new(), (0, 0), self.today_totals());
        };
        let step = 1000u64;
        let slots = SPARK;
        let start = last.at.saturating_sub((slots as u64 - 1) * step);
        let items: Vec<(usize, &Tick)> = self
            .ticks
            .iter()
            .filter_map(|t| {
                let i = usize::try_from(t.at.checked_sub(start)? / step).ok()?;
                (i < slots).then_some((i, t))
            })
            .collect();
        let secs = vec![1u64; slots];
        let apps = merge_ticks(items.iter().map(|&(_, t)| t));
        let mut app_rows: Vec<AppRow> = apps
            .iter()
            .map(|a| AppRow {
                path: a.path.clone(),
                name: a.name.clone(),
                exe: exe_of(&a.path),
                color: color_of(&a.path),
                down: a.down,
                up: a.up,
            })
            .collect();
        app_rows.sort_by(|a, b| {
            b.down
                .cmp(&a.down)
                .then(b.up.cmp(&a.up))
                .then(a.name.cmp(&b.name))
        });
        let top = banded(&app_rows);
        spread_colors(&mut app_rows, &top);
        let g = graph(start, step, &secs, &app_rows, &top, &items);
        let k = self.kpis(last);
        (g, apps, (k.down, k.up), (k.today_down, k.today_up))
    }

    /// Merged app/host totals over the newest `seconds` ticks, busiest first.
    #[must_use]
    pub fn recent_usage(&self, seconds: usize) -> Vec<AppRate> {
        let skip = self.ticks.len().saturating_sub(seconds);
        merge_ticks(self.ticks.iter().skip(skip))
    }

    /// The live window's ticks, oldest first.
    pub fn ticks(&self) -> impl Iterator<Item = &Tick> {
        self.ticks
            .iter()
            .skip(self.ticks.len().saturating_sub(WINDOW))
    }

    /// Merged app/host totals from live ticks newer than `as_of`.
    #[must_use]
    pub fn ticks_after(&self, as_of: u64) -> Vec<AppRate> {
        merge_ticks(self.ticks.iter().filter(|t| t.at > as_of))
    }

    /// Hostnames with traffic in the newest `seconds` ticks.
    #[must_use]
    pub fn active_hosts(&self, seconds: usize) -> HashSet<String> {
        let skip = self.ticks.len().saturating_sub(seconds);
        self.ticks
            .iter()
            .skip(skip)
            .flat_map(|t| t.apps.iter())
            .flat_map(|a| a.hosts.iter())
            .map(|h| h.host.clone())
            .collect()
    }

    /// Adds a tick; one already seen (same or older `at`) is skipped.
    pub fn push(&mut self, tick: Tick) {
        if self.ticks.back().is_some_and(|t| t.at >= tick.at) {
            return;
        }
        if self.ticks.len() == HELD {
            self.ticks.pop_front();
        }
        self.ticks.push_back(tick);
    }

    pub fn select(&mut self, path: Option<String>) {
        self.selected = path;
    }

    /// History's usage since midnight, complete up to `as_of`; later ticks are added live.
    pub fn set_today(&mut self, apps: Vec<AppRate>, as_of: u64) {
        self.today = apps;
        self.today_as_of = as_of;
    }

    fn today_totals(&self) -> (u64, u64) {
        self.today
            .iter()
            .fold((0, 0), |(d, u), a| (d + a.down, u + a.up))
    }

    /// Today's usage per app and host: history plus the live seconds after it.
    #[must_use]
    pub fn today_usage(&self) -> Vec<AppRate> {
        let mut apps = self.today.clone();
        merge_usage(&mut apps, self.ticks_after(self.today_as_of));
        apps
    }

    /// Every held tick (up to an hour), oldest first.
    pub fn held(&self) -> impl Iterator<Item = &Tick> {
        self.ticks.iter()
    }

    /// Npcap is capturing, so packets are counted.
    #[must_use]
    pub fn npcap(&self) -> bool {
        self.npcap
    }

    #[must_use]
    pub fn view(&self) -> LiveView {
        let Some(last) = self.ticks.back() else {
            return LiveView {
                range: self.range,
                ..LiveView::default()
            };
        };
        let end = self.pan.unwrap_or(last.at);
        let (step, slots) = self.range.bins();
        let span = (slots as u64 - 1) * step;
        let slot = |at: u64, start: u64| {
            at.checked_sub(start)
                .and_then(|d| usize::try_from(d / step).ok())
                .filter(|&i| i < slots)
        };
        let mut items: Vec<(usize, &Tick)> = Vec::new();
        let start = if self.range == Range::Minutes5 {
            let start = end.saturating_sub(span);
            items.extend(
                self.ticks
                    .iter()
                    .filter_map(|t| Some((slot(t.at, start)?, t))),
            );
            start
        } else {
            // A tick stamped at a bin's start covers the second before it (like the recorder).
            let bin = |at: u64| at.saturating_sub(1) / step * step;
            let start = bin(end).saturating_sub(span);
            items.extend(
                self.history
                    .iter()
                    .filter_map(|b| Some((slot(b.at, start)?, b))),
            );
            items.extend(
                self.ticks
                    .iter()
                    .filter(|t| t.at > self.history_as_of)
                    .filter_map(|t| Some((slot(bin(t.at), start)?, t))),
            );
            start
        };
        // Seconds each slot covers, for rates; the newest bin only as far as it has run.
        let mut secs = vec![step / 1000; slots];
        let last_start = start + span;
        secs[slots - 1] = last
            .at
            .saturating_sub(last_start)
            .div_ceil(1000)
            .clamp(1, step / 1000);

        // Window totals per app, keeping each app's latest name.
        let mut totals: HashMap<&str, (&str, u64, u64)> = HashMap::new();
        for (_, t) in &items {
            for a in &t.apps {
                let e = totals.entry(&a.path).or_insert((&a.name, 0, 0));
                e.0 = &a.name;
                e.1 += a.down;
                e.2 += a.up;
            }
        }
        let mut apps: Vec<AppRow> = totals
            .into_iter()
            .map(|(path, (name, down, up))| AppRow {
                path: path.to_owned(),
                name: name.to_owned(),
                exe: exe_of(path),
                color: color_of(path),
                down,
                up,
            })
            .collect();
        // Listed by download, the number each row shows, like the hosts' "sorted by ↓".
        apps.sort_by(|a, b| {
            b.down
                .cmp(&a.down)
                .then(b.up.cmp(&a.up))
                .then(a.name.cmp(&b.name))
        });

        let top = banded(&apps);
        spread_colors(&mut apps, &top);
        let graph = graph(start, step, &secs, &apps, &top, &items);
        let selected = self
            .selected
            .as_ref()
            .filter(|p| apps.iter().any(|a| &a.path == *p))
            .or_else(|| apps.first().map(|a| &a.path))
            .cloned();
        let cell = |i: usize| {
            if self.range == Range::Minutes5 {
                i.checked_sub(slots - SPARK)
            } else {
                Some(i * SPARK / slots)
            }
        };
        let hosts = selected
            .as_deref()
            .map(|path| hosts(path, &items, cell))
            .unwrap_or_default();
        LiveView {
            range: self.range,
            end,
            paused: self.pan.is_some(),
            kpis: self.kpis(last),
            graph,
            apps,
            selected,
            hosts,
        }
    }

    fn kpis(&self, last: &Tick) -> Kpis {
        let (mut today_down, mut today_up) = self.today_totals();
        for t in self.ticks.iter().filter(|t| t.at > self.today_as_of) {
            today_down += t.down;
            today_up += t.up;
        }
        let minute = self.ticks.iter().rev().take(60);
        let packets = minute
            .flat_map(|t| &t.apps)
            .map(|a| a.packets_down + a.packets_up)
            .sum();
        let mut hosts: Vec<&str> = last
            .apps
            .iter()
            .flat_map(|a| a.hosts.iter().map(|h| h.host.as_str()))
            .collect();
        hosts.sort_unstable();
        hosts.dedup();
        Kpis {
            down: last.down,
            up: last.up,
            today_down,
            today_up,
            packets_per_min: self.npcap.then_some(packets),
            apps_now: last.apps.len(),
            hosts_now: hosts.len(),
        }
    }
}

/// Merges `ticks` into per-app and per-host totals, busiest first.
pub(crate) fn merge_ticks<'a>(ticks: impl IntoIterator<Item = &'a Tick>) -> Vec<AppRate> {
    let mut apps: HashMap<String, (AppRate, HashMap<String, HostRate>)> = HashMap::new();
    for tick in ticks {
        for app in &tick.apps {
            let (rate, hosts) = apps.entry(app.path.clone()).or_insert_with(|| {
                (
                    AppRate {
                        path: app.path.clone(),
                        name: app.name.clone(),
                        ..AppRate::default()
                    },
                    HashMap::new(),
                )
            });
            rate.name.clone_from(&app.name);
            rate.down += app.down;
            rate.up += app.up;
            rate.packets_down += app.packets_down;
            rate.packets_up += app.packets_up;
            for h in &app.hosts {
                match hosts.get_mut(&h.host) {
                    Some(x) => {
                        let (down, up, pd, pu, lat, lon) =
                            (x.down, x.up, x.packets_down, x.packets_up, x.lat, x.lon);
                        let port = x.port.take();
                        x.clone_from(h);
                        x.lat = h.lat.or(lat);
                        x.lon = h.lon.or(lon);
                        x.port = h.port.clone().or(port);
                        x.down += down;
                        x.up += up;
                        x.packets_down += pd;
                        x.packets_up += pu;
                    }
                    None => {
                        hosts.insert(h.host.clone(), h.clone());
                    }
                }
            }
        }
    }
    let mut out: Vec<AppRate> = apps
        .into_values()
        .map(|(mut rate, hosts)| {
            rate.hosts = hosts.into_values().collect();
            rate.hosts.sort_by(|a, b| {
                (b.down + b.up)
                    .cmp(&(a.down + a.up))
                    .then(a.host.cmp(&b.host))
            });
            rate
        })
        .collect();
    out.sort_by(|a, b| {
        (b.down + b.up)
            .cmp(&(a.down + a.up))
            .then(a.name.cmp(&b.name))
    });
    out
}

/// Merges `more` into `base`, used to overlay live seconds on top of SQLite range usage.
pub(crate) fn merge_usage(base: &mut Vec<AppRate>, more: Vec<AppRate>) {
    let mut index: HashMap<String, usize> = base
        .iter()
        .enumerate()
        .map(|(i, a)| (a.path.clone(), i))
        .collect();
    for app in more {
        if let Some(&i) = index.get(&app.path) {
            let target = &mut base[i];
            target.name = app.name;
            target.down += app.down;
            target.up += app.up;
            target.packets_down += app.packets_down;
            target.packets_up += app.packets_up;
            for h in app.hosts {
                match target.hosts.iter_mut().find(|x| x.host == h.host) {
                    Some(x) => {
                        let (down, up, pd, pu, lat, lon) =
                            (x.down, x.up, x.packets_down, x.packets_up, x.lat, x.lon);
                        let port = x.port.take();
                        x.clone_from(&h);
                        x.lat = h.lat.or(lat);
                        x.lon = h.lon.or(lon);
                        x.port = h.port.clone().or(port);
                        x.down += down;
                        x.up += up;
                        x.packets_down += pd;
                        x.packets_up += pu;
                    }
                    None => target.hosts.push(h),
                }
            }
            target.hosts.sort_by(|a, b| {
                (b.down + b.up)
                    .cmp(&(a.down + a.up))
                    .then(a.host.cmp(&b.host))
            });
        } else {
            index.insert(app.path.clone(), base.len());
            base.push(app);
        }
    }
    base.sort_by(|a, b| {
        (b.down + b.up)
            .cmp(&(a.down + a.up))
            .then(a.name.cmp(&b.name))
    });
}

/// The graph over `items` (slot, tick or history bin), as bytes per second: each slot's bytes
/// over the seconds `secs` it covers.
pub(crate) fn graph(
    start: u64,
    step: u64,
    secs: &[u64],
    apps: &[AppRow],
    top: &[usize],
    items: &[(usize, &Tick)],
) -> Graph {
    let slots = secs.len();
    let top: Vec<&AppRow> = top.iter().map(|&k| &apps[k]).collect();
    let mut bands: Vec<Band> = top
        .iter()
        .map(|a| Band {
            name: a.name.clone(),
            color: a.color,
            down: vec![0; slots],
            up: vec![0; slots],
        })
        .collect();
    let mut other = Band {
        name: "other".to_owned(),
        color: None,
        down: vec![0; slots],
        up: vec![0; slots],
    };
    let (mut down, mut up) = (vec![0; slots], vec![0; slots]);
    for &(i, t) in items {
        down[i] += t.down;
        up[i] += t.up;
        for a in &t.apps {
            let band = match top.iter().position(|b| b.path == a.path) {
                Some(k) => &mut bands[k],
                None => &mut other,
            };
            band.down[i] += a.down;
            band.up[i] += a.up;
        }
    }
    if other.down.iter().chain(&other.up).any(|&v| v > 0) {
        bands.push(other);
    }
    for series in bands
        .iter_mut()
        .flat_map(|b| [&mut b.down, &mut b.up])
        .chain([&mut down, &mut up])
    {
        for (v, s) in series.iter_mut().zip(secs) {
            *v /= s;
        }
    }
    let stacked =
        |pick: fn(&Band) -> &Vec<u64>, i: usize| -> u64 { bands.iter().map(|b| pick(b)[i]).sum() };
    let down_max = (0..slots)
        .map(|i| down[i].max(stacked(|b| &b.down, i)))
        .max()
        .unwrap_or(0);
    let up_max = (0..slots)
        .map(|i| up[i].max(stacked(|b| &b.up, i)))
        .max()
        .unwrap_or(0);
    Graph {
        start,
        step,
        down_max,
        up_max,
        down,
        up,
        bands,
    }
}

/// The hosts of the app at `path` over `items`, with sparkline cells from `cell(slot)`.
fn hosts(
    path: &str,
    items: &[(usize, &Tick)],
    cell: impl Fn(usize) -> Option<usize>,
) -> Vec<HostRow> {
    let mut rows: HashMap<&str, HostRow> = HashMap::new();
    for &(i, t) in items {
        let Some(app) = t.apps.iter().find(|a: &&AppRate| a.path == path) else {
            continue;
        };
        for h in &app.hosts {
            let row = rows.entry(&h.host).or_insert_with(|| HostRow {
                host: h.host.clone(),
                spark: vec![0; SPARK],
                ..HostRow::default()
            });
            // Newer ticks carry newer names and places.
            row.service.clone_from(&h.service);
            row.domain.clone_from(&h.domain);
            row.country.clone_from(&h.country);
            row.city.clone_from(&h.city);
            row.asn = h.asn;
            row.network.clone_from(&h.network);
            row.device.clone_from(&h.device);
            row.maker.clone_from(&h.maker);
            if h.port.is_some() {
                row.port.clone_from(&h.port);
            }
            row.addrs.clone_from(&h.addrs);
            // An unnamed address gets the grey "?" tile.
            row.color = h.service.as_deref().and_then(color_of);
            row.packets += h.packets_down + h.packets_up;
            row.down += h.down;
            row.up += h.up;
            if let Some(v) = cell(i).and_then(|c| row.spark.get_mut(c)) {
                *v += h.down + h.up;
            }
        }
    }
    let mut rows: Vec<HostRow> = rows.into_values().collect();
    rows.sort_by(|a, b| {
        b.down
            .cmp(&a.down)
            .then(b.up.cmp(&a.up))
            .then(a.host.cmp(&b.host))
    });
    rows
}

#[cfg(test)]
mod tests {
    use parcel_ipc::messages::HostRate;

    use super::*;

    const T: u64 = 1_795_440_000_000;

    fn host(name: &str, down: u64) -> HostRate {
        HostRate {
            host: name.into(),
            service: Some(name.to_uppercase()),
            down,
            up: down / 10,
            packets_down: 1,
            packets_up: 1,
            ..HostRate::default()
        }
    }

    fn app(path: &str, hosts: Vec<HostRate>) -> AppRate {
        AppRate {
            path: path.into(),
            name: path.rsplit('\\').next().unwrap().into(),
            down: hosts.iter().map(|h| h.down).sum(),
            up: hosts.iter().map(|h| h.up).sum(),
            packets_down: hosts.len() as u64,
            packets_up: hosts.len() as u64,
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

    fn live(ticks: Vec<Tick>) -> Live {
        let mut l = Live::default();
        l.reset(true);
        for t in ticks {
            l.push(t);
        }
        l
    }

    #[test]
    fn colours_are_stable_and_in_the_palette() {
        let c = color_of(r"C:\Program Files\Google\Chrome\Application\chrome.exe");
        assert_eq!(
            c,
            color_of(r"C:\Program Files\Google\Chrome\Application\chrome.exe")
        );
        assert!(c.is_some_and(|c| u64::from(c) < PALETTE));
        assert_eq!(color_of(""), None);
    }

    #[test]
    fn midnight_is_local() {
        // 2026-11-23 13:20 UTC; at UTC+1 local midnight is 23:00 UTC the day before.
        let utc_midnight = T - (T / 1000 % 86_400) * 1000;
        assert_eq!(local_midnight(T, 0), utc_midnight);
        assert_eq!(local_midnight(T, 3600), utc_midnight - 3_600_000);
        // At 23:30 UTC, UTC+1 is already 00:30 the next day.
        let late = utc_midnight + 23 * 3_600_000 + 1_800_000;
        assert_eq!(local_midnight(late, 3600), late - 1_800_000);
    }

    #[test]
    fn empty_until_the_first_tick() {
        assert_eq!(Live::default().view(), LiveView::default());
    }

    #[test]
    fn old_or_repeated_ticks_are_skipped() {
        let mut l = live(vec![tick(T, vec![]), tick(T + 1000, vec![])]);
        l.push(tick(T + 1000, vec![app(r"C:\a.exe", vec![host("x", 5)])]));
        l.push(tick(T, vec![]));
        assert_eq!(l.ticks.len(), 2);
        assert!(l.view().apps.is_empty());
    }

    #[test]
    fn the_window_keeps_five_minutes() {
        let l = live((0..4000).map(|s| tick(T + s * 1000, vec![])).collect());
        assert_eq!(l.ticks.len(), HELD);
        assert_eq!(l.ticks().count(), WINDOW);
        let g = l.view().graph;
        assert_eq!(g.start, T + 3_700_000);
        assert_eq!(g.down.len(), WINDOW);
    }

    #[test]
    fn apps_total_the_window_busiest_first() {
        let l = live(vec![
            tick(
                T,
                vec![
                    app(r"C:\a.exe", vec![host("x", 100)]),
                    app(r"C:\b.exe", vec![host("y", 50)]),
                ],
            ),
            tick(T + 1000, vec![app(r"C:\b.exe", vec![host("y", 200)])]),
        ]);
        let v = l.view();
        let rows: Vec<_> = v.apps.iter().map(|a| (a.exe.as_str(), a.down)).collect();
        assert_eq!(rows, [("b.exe", 250), ("a.exe", 100)]);
        assert_eq!(v.selected.as_deref(), Some(r"C:\b.exe"));
    }

    #[test]
    fn the_list_follows_download_while_bands_follow_both_ways() {
        let uploader = AppRate {
            path: r"C:\backup.exe".into(),
            name: "backup.exe".into(),
            down: 10,
            up: 10_000,
            hosts: vec![host("s", 10)],
            ..AppRate::default()
        };
        let mut apps: Vec<AppRate> = (0..4)
            .map(|k| app(&format!(r"C:\app{k}.exe"), vec![host("h", 1000 + k)]))
            .collect();
        apps.push(uploader);
        let v = live(vec![tick(T, apps)]).view();
        assert_eq!(v.apps.last().map(|a| a.name.as_str()), Some("backup.exe"));
        assert_eq!(v.graph.bands[0].name, "backup.exe");
    }

    #[test]
    fn unnamed_hosts_get_no_colour() {
        let mut bare = host("10.0.0.1", 5);
        bare.service = None;
        let v = live(vec![tick(
            T,
            vec![app(r"C:\a.exe", vec![bare, host("x", 1)])],
        )])
        .view();
        let colours: Vec<_> = v
            .hosts
            .iter()
            .map(|h| (h.host.as_str(), h.color.is_some()))
            .collect();
        assert_eq!(colours, [("10.0.0.1", false), ("x", true)]);
    }

    #[test]
    fn graph_gives_four_apps_bands_and_folds_the_rest() {
        let apps = (0..6)
            .map(|k| app(&format!(r"C:\app{k}.exe"), vec![host("h", 100 * (6 - k))]))
            .collect();
        let g = live(vec![tick(T, apps)]).view().graph;
        let names: Vec<_> = g.bands.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(
            names,
            ["app0.exe", "app1.exe", "app2.exe", "app3.exe", "other"]
        );
        let last = WINDOW - 1;
        assert_eq!(g.bands[4].down[last], 200 + 100);
        assert_eq!(g.bands[4].color, None);
        assert_eq!(g.down_max, 2100);
    }

    #[test]
    fn banded_apps_sharing_a_colour_are_spread_apart() {
        let first = r"C:\app0.exe".to_owned();
        let c = color_of(&first).unwrap();
        let mut same = (1..)
            .map(|k| format!(r"C:\app{k}.exe"))
            .filter(|p| color_of(p) == Some(c));
        let (second, sixth) = (same.next().unwrap(), same.next().unwrap());
        let apps = [
            &first,
            &second,
            r"C:\b.exe",
            r"C:\c.exe",
            r"C:\d.exe",
            &sixth,
        ]
        .iter()
        .enumerate()
        .map(|(k, p)| app(p, vec![host("h", 100 * (6 - k as u64))]))
        .collect();
        let v = live(vec![tick(T, apps)]).view();
        let colour = |p: &str| v.apps.iter().find(|a| a.path == p).unwrap().color;
        assert_eq!(colour(&first), Some(c), "the busier app keeps its colour");
        assert_ne!(colour(&second), Some(c));
        assert_eq!(colour(&sixth), Some(c), "only banded apps move");
        let bands: Vec<_> = v.graph.bands[..BANDS].iter().map(|b| b.color).collect();
        let mut distinct = bands.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), BANDS, "{bands:?}");
        assert_eq!(
            v.graph.bands[1].color,
            colour(&second),
            "list and band agree"
        );
    }

    #[test]
    fn unknown_app_is_never_a_named_band() {
        let g = live(vec![tick(
            T,
            vec![
                app("", vec![host("h", 999)]),
                app(r"C:\a.exe", vec![host("h", 1)]),
            ],
        )])
        .view()
        .graph;
        let names: Vec<_> = g.bands.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["a.exe", "other"]);
    }

    #[test]
    fn gaps_stay_zero_in_the_series() {
        let g = live(vec![
            tick(T, vec![app(r"C:\a.exe", vec![host("x", 10)])]),
            tick(T + 3000, vec![app(r"C:\a.exe", vec![host("x", 30)])]),
        ])
        .view()
        .graph;
        let tail: Vec<u64> = g.bands[0].down[WINDOW - 4..].to_vec();
        assert_eq!(tail, [10, 0, 0, 30]);
    }

    #[test]
    fn a_range_joins_history_bins_and_live_seconds_as_rates() {
        // T is on a minute boundary; the last live tick ends 30 s into the minute after it.
        let as_of = T;
        let mut l = live(vec![
            tick(T, vec![app(r"C:\a.exe", vec![host("x", 999)])]),
            tick(T + 10_000, vec![app(r"C:\a.exe", vec![host("x", 300)])]),
            tick(T + 30_000, vec![app(r"C:\b.exe", vec![host("y", 600)])]),
        ]);
        l.set_range(Range::Hour);
        let bin = tick(T - MINUTE_MS, vec![app(r"C:\a.exe", vec![host("x", 6000)])]);
        l.set_history(Range::Hour, None, vec![bin], as_of);
        let v = l.view();
        assert_eq!(v.range, Range::Hour);
        let g = &v.graph;
        assert_eq!((g.step, g.down.len()), (MINUTE_MS, 60));
        assert_eq!(g.start, T - 59 * MINUTE_MS);
        // The tick at T belongs to history's minute, not the live one.
        assert_eq!(g.down[58], 6000 / 60);
        assert_eq!(
            g.down[59],
            (300 + 600) / 30,
            "the open minute over its 30 s"
        );
        let apps: Vec<_> = v.apps.iter().map(|a| (a.exe.as_str(), a.down)).collect();
        assert_eq!(apps, [("a.exe", 6300), ("b.exe", 600)]);
        let x = &v.hosts[0];
        assert_eq!((x.host.as_str(), x.down), ("x", 6300));
        assert_eq!(x.spark[58..], [6600, 330]);
    }

    #[test]
    fn history_for_an_old_range_is_dropped() {
        let mut l = live(vec![tick(T, vec![])]);
        l.set_range(Range::Day);
        l.set_history(
            Range::Hour,
            None,
            vec![tick(T - MINUTE_MS, vec![app(r"C:\a.exe", vec![])])],
            T,
        );
        assert!(l.history.is_empty());
        l.set_range(Range::Minutes5);
        assert_eq!(l.view().graph.step, 1000);
    }

    #[test]
    fn history_for_an_old_pan_is_dropped() {
        let mut l = live(vec![tick(T, vec![])]);
        l.set_range(Range::Hour);
        l.set_pan(Some(T - 3_600_000));
        let bins = vec![tick(T - 2 * 3_600_000, vec![app(r"C:\a.exe", vec![])])];
        l.set_history(Range::Hour, None, bins.clone(), T);
        assert!(l.history.is_empty());
        l.set_history(Range::Hour, l.pan(), bins, T);
        assert_eq!(l.history.len(), 1);
    }

    #[test]
    fn a_paused_five_minutes_holds_while_ticks_arrive() {
        let mut l = live((0..1000).map(|s| tick(T + s * 1000, vec![])).collect());
        let newest = T + 999_000;
        l.set_pan(Some(newest - 200_000));
        l.push(tick(
            newest + 1000,
            vec![app(r"C:\a.exe", vec![host("x", 5)])],
        ));
        let v = l.view();
        assert!(v.paused);
        assert_eq!(v.end, newest - 200_000);
        assert_eq!(v.graph.start, newest - 200_000 - 299_000);
        assert!(v.apps.is_empty(), "the new tick is past the paused window");
        assert_eq!(v.kpis.down, 5, "KPIs stay live");
    }

    #[test]
    fn panning_stops_at_the_oldest_held_second_and_resyncs_past_the_newest() {
        let mut l = live((0..1000).map(|s| tick(T + s * 1000, vec![])).collect());
        l.set_pan(Some(0));
        assert_eq!(l.pan(), Some(T + 299_000));
        l.set_pan(Some(T + 999_000));
        assert_eq!(
            l.pan(),
            Some(T + 999_000),
            "a click on the live graph pauses it"
        );
        l.set_pan(Some(T + 999_001));
        assert_eq!(l.pan(), None);
        l.set_pan(Some(T));
        l.set_range(Range::Hour);
        assert_eq!(l.pan(), None, "a range switch follows live again");
    }

    #[test]
    fn long_ranges_pan_within_what_history_keeps() {
        let newest = 40 * 24 * 3_600_000;
        let mut l = live(vec![tick(newest, vec![])]);
        l.set_range(Range::Hour);
        l.set_pan(Some(0));
        assert_eq!(l.pan(), Some(newest - 24 * 3_600_000 + 59 * MINUTE_MS));
        let v = l.view();
        assert!(v.paused);
        // A tick stamped on a bin's start belongs to the bin before (like the recorder).
        assert_eq!(v.graph.start, newest - 24 * 3_600_000 - MINUTE_MS);
    }

    #[test]
    fn long_range_sparklines_span_the_range() {
        let mut l = live(vec![tick(T, vec![])]);
        l.set_range(Range::Month);
        let (step, slots) = Range::Month.bins();
        let start = (T - 1) / step * step - (slots as u64 - 1) * step;
        let first = tick(start, vec![app(r"C:\a.exe", vec![host("x", 144_000)])]);
        l.set_history(Range::Month, None, vec![first], T);
        let v = l.view();
        assert_eq!(v.hosts[0].spark[0], 144_000 + 14_400);
        assert_eq!(v.graph.down[0], 10, "4 h of bytes as a rate");
    }

    #[test]
    fn picked_app_lists_its_hosts_with_sparklines() {
        let mut l = live(vec![
            tick(
                T,
                vec![
                    app(r"C:\a.exe", vec![host("x", 10)]),
                    app(r"C:\b.exe", vec![host("y", 900)]),
                ],
            ),
            tick(
                T + 1000,
                vec![app(r"C:\a.exe", vec![host("x", 20), host("z", 50)])],
            ),
        ]);
        l.select(Some(r"C:\a.exe".into()));
        let v = l.view();
        assert_eq!(v.selected.as_deref(), Some(r"C:\a.exe"));
        let hosts: Vec<_> = v
            .hosts
            .iter()
            .map(|h| (h.host.as_str(), h.down, h.packets))
            .collect();
        assert_eq!(hosts, [("z", 50, 2), ("x", 30, 4)]);
        let x = &v.hosts[1];
        assert_eq!(x.spark[SPARK - 2..], [11, 22]);
        assert_eq!(x.service.as_deref(), Some("X"));
    }

    #[test]
    fn lan_rows_keep_their_device_and_last_known_port() {
        let device = |port: Option<&str>, down| HostRate {
            device: Some("Router".into()),
            maker: Some("TP-Link".into()),
            port: port.map(Into::into),
            addrs: vec!["192.168.1.1".into()],
            ..host("aa:bb:cc:dd:ee:ff", down)
        };
        let mut l = live(vec![
            tick(T, vec![app(r"C:\a.exe", vec![device(Some("DNS"), 10)])]),
            tick(T + 1000, vec![app(r"C:\a.exe", vec![device(None, 10)])]),
        ]);
        l.select(Some(r"C:\a.exe".into()));
        let h = &l.view().hosts[0];
        assert_eq!(
            (
                h.device.as_deref(),
                h.maker.as_deref(),
                h.port.as_deref(),
                h.addrs.as_slice()
            ),
            (
                Some("Router"),
                Some("TP-Link"),
                Some("DNS"),
                ["192.168.1.1".to_owned()].as_slice()
            )
        );
        let merged = merge_ticks(&[
            tick(T, vec![app(r"C:\a.exe", vec![device(Some("DNS"), 10)])]),
            tick(T + 1000, vec![app(r"C:\a.exe", vec![device(None, 10)])]),
        ]);
        assert_eq!(merged[0].hosts[0].port.as_deref(), Some("DNS"));
    }

    #[test]
    fn a_gone_pick_falls_back_to_the_busiest() {
        let mut l = live(vec![tick(T, vec![app(r"C:\a.exe", vec![host("x", 10)])])]);
        l.select(Some(r"C:\gone.exe".into()));
        assert_eq!(l.view().selected.as_deref(), Some(r"C:\a.exe"));
    }

    #[test]
    fn kpis_add_live_seconds_to_history_and_count_now() {
        let mut l = live(vec![
            tick(T, vec![app(r"C:\a.exe", vec![host("x", 100)])]),
            tick(
                T + 1000,
                vec![
                    app(r"C:\a.exe", vec![host("x", 10), host("y", 5)]),
                    app(r"C:\b.exe", vec![host("x", 1)]),
                ],
            ),
        ]);
        l.set_today(vec![app(r"C:\a.exe", vec![host("x", 5000)])], T);
        let k = l.view().kpis;
        assert_eq!((k.down, k.up), (16, 1));
        assert_eq!((k.today_down, k.today_up), (5016, 501));
        assert_eq!((k.apps_now, k.hosts_now), (2, 2));
        assert_eq!(k.packets_per_min, Some(2 + 6));
    }

    #[test]
    fn no_packet_count_without_npcap() {
        let mut l = live(vec![tick(T, vec![])]);
        l.reset(false);
        l.push(tick(T, vec![]));
        assert_eq!(l.view().kpis.packets_per_min, None);
    }

    #[test]
    fn exe_names_only_for_real_paths() {
        assert_eq!(exe_of(r"C:\Windows\System32\curl.exe"), "curl.exe");
        assert_eq!(exe_of("System"), "");
        assert_eq!(exe_of("pid:42"), "");
    }

    #[test]
    fn recent_usage_merges_window_and_tracks_active_hosts() {
        let mut h1 = host("a.com", 10);
        h1.lat = Some(50.85);
        h1.lon = Some(4.35);
        let h2 = host("b.com", 20);
        let l = live(vec![
            tick(T, vec![app(r"C:\a.exe", vec![h1.clone()])]),
            tick(T + 1000, vec![app(r"C:\a.exe", vec![h2])]),
        ]);
        let merged = l.recent_usage(WINDOW);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].down, 30);
        assert_eq!(merged[0].hosts[0].host, "b.com");
        assert_eq!(merged[0].hosts[1].lat, Some(50.85));
        assert!(l.active_hosts(1).contains("b.com"));
        assert!(!l.active_hosts(1).contains("a.com"));
        assert!(l.active_hosts(2).contains("a.com"));
    }
}
