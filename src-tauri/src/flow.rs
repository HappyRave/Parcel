use std::collections::{HashMap, HashSet};

use parcel_ipc::messages::{AppRate, HostRate};
use serde::{Deserialize, Serialize};

use crate::home::country_name;
use crate::live::{Range, app_colors, color_of};

const MAX_LEFT: usize = 7;
const MAX_RIGHT: usize = 8;
const OTHER_LEFT: &str = "__other_l";
const OTHER_RIGHT: &str = "__other_r";

/// Right-hand column grouping on the Flow tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowGroup {
    #[default]
    Services,
    Networks,
    Countries,
}

/// Byte direction sizing the ribbons.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowDir {
    #[default]
    Both,
    Down,
    Up,
}

impl FlowDir {
    fn value(self, down: u64, up: u64) -> u64 {
        match self {
            Self::Both => down + up,
            Self::Down => down,
            Self::Up => up,
        }
    }
}

/// Active selection in the Sankey (one ribbon, one app, or one target node).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FlowPick {
    Edge { app: String, target: String },
    App { app: String },
    Target { target: String },
}

/// Everything the Flow tab draws (`R8 F1` 2-column Sankey + host inspector).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowView {
    pub range: Range,
    pub group: FlowGroup,
    pub dir: FlowDir,
    pub total_down: u64,
    pub total_up: u64,
    pub app_count: usize,
    pub target_count: usize,
    pub left: Vec<FlowNode>,
    pub right: Vec<FlowNode>,
    pub edges: Vec<FlowEdge>,
    pub selected: Option<FlowDetail>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowNode {
    pub id: String,
    pub name: String,
    pub icon_key: Option<String>,
    pub color: Option<u8>,
    pub value: u64,
    pub down: u64,
    pub up: u64,
    pub is_other: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowEdge {
    pub from: String,
    pub to: String,
    pub color: Option<u8>,
    pub value: u64,
    pub down: u64,
    pub up: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowDetail {
    pub pick: FlowPick,
    pub left_label: String,
    pub left_icon: Option<String>,
    pub left_color: Option<u8>,
    pub right_label: String,
    pub right_icon: Option<String>,
    pub right_color: Option<u8>,
    pub down: u64,
    pub up: u64,
    pub packets: u64,
    pub hosts: Vec<FlowHostRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowHostRow {
    pub host: String,
    pub service: Option<String>,
    pub color: Option<u8>,
    pub country: Option<String>,
    pub city: Option<String>,
    pub app_name: String,
    pub network: Option<String>,
    /// LAN and loopback rows: see `HostRate`.
    pub device: Option<String>,
    pub maker: Option<String>,
    pub addrs: Vec<String>,
    pub packets: u64,
    pub down: u64,
    pub up: u64,
}

struct TargetKey {
    id: String,
    name: String,
    icon_key: Option<String>,
    color: Option<u8>,
}

fn target_of(group: FlowGroup, h: &HostRate) -> TargetKey {
    match group {
        FlowGroup::Services => {
            let name = h.service.as_deref().unwrap_or(h.host.as_str()).to_owned();
            TargetKey {
                id: name.clone(),
                icon_key: h.service.clone(),
                color: h.service.as_deref().and_then(color_of),
                name,
            }
        }
        FlowGroup::Networks => {
            let name = if h.service.as_deref() == Some("Local network") {
                "Local network".to_owned()
            } else {
                h.network
                    .clone()
                    .unwrap_or_else(|| "Unknown network".to_owned())
            };
            TargetKey {
                id: name.clone(),
                icon_key: None,
                color: color_of(&name),
                name,
            }
        }
        FlowGroup::Countries => match h.country.as_deref() {
            Some(code) => TargetKey {
                id: code.to_owned(),
                name: country_name(code).to_owned(),
                icon_key: Some(code.to_owned()),
                color: color_of(code),
            },
            None => {
                let label = if h.service.as_deref() == Some("Local network") {
                    "Local network"
                } else {
                    "Unlocated"
                };
                TargetKey {
                    id: label.to_owned(),
                    name: label.to_owned(),
                    icon_key: None,
                    color: None,
                }
            }
        },
    }
}

/// Builds the Flow tab's Sankey graph and right host inspector.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn build(
    range: Range,
    group: FlowGroup,
    dir: FlowDir,
    apps: &[AppRate],
    pick: Option<FlowPick>,
) -> FlowView {
    let colors = app_colors(apps.iter().map(|a| (a.path.as_str(), a.down, a.up)));

    struct RawItem<'a> {
        app: &'a AppRate,
        app_color: Option<u8>,
        host: &'a HostRate,
        target: TargetKey,
        value: u64,
    }

    let mut raw: Vec<RawItem<'_>> = Vec::new();
    let mut total_down = 0u64;
    let mut total_up = 0u64;
    let mut app_totals: HashMap<&str, (&str, Option<u8>, u64, u64, u64)> = HashMap::new();
    let mut target_totals: HashMap<String, (TargetKey, u64, u64, u64)> = HashMap::new();

    for app in apps {
        let app_color = colors.get(&app.path).copied().flatten();
        for h in &app.hosts {
            let value = dir.value(h.down, h.up);
            if value == 0 {
                continue;
            }
            total_down += h.down;
            total_up += h.up;
            let target = target_of(group, h);
            let a = app_totals.entry(app.path.as_str()).or_insert((
                app.name.as_str(),
                app_color,
                0,
                0,
                0,
            ));
            a.2 += value;
            a.3 += h.down;
            a.4 += h.up;

            let t = target_totals.entry(target.id.clone()).or_insert_with(|| {
                (
                    TargetKey {
                        id: target.id.clone(),
                        name: target.name.clone(),
                        icon_key: target.icon_key.clone(),
                        color: target.color,
                    },
                    0,
                    0,
                    0,
                )
            });
            t.1 += value;
            t.2 += h.down;
            t.3 += h.up;

            raw.push(RawItem {
                app,
                app_color,
                host: h,
                target,
                value,
            });
        }
    }

    let app_count = app_totals.len();
    let target_count = target_totals.len();

    let mut left_all: Vec<FlowNode> = app_totals
        .into_iter()
        .map(|(path, (name, color, value, down, up))| FlowNode {
            id: path.to_owned(),
            name: name.to_owned(),
            icon_key: (!path.is_empty()).then(|| path.to_owned()),
            color,
            value,
            down,
            up,
            is_other: false,
        })
        .collect();
    left_all.sort_by(|a, b| b.value.cmp(&a.value).then(a.name.cmp(&b.name)));

    let mut left = left_all.iter().take(MAX_LEFT).cloned().collect::<Vec<_>>();
    if left_all.len() > MAX_LEFT {
        let rest = &left_all[MAX_LEFT..];
        left.push(FlowNode {
            id: OTHER_LEFT.to_owned(),
            name: format!("other ({})", rest.len()),
            icon_key: None,
            color: None,
            value: rest.iter().map(|n| n.value).sum(),
            down: rest.iter().map(|n| n.down).sum(),
            up: rest.iter().map(|n| n.up).sum(),
            is_other: true,
        });
    }

    let mut right_all: Vec<FlowNode> = target_totals
        .into_values()
        .map(|(t, value, down, up)| FlowNode {
            id: t.id,
            name: t.name,
            icon_key: t.icon_key,
            color: t.color,
            value,
            down,
            up,
            is_other: false,
        })
        .collect();
    right_all.sort_by(|a, b| b.value.cmp(&a.value).then(a.name.cmp(&b.name)));

    let mut right = right_all
        .iter()
        .take(MAX_RIGHT)
        .cloned()
        .collect::<Vec<_>>();
    if right_all.len() > MAX_RIGHT {
        let rest = &right_all[MAX_RIGHT..];
        right.push(FlowNode {
            id: OTHER_RIGHT.to_owned(),
            name: format!("other ({})", rest.len()),
            icon_key: None,
            color: None,
            value: rest.iter().map(|n| n.value).sum(),
            down: rest.iter().map(|n| n.down).sum(),
            up: rest.iter().map(|n| n.up).sum(),
            is_other: true,
        });
    }

    let left_ids: HashSet<&str> = left.iter().map(|n| n.id.as_str()).collect();
    let right_ids: HashSet<&str> = right.iter().map(|n| n.id.as_str()).collect();

    let mut edge_acc: HashMap<(String, String), FlowEdge> = HashMap::new();
    for item in &raw {
        let from = if left_ids.contains(item.app.path.as_str()) {
            item.app.path.clone()
        } else {
            OTHER_LEFT.to_owned()
        };
        let to = if right_ids.contains(item.target.id.as_str()) {
            item.target.id.clone()
        } else {
            OTHER_RIGHT.to_owned()
        };
        let color = if from == OTHER_LEFT {
            None
        } else {
            item.app_color
        };
        let e = edge_acc
            .entry((from.clone(), to.clone()))
            .or_insert_with(|| FlowEdge {
                from,
                to,
                color,
                value: 0,
                down: 0,
                up: 0,
            });
        e.value += item.value;
        e.down += item.host.down;
        e.up += item.host.up;
    }

    let mut edges: Vec<FlowEdge> = edge_acc.into_values().collect();
    edges.sort_by(|a, b| {
        b.value
            .cmp(&a.value)
            .then(a.from.cmp(&b.from))
            .then(a.to.cmp(&b.to))
    });

    let valid_pick = pick.filter(|p| match p {
        FlowPick::Edge { app, target } => edges.iter().any(|e| &e.from == app && &e.to == target),
        FlowPick::App { app } => left_ids.contains(app.as_str()),
        FlowPick::Target { target } => right_ids.contains(target.as_str()),
    });
    let active_pick = valid_pick.or_else(|| {
        edges.first().map(|e| FlowPick::Edge {
            app: e.from.clone(),
            target: e.to.clone(),
        })
    });

    let selected = active_pick.map(|p| {
        let left_map: HashMap<&str, &FlowNode> = left.iter().map(|n| (n.id.as_str(), n)).collect();
        let right_map: HashMap<&str, &FlowNode> =
            right.iter().map(|n| (n.id.as_str(), n)).collect();
        let matches = |from: &str, to: &str| -> bool {
            let f = if left_ids.contains(from) {
                from
            } else {
                OTHER_LEFT
            };
            let t = if right_ids.contains(to) {
                to
            } else {
                OTHER_RIGHT
            };
            match &p {
                FlowPick::Edge { app, target } => f == app && t == target,
                FlowPick::App { app } => f == app,
                FlowPick::Target { target } => t == target,
            }
        };

        let mut merged_hosts: HashMap<(String, String), FlowHostRow> = HashMap::new();
        let mut down = 0u64;
        let mut up = 0u64;
        let mut packets = 0u64;

        for item in &raw {
            if !matches(&item.app.path, &item.target.id) {
                continue;
            }
            let pk = item.host.packets_down + item.host.packets_up;
            down += item.host.down;
            up += item.host.up;
            packets += pk;
            let k = (item.app.name.clone(), item.host.host.clone());
            let row = merged_hosts.entry(k).or_insert_with(|| FlowHostRow {
                host: item.host.host.clone(),
                service: item.host.service.clone(),
                color: item.host.service.as_deref().and_then(color_of),
                country: item.host.country.clone(),
                city: item.host.city.clone(),
                app_name: item.app.name.clone(),
                network: item.host.network.clone(),
                device: item.host.device.clone(),
                maker: item.host.maker.clone(),
                addrs: item.host.addrs.clone(),
                packets: 0,
                down: 0,
                up: 0,
            });
            row.packets += pk;
            row.down += item.host.down;
            row.up += item.host.up;
        }

        let mut hosts: Vec<FlowHostRow> = merged_hosts.into_values().collect();
        hosts.sort_by(|a, b| {
            dir.value(b.down, b.up)
                .cmp(&dir.value(a.down, a.up))
                .then(a.host.cmp(&b.host))
        });

        let (left_label, left_icon, left_color, right_label, right_icon, right_color) = match &p {
            FlowPick::Edge { app, target } => {
                let ln = left_map.get(app.as_str());
                let rn = right_map.get(target.as_str());
                (
                    ln.map_or_else(|| app.clone(), |n| n.name.clone()),
                    ln.and_then(|n| n.icon_key.clone()),
                    ln.and_then(|n| n.color),
                    rn.map_or_else(|| target.clone(), |n| n.name.clone()),
                    rn.and_then(|n| n.icon_key.clone()),
                    rn.and_then(|n| n.color),
                )
            }
            FlowPick::App { app } => {
                let ln = left_map.get(app.as_str());
                let n_targets = edges.iter().filter(|e| &e.from == app).count();
                (
                    ln.map_or_else(|| app.clone(), |n| n.name.clone()),
                    ln.and_then(|n| n.icon_key.clone()),
                    ln.and_then(|n| n.color),
                    format!("{n_targets} {}", group_noun(group, n_targets)),
                    None,
                    None,
                )
            }
            FlowPick::Target { target } => {
                let rn = right_map.get(target.as_str());
                let n_apps = edges.iter().filter(|e| &e.to == target).count();
                (
                    format!("{n_apps} {}", if n_apps == 1 { "app" } else { "apps" }),
                    None,
                    None,
                    rn.map_or_else(|| target.clone(), |n| n.name.clone()),
                    rn.and_then(|n| n.icon_key.clone()),
                    rn.and_then(|n| n.color),
                )
            }
        };

        FlowDetail {
            pick: p,
            left_label,
            left_icon,
            left_color,
            right_label,
            right_icon,
            right_color,
            down,
            up,
            packets,
            hosts,
        }
    });

    FlowView {
        range,
        group,
        dir,
        total_down,
        total_up,
        app_count,
        target_count,
        left,
        right,
        edges,
        selected,
    }
}

fn group_noun(group: FlowGroup, count: usize) -> &'static str {
    match (group, count) {
        (FlowGroup::Services, 1) => "service",
        (FlowGroup::Services, _) => "services",
        (FlowGroup::Networks, 1) => "network",
        (FlowGroup::Networks, _) => "networks",
        (FlowGroup::Countries, 1) => "country",
        (FlowGroup::Countries, _) => "countries",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(
        name: &str,
        svc: Option<&str>,
        cc: Option<&str>,
        net: Option<&str>,
        down: u64,
        up: u64,
    ) -> HostRate {
        HostRate {
            host: name.into(),
            service: svc.map(str::to_owned),
            country: cc.map(str::to_owned),
            network: net.map(str::to_owned),
            down,
            up,
            packets_down: 5,
            packets_up: 1,
            ..HostRate::default()
        }
    }

    fn app(path: &str, name: &str, hosts: Vec<HostRate>) -> AppRate {
        AppRate {
            path: path.into(),
            name: name.into(),
            down: hosts.iter().map(|h| h.down).sum(),
            up: hosts.iter().map(|h| h.up).sum(),
            hosts,
            ..AppRate::default()
        }
    }

    #[test]
    fn groups_services_networks_and_countries() {
        let apps = vec![app(
            r"C:\chrome.exe",
            "Chrome",
            vec![
                host(
                    "yt.googlevideo.com",
                    Some("YouTube"),
                    Some("US"),
                    Some("Google LLC"),
                    500,
                    20,
                ),
                host(
                    "gh.assets.com",
                    Some("GitHub"),
                    Some("NL"),
                    Some("Fastly, Inc."),
                    200,
                    10,
                ),
            ],
        )];
        let svc = build(Range::Hour, FlowGroup::Services, FlowDir::Both, &apps, None);
        assert_eq!(svc.right.len(), 2);
        assert_eq!(svc.right[0].name, "YouTube");
        assert_eq!(
            svc.selected.as_ref().unwrap().pick,
            FlowPick::Edge {
                app: r"C:\chrome.exe".into(),
                target: "YouTube".into()
            }
        );

        let net = build(Range::Hour, FlowGroup::Networks, FlowDir::Both, &apps, None);
        assert_eq!(net.right[0].name, "Google LLC");
        assert_eq!(net.right[1].name, "Fastly, Inc.");

        let ctry = build(
            Range::Hour,
            FlowGroup::Countries,
            FlowDir::Both,
            &apps,
            None,
        );
        assert_eq!(ctry.right[0].name, "United States");
        assert_eq!(ctry.right[0].icon_key.as_deref(), Some("US"));
    }

    #[test]
    fn direction_filters_and_sorts_by_chosen_direction() {
        let apps = vec![
            app(
                r"C:\down.exe",
                "Downloader",
                vec![host("a.com", Some("A"), Some("US"), Some("NetA"), 1000, 0)],
            ),
            app(
                r"C:\up.exe",
                "Uploader",
                vec![host("b.com", Some("B"), Some("US"), Some("NetB"), 5, 900)],
            ),
        ];
        let up = build(
            Range::Minutes5,
            FlowGroup::Services,
            FlowDir::Up,
            &apps,
            None,
        );
        assert_eq!(up.left.len(), 1);
        assert_eq!(up.left[0].name, "Uploader");
    }

    #[test]
    fn folds_tail_into_other_and_supports_node_pick() {
        let apps: Vec<AppRate> = (0..10)
            .map(|k| {
                app(
                    &format!(r"C:\app{k}.exe"),
                    &format!("App {k}"),
                    vec![host(
                        &format!("h{k}.com"),
                        Some(&format!("Svc {k}")),
                        Some("US"),
                        Some("Net"),
                        1000 - k * 50,
                        10,
                    )],
                )
            })
            .collect();
        let v = build(
            Range::Hour,
            FlowGroup::Services,
            FlowDir::Both,
            &apps,
            Some(FlowPick::Target {
                target: OTHER_RIGHT.into(),
            }),
        );
        assert_eq!(v.left.len(), MAX_LEFT + 1);
        assert_eq!(v.left.last().unwrap().name, "other (3)");
        assert_eq!(v.right.len(), MAX_RIGHT + 1);
        assert_eq!(v.right.last().unwrap().name, "other (2)");
        assert_eq!(v.selected.unwrap().hosts.len(), 2);
    }

    #[test]
    fn empty_traffic_returns_no_selection() {
        let v = build(
            Range::Minutes5,
            FlowGroup::Services,
            FlowDir::Both,
            &[],
            None,
        );
        assert!(v.left.is_empty());
        assert!(v.right.is_empty());
        assert!(v.edges.is_empty());
        assert!(v.selected.is_none());
    }
}
