use serde::{Deserialize, Serialize};

/// Bumped on any breaking change to the messages below.
pub const PROTOCOL: u32 = 15;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ClientMsg {
    Hello {
        protocol: u32,
    },
    /// Answered by a `ServerMsg::Reply` with the same `id`, between ticks.
    Request {
        id: u32,
        request: Request,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ServerMsg {
    Welcome { protocol: u32, greeting: Greeting },
    Tick(Tick),
    Reply { id: u32, reply: Reply },
}

/// What the service tells each new client.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Greeting {
    /// Name and version, e.g. `parcel-service 0.1.0`.
    pub service: String,
    pub capture: Capture,
    /// The last few minutes of ticks, oldest first, so a new window starts with a full graph.
    pub recent: Vec<Tick>,
}

/// Which capture sources are running.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capture {
    pub npcap: bool,
    pub etw: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Request {
    /// History totals per app and host between two times (ms since the epoch); only `host`'s
    /// traffic when set.
    Usage {
        from: u64,
        to: u64,
        #[serde(default)]
        host: Option<String>,
    },
    /// Per-app totals for each local calendar day from `from` to `to` (days since 1970-01-01,
    /// both included); only `host`'s traffic when set.
    Daily {
        from: i64,
        to: i64,
        #[serde(default)]
        host: Option<String>,
    },
    /// One host's history: `step`-long bins from `from` to `to` (ms since the epoch; no bins
    /// when `step` is 0), its days from `days_from` to `days_to` (local day keys), all-time
    /// totals, addresses and ports.
    HostDetail {
        host: String,
        from: u64,
        to: u64,
        step: u64,
        days_from: i64,
        days_to: i64,
    },
    /// Per-app totals in `step`-long bins from `from` to `to` (ms since the epoch); hosts only
    /// for the app at `hosts_of`.
    Series {
        from: u64,
        to: u64,
        step: u64,
        hosts_of: Option<String>,
    },
    /// The data the settings sheet shows.
    Status,
    /// Starts a DB-IP check now; answered at once with the status (`geo_checking` set).
    UpdateGeo,
    /// Deletes recorded history from before local day `before` (days since 1970-01-01), all of
    /// it when `None`, then answers with the status.
    ClearHistory {
        #[serde(default)]
        before: Option<i64>,
    },
    /// What the history database holds, part by part.
    Storage,
    /// The cached favicon of a host's service (`YouTube`, `example.com`); a miss queues a fetch.
    Icon { service: String },
    /// Starts downloading the Npcap installer from npcap.com; answered at once with the status
    /// (`npcap.running` set). Poll `Status` until `npcap.installer` or `npcap.error` is set.
    FetchNpcap,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Reply {
    /// Busiest first; the `AppRate`s hold totals for the whole span.
    Usage {
        apps: Vec<AppRate>,
    },
    /// Days with traffic only, oldest first.
    Daily {
        days: Vec<DayUsage>,
    },
    /// Bins with traffic only, oldest first; each `at` is the bin's start.
    Series {
        bins: Vec<Tick>,
    },
    Status(Status),
    Storage(Storage),
    HostDetail(Box<HostDetail>),
    /// `None` when there is no icon (yet).
    Icon {
        icon: Option<Icon>,
    },
    Error {
        message: String,
    },
}

/// An image file as the site served it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Icon {
    /// `image/png`, `image/svg+xml`, ...
    pub mime: String,
    /// The file, base64.
    pub data: String,
}

/// One host's recorded history.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostDetail {
    /// Latest metadata, counts zero; `None` when history hasn't seen the host.
    pub host: Option<HostRate>,
    /// The asked bins with traffic, oldest first: this host's bytes per app (no hosts).
    pub bins: Vec<Tick>,
    /// The asked days with traffic, oldest first: this host's bytes per app.
    pub days: Vec<DayUsage>,
    pub all_down: u64,
    pub all_up: u64,
    /// First local day with traffic.
    pub first_day: Option<i64>,
    /// End of the last recorded minute (else hour) with traffic, ms since the epoch.
    pub last_seen: Option<u64>,
    /// Newest first, at most `HOST_ADDRS`.
    pub addrs: Vec<HostAddr>,
    /// Every address ever seen, listed or not.
    pub addr_count: u64,
    /// Busiest first, at most `HOST_PORTS`.
    pub ports: Vec<HostPort>,
}

/// Addresses and ports a `HostDetail` lists at most.
pub const HOST_ADDRS: usize = 16;
pub const HOST_PORTS: usize = 8;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostAddr {
    pub ip: String,
    /// Last seen, ms since the epoch.
    pub last: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostPort {
    /// `tcp` or `udp`.
    pub proto: String,
    pub port: u16,
    pub down: u64,
    pub up: u64,
}

/// One host's traffic through one remote address and service port (the lower of the flow's
/// two ports) over a second.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostEnd {
    pub host: String,
    pub ip: String,
    /// `tcp` or `udp`.
    pub proto: String,
    pub port: u16,
    pub down: u64,
    pub up: u64,
}

/// One local calendar day's traffic per app.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DayUsage {
    /// Days since 1970-01-01 in the local calendar.
    pub day: i64,
    /// Totals without hosts.
    pub apps: Vec<AppRate>,
}

/// The service's data: location files and history.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Month of the DB-IP files in use, `YYYY-MM`; `None` before the first download.
    pub geo_month: Option<String>,
    /// A DB-IP check or download is running.
    pub geo_checking: bool,
    /// Why the last DB-IP check failed.
    pub geo_error: Option<String>,
    /// The DB-IP download in progress: compressed bytes so far and in all (0 when unknown).
    pub geo_progress: Progress,
    /// Size of the history database on disk, write-ahead log included.
    pub history_bytes: u64,
    pub npcap: NpcapFetch,
}

/// The history database, part by part.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Storage {
    /// On disk, write-ahead log included (free pages and the log are in no part below).
    pub bytes: u64,
    pub day_bytes: u64,
    pub hour_bytes: u64,
    pub minute_bytes: u64,
    /// Apps, hosts, their addresses and ports.
    pub names_bytes: u64,
    /// Local days with traffic, and the first one (days since 1970-01-01).
    pub days: u64,
    pub first_day: Option<i64>,
    pub apps: u64,
    pub hosts: u64,
}

/// Bytes of a download.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

/// The Npcap installer download.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NpcapFetch {
    pub running: bool,
    pub progress: Progress,
    /// The downloaded installer, its signature checked.
    pub installer: Option<String>,
    pub error: Option<String>,
}

/// Traffic over one second, in bytes. (`AppRate` and `HostRate` also carry history totals.)
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Tick {
    /// End of the second, milliseconds since the Unix epoch.
    pub at: u64,
    pub down: u64,
    pub up: u64,
    /// Apps that moved data this second, busiest first.
    pub apps: Vec<AppRate>,
    /// Remote hosts' addresses and ports this second (loopback has none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ends: Vec<HostEnd>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRate {
    /// Executable path, the app's identity; empty for traffic with no known owner.
    pub path: String,
    pub name: String,
    pub down: u64,
    pub up: u64,
    /// Zero without Npcap: ETW reports calls, not packets.
    pub packets_down: u64,
    pub packets_up: u64,
    /// Remote hosts this app talked to this second, busiest first.
    pub hosts: Vec<HostRate>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostRate {
    /// Hostname from DNS or SNI, else the IP address.
    pub host: String,
    /// Brand (`YouTube`), else the registered domain, else (bare IP) the network's owner.
    pub service: Option<String>,
    /// Registered domain (the favicon comes from the service's home domain instead).
    pub domain: Option<String>,
    /// ISO 3166-1 alpha-2 country code.
    pub country: Option<String>,
    pub city: Option<String>,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lon: Option<f64>,
    pub asn: Option<u32>,
    /// AS organization, e.g. `Google LLC`.
    pub network: Option<String>,
    /// LAN and loopback rows: the device (`Router`, `Living Room`, `Sonos device`) or, for
    /// loopback, the app on the other end.
    #[serde(default)]
    pub device: Option<String>,
    /// LAN rows: the hardware maker, or `private MAC`; loopback rows: `This PC`.
    #[serde(default)]
    pub maker: Option<String>,
    /// LAN and loopback rows: the well-known port in use (`DNS`, `mDNS`).
    #[serde(default)]
    pub port: Option<String>,
    /// LAN and loopback rows: the device's addresses, IPv4 first.
    #[serde(default)]
    pub addrs: Vec<String>,
    pub down: u64,
    pub up: u64,
    pub packets_down: u64,
    pub packets_up: u64,
}
