use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::IpAddr;

use parcel_ipc::messages::{AppRate, HostRate};
use serde::Serialize;

use crate::home::{HomeLocation, country_name};
use crate::live::{Range, app_colors, color_of};

/// Everything the Map tab draws (`R8 A1` atlas rail).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapView {
    pub range: Range,
    pub down_rate: u64,
    pub up_rate: u64,
    pub home: HomeLocation,
    pub home_auto: bool,
    pub apps: Vec<MapAppOption>,
    pub cities: Vec<CityNode>,
    pub countries: Vec<CountryGroup>,
    pub local: HostBucket,
    pub unlocated: HostBucket,
    pub max_distance_km: Option<u32>,
    pub remote_hosts: usize,
    pub country_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapAppOption {
    pub path: String,
    pub name: String,
    pub color: Option<u8>,
}

/// One remote city plotted on the map.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CityNode {
    pub country: String,
    pub city: String,
    pub lat: f64,
    pub lon: f64,
    pub down: u64,
    pub up: u64,
    pub packets: u64,
    pub host_count: usize,
    pub distance_km: u32,
    /// True when a host in this city moved bytes in the most recent ticks (`5m` live parcels).
    pub active: bool,
}

/// One country row in the right rail plus its hosts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CountryGroup {
    pub code: String,
    pub name: String,
    pub down: u64,
    pub up: u64,
    pub packets: u64,
    pub services: Vec<String>,
    pub hosts: Vec<MapHostRow>,
}

/// Pinned LAN or unlocated bucket at the bottom of the right rail.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostBucket {
    pub down: u64,
    pub up: u64,
    pub hosts: Vec<MapHostRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapHostRow {
    pub host: String,
    pub service: Option<String>,
    pub color: Option<u8>,
    pub country: Option<String>,
    pub city: Option<String>,
    pub app_path: String,
    pub app_name: String,
    pub app_color: Option<u8>,
    pub asn: Option<u32>,
    pub network: Option<String>,
    pub packets: u64,
    pub down: u64,
    pub up: u64,
}

/// Great-circle distance in kilometres using the spherical law of haversines.
#[must_use]
pub fn distance_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> u32 {
    const EARTH_KM: f64 = 6371.0;
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().clamp(0.0, 1.0).asin();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        (EARTH_KM * c).round() as u32
    }
}

fn is_local_host(h: &HostRate) -> bool {
    if h.service.as_deref() == Some("Local network") {
        return true;
    }
    if h.country.is_some() {
        return false;
    }
    h.host.parse::<IpAddr>().is_ok_and(|ip| match ip {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.is_unspecified()
        }
        IpAddr::V6(v6) => {
            let head = v6.segments()[0];
            v6.is_loopback()
                || v6.is_multicast()
                || v6.is_unspecified()
                || head & 0xffc0 == 0xfe80
                || head & 0xfe00 == 0xfc00
        }
    })
}

fn host_row(app: &AppRate, app_color: Option<u8>, h: &HostRate) -> MapHostRow {
    MapHostRow {
        host: h.host.clone(),
        service: h.service.clone(),
        color: h.service.as_deref().and_then(color_of),
        country: h.country.clone(),
        city: h.city.clone(),
        app_path: app.path.clone(),
        app_name: app.name.clone(),
        app_color,
        asn: h.asn,
        network: h.network.clone(),
        packets: h.packets_down + h.packets_up,
        down: h.down,
        up: h.up,
    }
}

fn sort_host_rows(rows: &mut [MapHostRow]) {
    rows.sort_by(|a, b| {
        (b.down + b.up)
            .cmp(&(a.down + a.up))
            .then(a.host.cmp(&b.host))
            .then(a.app_name.cmp(&b.app_name))
    });
}

/// Builds the Map tab's state from merged app/host usage over `range`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn build(
    range: Range,
    apps: &[AppRate],
    active_hosts: &HashSet<String>,
    app_filter: Option<&str>,
    home: HomeLocation,
    home_auto: bool,
    (down_rate, up_rate): (u64, u64),
) -> MapView {
    let colors = app_colors(apps.iter().map(|a| (a.path.as_str(), a.down, a.up)));
    let app_options = apps
        .iter()
        .map(|a| MapAppOption {
            path: a.path.clone(),
            name: a.name.clone(),
            color: colors.get(&a.path).copied().flatten(),
        })
        .collect();

    struct CityAcc {
        country: String,
        city: String,
        lat: f64,
        lon: f64,
        down: u64,
        up: u64,
        packets: u64,
        hosts: HashSet<String>,
        active: bool,
    }
    struct CountryAcc {
        code: String,
        down: u64,
        up: u64,
        packets: u64,
        services: HashMap<String, u64>,
        hosts: Vec<MapHostRow>,
    }

    let mut cities: HashMap<(String, String), CityAcc> = HashMap::new();
    let mut countries: HashMap<String, CountryAcc> = HashMap::new();
    let mut local = HostBucket::default();
    let mut unlocated = HostBucket::default();
    let mut remote_hosts: HashSet<String> = HashSet::new();

    for app in apps {
        if app_filter.is_some_and(|p| p != app.path) {
            continue;
        }
        let app_color = colors.get(&app.path).copied().flatten();
        for h in &app.hosts {
            let packets = h.packets_down + h.packets_up;
            let row = host_row(app, app_color, h);
            if is_local_host(h) {
                local.down += h.down;
                local.up += h.up;
                local.hosts.push(row);
                continue;
            }
            remote_hosts.insert(h.host.clone());
            let Some(code) = h.country.as_ref() else {
                unlocated.down += h.down;
                unlocated.up += h.up;
                unlocated.hosts.push(row);
                continue;
            };
            let c_entry = countries.entry(code.clone()).or_insert_with(|| CountryAcc {
                code: code.clone(),
                down: 0,
                up: 0,
                packets: 0,
                services: HashMap::new(),
                hosts: Vec::new(),
            });
            c_entry.down += h.down;
            c_entry.up += h.up;
            c_entry.packets += packets;
            let svc_label = h.service.as_deref().unwrap_or(h.host.as_str());
            *c_entry.services.entry(svc_label.to_owned()).or_default() += h.down + h.up;
            c_entry.hosts.push(row);

            if let (Some(lat), Some(lon)) = (h.lat, h.lon) {
                let city_name = h
                    .city
                    .clone()
                    .unwrap_or_else(|| country_name(code).to_owned());
                let key = (code.clone(), city_name.clone());
                let entry = cities.entry(key).or_insert_with(|| CityAcc {
                    country: code.clone(),
                    city: city_name,
                    lat,
                    lon,
                    down: 0,
                    up: 0,
                    packets: 0,
                    hosts: HashSet::new(),
                    active: false,
                });
                entry.down += h.down;
                entry.up += h.up;
                entry.packets += packets;
                entry.hosts.insert(h.host.clone());
                if range == Range::Minutes5 && active_hosts.contains(&h.host) {
                    entry.active = true;
                }
            }
        }
    }

    sort_host_rows(&mut local.hosts);
    sort_host_rows(&mut unlocated.hosts);

    let mut city_nodes: Vec<CityNode> = cities
        .into_values()
        .map(|c| CityNode {
            distance_km: distance_km(home.lat, home.lon, c.lat, c.lon),
            country: c.country,
            city: c.city,
            lat: c.lat,
            lon: c.lon,
            down: c.down,
            up: c.up,
            packets: c.packets,
            host_count: c.hosts.len(),
            active: c.active,
        })
        .collect();
    city_nodes.sort_by(|a, b| {
        (b.down + b.up)
            .cmp(&(a.down + a.up))
            .then(a.city.cmp(&b.city))
    });

    let max_distance_km = city_nodes.iter().map(|c| c.distance_km).max();

    let mut country_groups: Vec<CountryGroup> = countries
        .into_values()
        .map(|mut c| {
            let mut svcs: Vec<(String, u64)> = c.services.into_iter().collect();
            svcs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let services = svcs.into_iter().take(4).map(|(s, _)| s).collect();
            sort_host_rows(&mut c.hosts);
            CountryGroup {
                name: country_name(&c.code).to_owned(),
                code: c.code,
                down: c.down,
                up: c.up,
                packets: c.packets,
                services,
                hosts: c.hosts,
            }
        })
        .collect();
    country_groups.sort_by(|a, b| {
        (b.down + b.up)
            .cmp(&(a.down + a.up))
            .then(a.name.cmp(&b.name))
    });

    let unique_countries: BTreeSet<&str> = country_groups.iter().map(|c| c.code.as_str()).collect();

    MapView {
        range,
        down_rate,
        up_rate,
        home,
        home_auto,
        apps: app_options,
        cities: city_nodes,
        country_count: unique_countries.len(),
        countries: country_groups,
        local,
        unlocated,
        max_distance_km,
        remote_hosts: remote_hosts.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> HomeLocation {
        HomeLocation {
            label: "Brussels".into(),
            country: "BE".into(),
            lat: 50.85,
            lon: 4.35,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn host(
        name: &str,
        service: Option<&str>,
        cc: Option<&str>,
        city: Option<&str>,
        lat: Option<f64>,
        lon: Option<f64>,
        down: u64,
        up: u64,
    ) -> HostRate {
        HostRate {
            host: name.into(),
            service: service.map(str::to_owned),
            country: cc.map(str::to_owned),
            city: city.map(str::to_owned),
            lat,
            lon,
            down,
            up,
            packets_down: 10,
            packets_up: 2,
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
    fn haversine_distance_matches_known_route() {
        // Brussels -> New York is ~5,885 km.
        let km = distance_km(50.85, 4.35, 40.71, -74.01);
        assert!((5800..=5950).contains(&km), "{km}");
        assert_eq!(distance_km(50.85, 4.35, 50.85, 4.35), 0);
    }

    #[test]
    fn groups_countries_cities_local_and_unlocated() {
        let apps = vec![
            app(
                r"C:\chrome.exe",
                "Chrome",
                vec![
                    host(
                        "a.googlevideo.com",
                        Some("YouTube"),
                        Some("US"),
                        Some("Ashburn"),
                        Some(39.04),
                        Some(-77.49),
                        500,
                        10,
                    ),
                    host(
                        "b.github.com",
                        Some("GitHub"),
                        Some("NL"),
                        Some("Amsterdam"),
                        Some(52.37),
                        Some(4.90),
                        200,
                        5,
                    ),
                    host(
                        "192.168.1.1",
                        Some("Local network"),
                        None,
                        None,
                        None,
                        None,
                        30,
                        4,
                    ),
                    host("1.2.3.4", Some("Fastly"), None, None, None, None, 15, 1),
                ],
            ),
            app(
                r"C:\steam.exe",
                "Steam",
                vec![host(
                    "ams.steam.com",
                    Some("Steam"),
                    Some("NL"),
                    Some("Amsterdam"),
                    Some(52.37),
                    Some(4.90),
                    150,
                    5,
                )],
            ),
        ];
        let active = HashSet::from(["a.googlevideo.com".to_owned()]);
        let view = build(
            Range::Minutes5,
            &apps,
            &active,
            None,
            home(),
            true,
            (100, 10),
        );
        assert_eq!(view.country_count, 2);
        assert_eq!(view.remote_hosts, 4);
        assert_eq!(view.countries[0].code, "US");
        assert_eq!(view.countries[1].code, "NL");
        assert_eq!(view.countries[1].down, 350);
        assert_eq!(view.cities[0].city, "Ashburn");
        assert!(view.cities[0].active);
        assert!(!view.cities[1].active);
        assert_eq!(view.cities[1].host_count, 2);
        assert_eq!(view.local.down, 30);
        assert_eq!(view.unlocated.down, 15);
        assert!(view.max_distance_km.is_some_and(|d| d > 6000));
    }

    #[test]
    fn app_filter_narrows_map_while_keeping_app_options() {
        let apps = vec![
            app(
                r"C:\chrome.exe",
                "Chrome",
                vec![host(
                    "a.com",
                    Some("YouTube"),
                    Some("US"),
                    Some("Ashburn"),
                    Some(39.04),
                    Some(-77.49),
                    500,
                    10,
                )],
            ),
            app(
                r"C:\steam.exe",
                "Steam",
                vec![host(
                    "b.com",
                    Some("Steam"),
                    Some("NL"),
                    Some("Amsterdam"),
                    Some(52.37),
                    Some(4.90),
                    200,
                    5,
                )],
            ),
        ];
        let view = build(
            Range::Hour,
            &apps,
            &HashSet::new(),
            Some(r"C:\steam.exe"),
            home(),
            false,
            (0, 0),
        );
        assert_eq!(view.apps.len(), 2);
        assert_eq!(view.countries.len(), 1);
        assert_eq!(view.countries[0].code, "NL");
    }
}
