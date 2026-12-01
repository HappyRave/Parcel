use std::collections::HashMap;
use std::path::Path;

use parcel_ipc::messages::{
    AppRate, DayUsage, HOST_ADDRS, HOST_PORTS, HostAddr, HostDetail, HostPort, HostRate, Storage,
    Tick,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

/// Minute rows are kept this long, hour rows `HOUR_KEEP`; day rows forever.
const MINUTE_KEEP: i64 = 24 * 60;
const HOUR_KEEP: i64 = 30 * 24;

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 3_600_000;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS apps (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS hosts (
    id INTEGER PRIMARY KEY,
    host TEXT NOT NULL UNIQUE,
    service TEXT, domain TEXT, country TEXT, city TEXT, lat REAL, lon REAL, asn INTEGER, network TEXT,
    device TEXT, maker TEXT, port TEXT, addrs TEXT
);
CREATE TABLE IF NOT EXISTS minute (
    t INTEGER NOT NULL, app INTEGER NOT NULL, host INTEGER NOT NULL,
    down INTEGER NOT NULL, up INTEGER NOT NULL, pdown INTEGER NOT NULL, pup INTEGER NOT NULL,
    PRIMARY KEY (t, app, host)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS hour (
    t INTEGER NOT NULL, app INTEGER NOT NULL, host INTEGER NOT NULL,
    down INTEGER NOT NULL, up INTEGER NOT NULL, pdown INTEGER NOT NULL, pup INTEGER NOT NULL,
    PRIMARY KEY (t, app, host)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS day (
    t INTEGER NOT NULL, app INTEGER NOT NULL, host INTEGER NOT NULL,
    down INTEGER NOT NULL, up INTEGER NOT NULL, pdown INTEGER NOT NULL, pup INTEGER NOT NULL,
    PRIMARY KEY (t, app, host)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS day_by_host ON day (host, t);
CREATE TABLE IF NOT EXISTS host_addr (
    host INTEGER NOT NULL, ip TEXT NOT NULL, last INTEGER NOT NULL,
    PRIMARY KEY (host, ip)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS host_port (
    host INTEGER NOT NULL, proto TEXT NOT NULL, port INTEGER NOT NULL,
    down INTEGER NOT NULL, up INTEGER NOT NULL,
    PRIMARY KEY (host, proto, port)
) WITHOUT ROWID;
";

/// A host's addresses and ports over a minute: `(host, ip, proto, port)` → `(down, up)`.
pub type Ends = HashMap<(String, String, String, u16), (u64, u64)>;

/// The local UTC offset in seconds right now; UTC when the OS won't say.
#[must_use]
pub fn local_offset() -> i64 {
    time::UtcOffset::current_local_offset().map_or(0, |o| i64::from(o.whole_seconds()))
}

/// Local calendar day (days since 1970-01-01) of `at_ms`, for a UTC offset in seconds.
#[must_use]
pub fn day_key(at_ms: u64, offset: i64) -> i64 {
    (i64::try_from(at_ms / 1000).unwrap_or(i64::MAX) + offset).div_euclid(86_400)
}

fn key(at_ms: u64, unit_ms: u64) -> i64 {
    i64::try_from(at_ms / unit_ms).unwrap_or(i64::MAX)
}

fn int(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// History in SQLite: traffic totals per app and remote host, per minute (24 h), hour (30 days)
/// and local day (forever). Never individual packets.
pub struct Store {
    db: Connection,
}

impl Store {
    /// Opens (creating if needed) the database the service writes.
    ///
    /// # Errors
    /// When the file can't be opened or its schema created.
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::init(Connection::open(path)?)
    }

    /// Opens an existing database read-only, for answering queries beside the writer.
    ///
    /// # Errors
    /// When the file can't be opened.
    pub fn open_read(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Ok(Self { db })
    }

    /// # Errors
    /// Never in practice; SQLite's in-memory database.
    pub fn open_in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> rusqlite::Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.execute_batch(SCHEMA)?;
        Self::migrate(&db)?;
        Ok(Self { db })
    }

    fn migrate(db: &Connection) -> rusqlite::Result<()> {
        let mut stmt = db.prepare("PRAGMA table_info(hosts)")?;
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get(1))?
            .collect::<rusqlite::Result<_>>()?;
        for (col, kind) in [
            ("lat", "REAL"),
            ("lon", "REAL"),
            ("device", "TEXT"),
            ("maker", "TEXT"),
            ("port", "TEXT"),
            ("addrs", "TEXT"),
        ] {
            if !cols.iter().any(|c| c == col) {
                db.execute(&format!("ALTER TABLE hosts ADD COLUMN {col} {kind}"), [])?;
            }
        }
        Ok(())
    }

    /// Adds one minute's totals (`apps`, all ending in minute `at_ms`) to every resolution, and
    /// its hosts' addresses and ports (`ends`, hosts unknown to `apps` skipped).
    ///
    /// # Errors
    /// On any SQLite failure; nothing of the minute is written then.
    pub fn add(
        &mut self,
        at_ms: u64,
        offset: i64,
        apps: &[AppRate],
        ends: &Ends,
    ) -> rusqlite::Result<()> {
        let keys = [
            ("minute", key(at_ms, MINUTE_MS)),
            ("hour", key(at_ms, HOUR_MS)),
            ("day", day_key(at_ms, offset)),
        ];
        let tx = self.db.transaction()?;
        {
            let mut app_id = tx.prepare_cached(
                "INSERT INTO apps (path, name) VALUES (?1, ?2)
                 ON CONFLICT (path) DO UPDATE SET name = excluded.name RETURNING id",
            )?;
            let mut host_id = tx.prepare_cached(
                "INSERT INTO hosts (host, service, domain, country, city, lat, lon, asn, network,
                   device, maker, port, addrs)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT (host) DO UPDATE SET service = excluded.service,
                   domain = excluded.domain, country = excluded.country, city = excluded.city,
                   lat = COALESCE(excluded.lat, lat), lon = COALESCE(excluded.lon, lon),
                   asn = excluded.asn, network = excluded.network, device = excluded.device,
                   maker = excluded.maker, port = COALESCE(excluded.port, port),
                   addrs = excluded.addrs
                 RETURNING id",
            )?;
            for app in apps {
                let a: i64 = app_id.query_row(params![app.path, app.name], |r| r.get(0))?;
                for h in &app.hosts {
                    let hid: i64 = host_id.query_row(
                        params![
                            h.host,
                            h.service,
                            h.domain,
                            h.country,
                            h.city,
                            h.lat,
                            h.lon,
                            h.asn,
                            h.network,
                            h.device,
                            h.maker,
                            h.port,
                            (!h.addrs.is_empty()).then(|| h.addrs.join(" ")),
                        ],
                        |r| r.get(0),
                    )?;
                    for (table, t) in keys {
                        tx.prepare_cached(&format!(
                            "INSERT INTO {table} (t, app, host, down, up, pdown, pup)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                             ON CONFLICT (t, app, host) DO UPDATE SET
                               down = down + excluded.down, up = up + excluded.up,
                               pdown = pdown + excluded.pdown, pup = pup + excluded.pup"
                        ))?
                        .execute(params![
                            t,
                            a,
                            hid,
                            int(h.down),
                            int(h.up),
                            int(h.packets_down),
                            int(h.packets_up)
                        ])?;
                    }
                }
            }
            let mut find = tx.prepare_cached("SELECT id FROM hosts WHERE host = ?1")?;
            let mut addr = tx.prepare_cached(
                "INSERT INTO host_addr (host, ip, last) VALUES (?1, ?2, ?3)
                 ON CONFLICT (host, ip) DO UPDATE SET last = MAX(last, excluded.last)",
            )?;
            let mut port = tx.prepare_cached(
                "INSERT INTO host_port (host, proto, port, down, up) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (host, proto, port) DO UPDATE SET
                   down = down + excluded.down, up = up + excluded.up",
            )?;
            for ((host, ip, proto, p), (down, up)) in ends {
                let Some(hid) = find.query_row([host], |r| r.get::<_, i64>(0)).optional()? else {
                    continue;
                };
                addr.execute(params![hid, ip, int(at_ms)])?;
                port.execute(params![hid, proto, p, int(*down), int(*up)])?;
            }
        }
        tx.commit()
    }

    /// Drops minute rows older than 24 h and hour rows older than 30 days, as of `now_ms`.
    ///
    /// # Errors
    /// On any SQLite failure.
    pub fn prune(&self, now_ms: u64) -> rusqlite::Result<()> {
        self.db.execute(
            "DELETE FROM minute WHERE t < ?1",
            [key(now_ms, MINUTE_MS) - MINUTE_KEEP],
        )?;
        self.db.execute(
            "DELETE FROM hour WHERE t < ?1",
            [key(now_ms, HOUR_MS) - HOUR_KEEP],
        )?;
        Ok(())
    }

    /// Deletes every row, then shrinks the file and its write-ahead log.
    ///
    /// # Errors
    /// On any SQLite failure.
    pub fn clear(&self) -> rusqlite::Result<()> {
        self.db.execute_batch(
            "BEGIN;
             DELETE FROM minute; DELETE FROM hour; DELETE FROM day;
             DELETE FROM apps; DELETE FROM hosts; DELETE FROM host_addr; DELETE FROM host_port;
             COMMIT;
             VACUUM;",
        )?;
        self.shrink()
    }

    /// Deletes every row from before local day `before` (local midnight for a UTC offset in
    /// seconds), then the apps and hosts no row still names, and shrinks the file.
    ///
    /// # Errors
    /// On any SQLite failure.
    pub fn trim(&self, before: i64, offset: i64) -> rusqlite::Result<()> {
        let ms = (before * 86_400 - offset).max(0) * 1000;
        let tx = self.db.unchecked_transaction()?;
        tx.execute("DELETE FROM day WHERE t < ?1", [before])?;
        tx.execute("DELETE FROM hour WHERE t < ?1", [ms / 3_600_000])?;
        tx.execute("DELETE FROM minute WHERE t < ?1", [ms / 60_000])?;
        tx.execute("DELETE FROM host_addr WHERE last < ?1", [ms])?;
        tx.execute_batch(
            "DELETE FROM hosts WHERE id NOT IN
               (SELECT host FROM day UNION SELECT host FROM hour UNION SELECT host FROM minute);
             DELETE FROM apps WHERE id NOT IN
               (SELECT app FROM day UNION SELECT app FROM hour UNION SELECT app FROM minute);
             DELETE FROM host_addr WHERE host NOT IN (SELECT id FROM hosts);
             DELETE FROM host_port WHERE host NOT IN (SELECT id FROM hosts);",
        )?;
        tx.commit()?;
        self.db.execute_batch("VACUUM")?;
        self.shrink()
    }

    fn shrink(&self) -> rusqlite::Result<()> {
        self.db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
    }

    /// What the history holds and the bytes each part takes inside the file (`bytes` left 0:
    /// the file's size is the caller's).
    ///
    /// # Errors
    /// On any SQLite failure.
    pub fn storage(&self) -> rusqlite::Result<Storage> {
        let mut s = Storage::default();
        let mut stmt = self
            .db
            .prepare("SELECT name, SUM(pgsize) FROM dbstat GROUP BY name")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let name: String = r.get(0)?;
            let size = r.get::<_, i64>(1)?.unsigned_abs();
            match name.as_str() {
                "day" | "day_by_host" => s.day_bytes += size,
                "hour" => s.hour_bytes += size,
                "minute" => s.minute_bytes += size,
                _ => s.names_bytes += size,
            }
        }
        (s.days, s.first_day) =
            self.db
                .query_row("SELECT COUNT(DISTINCT t), MIN(t) FROM day", [], |r| {
                    Ok((r.get::<_, i64>(0)?.unsigned_abs(), r.get(1)?))
                })?;
        (s.apps, s.hosts) = self.db.query_row(
            "SELECT (SELECT COUNT(*) FROM apps), (SELECT COUNT(*) FROM hosts)",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?.unsigned_abs(),
                    r.get::<_, i64>(1)?.unsigned_abs(),
                ))
            },
        )?;
        Ok(s)
    }

    /// Totals per app and host from `from_ms` to `to_ms`, busiest first, read from the finest
    /// resolution still kept for `from_ms` (so edges snap to minutes, hours or local days).
    /// Only `host`'s rows when set.
    ///
    /// # Errors
    /// On any SQLite failure.
    pub fn usage(
        &self,
        from_ms: u64,
        to_ms: u64,
        now_ms: u64,
        offset: i64,
        host: Option<&str>,
    ) -> rusqlite::Result<Vec<AppRate>> {
        let age = now_ms.saturating_sub(from_ms);
        let (table, from, to) = if age <= MINUTE_KEEP.unsigned_abs() * MINUTE_MS {
            ("minute", key(from_ms, MINUTE_MS), key(to_ms, MINUTE_MS))
        } else if age <= HOUR_KEEP.unsigned_abs() * HOUR_MS {
            ("hour", key(from_ms, HOUR_MS), key(to_ms, HOUR_MS))
        } else {
            ("day", day_key(from_ms, offset), day_key(to_ms, offset))
        };
        let mut stmt = self.db.prepare_cached(&format!(
            "SELECT a.path, a.name, h.host, h.service, h.domain, h.country, h.city, h.lat, h.lon,
                    h.asn, h.network, SUM(t.down), SUM(t.up), SUM(t.pdown), SUM(t.pup),
                    h.device, h.maker, h.port, h.addrs
             FROM {table} t JOIN apps a ON a.id = t.app JOIN hosts h ON h.id = t.host
             WHERE t.t BETWEEN ?1 AND ?2 AND (?3 IS NULL OR h.host = ?3)
             GROUP BY t.app, t.host"
        ))?;
        let mut apps: HashMap<String, AppRate> = HashMap::new();
        let rows = stmt.query_map(params![from, to, host], |r| {
            let path: String = r.get(0)?;
            let name: String = r.get(1)?;
            let n = |i| r.get::<_, i64>(i).map(i64::unsigned_abs);
            let host = HostRate {
                host: r.get(2)?,
                service: r.get(3)?,
                domain: r.get(4)?,
                country: r.get(5)?,
                city: r.get(6)?,
                lat: r.get(7)?,
                lon: r.get(8)?,
                asn: r.get(9)?,
                network: r.get(10)?,
                down: n(11)?,
                up: n(12)?,
                packets_down: n(13)?,
                packets_up: n(14)?,
                device: r.get(15)?,
                maker: r.get(16)?,
                port: r.get(17)?,
                addrs: addrs(r.get(18)?),
            };
            Ok((path, name, host))
        })?;
        for row in rows {
            let (path, name, host) = row?;
            let app = apps.entry(path.clone()).or_insert_with(|| AppRate {
                path,
                name,
                ..AppRate::default()
            });
            app.down += host.down;
            app.up += host.up;
            app.packets_down += host.packets_down;
            app.packets_up += host.packets_up;
            app.hosts.push(host);
        }
        let mut apps: Vec<AppRate> = apps.into_values().collect();
        for a in &mut apps {
            a.hosts.sort_by(|x, y| {
                (y.down + y.up)
                    .cmp(&(x.down + x.up))
                    .then(x.host.cmp(&y.host))
            });
        }
        apps.sort_by(|x, y| {
            (y.down + y.up)
                .cmp(&(x.down + x.up))
                .then(x.name.cmp(&y.name))
        });
        Ok(apps)
    }

    /// Per-app totals (no hosts) for each local day from `from` to `to` (day keys, both
    /// included), days with traffic only, oldest first. Only `host`'s traffic when set.
    ///
    /// # Errors
    /// On any SQLite failure.
    pub fn daily(&self, from: i64, to: i64, host: Option<&str>) -> rusqlite::Result<Vec<DayUsage>> {
        let id = match host {
            Some(h) => match self.host_id(h)? {
                Some(id) => Some(id),
                None => return Ok(Vec::new()),
            },
            None => None,
        };
        days_of(&self.db, from, to, id)
    }

    fn host_id(&self, host: &str) -> rusqlite::Result<Option<i64>> {
        self.db
            .prepare_cached("SELECT id FROM hosts WHERE host = ?1")?
            .query_row([host], |r| r.get(0))
            .optional()
    }

    /// One host's history: `step_ms`-long bins from `from_ms` to `to_ms` (none when `step_ms`
    /// is 0; hour table for whole-hour steps, else minutes), its local days from `days.0` to
    /// `days.1`, all-time totals, last addresses and busiest ports.
    ///
    /// # Errors
    /// On any SQLite failure.
    pub fn host_detail(
        &self,
        host: &str,
        (from_ms, to_ms, step_ms): (u64, u64, u64),
        days: (i64, i64),
    ) -> rusqlite::Result<HostDetail> {
        // Every query sees the same snapshot, whatever the recorder writes meanwhile.
        let tx = self.db.unchecked_transaction()?;
        let meta = tx
            .prepare_cached(
                "SELECT id, host, service, domain, country, city, lat, lon, asn, network,
                        device, maker, port, addrs
                 FROM hosts WHERE host = ?1",
            )?
            .query_row([host], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    HostRate {
                        host: r.get(1)?,
                        service: r.get(2)?,
                        domain: r.get(3)?,
                        country: r.get(4)?,
                        city: r.get(5)?,
                        lat: r.get(6)?,
                        lon: r.get(7)?,
                        asn: r.get(8)?,
                        network: r.get(9)?,
                        device: r.get(10)?,
                        maker: r.get(11)?,
                        port: r.get(12)?,
                        addrs: addrs(r.get(13)?),
                        ..HostRate::default()
                    },
                ))
            })
            .optional()?;
        let Some((id, meta)) = meta else {
            return Ok(HostDetail::default());
        };
        let bins = if step_ms == 0 {
            Vec::new()
        } else {
            host_bins(&tx, id, from_ms, to_ms, step_ms)?
        };
        let days = days_of(&tx, days.0, days.1, Some(id))?;
        let (all_down, all_up, first_day) = tx
            .prepare_cached("SELECT SUM(down), SUM(up), MIN(t) FROM day WHERE host = ?1")?
            .query_row([id], |r| {
                let n = |i| {
                    r.get::<_, Option<i64>>(i)
                        .map(|v| v.unwrap_or(0).unsigned_abs())
                };
                Ok((n(0)?, n(1)?, r.get::<_, Option<i64>>(2)?))
            })?;
        let mut last_seen = None;
        for (table, unit) in [("minute", MINUTE_MS), ("hour", HOUR_MS)] {
            let last: Option<i64> = tx
                .prepare_cached(&format!("SELECT MAX(t) FROM {table} WHERE host = ?1"))?
                .query_row([id], |r| r.get(0))?;
            if let Some(t) = last {
                last_seen = Some((t.unsigned_abs() + 1) * unit);
                break;
            }
        }
        let mut stmt = tx.prepare_cached(&format!(
            "SELECT ip, last FROM host_addr WHERE host = ?1 ORDER BY last DESC, ip
             LIMIT {HOST_ADDRS}"
        ))?;
        let addrs = stmt
            .query_map([id], |r| {
                Ok(HostAddr {
                    ip: r.get(0)?,
                    last: r.get::<_, i64>(1)?.unsigned_abs(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        let addr_count = tx
            .prepare_cached("SELECT COUNT(*) FROM host_addr WHERE host = ?1")?
            .query_row([id], |r| r.get::<_, i64>(0))?
            .unsigned_abs();
        let mut stmt = tx.prepare_cached(&format!(
            "SELECT proto, port, down, up FROM host_port WHERE host = ?1
             ORDER BY down + up DESC, port LIMIT {HOST_PORTS}"
        ))?;
        let ports = stmt
            .query_map([id], |r| {
                Ok(HostPort {
                    proto: r.get(0)?,
                    port: r.get(1)?,
                    down: r.get::<_, i64>(2)?.unsigned_abs(),
                    up: r.get::<_, i64>(3)?.unsigned_abs(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        tx.commit()?;
        Ok(HostDetail {
            host: Some(meta),
            bins,
            days,
            all_down,
            all_up,
            first_day,
            last_seen,
            addrs,
            addr_count,
            ports,
        })
    }
}

/// Per-app day totals from `from` to `to`, only host `id`'s when set.
fn days_of(
    db: &Connection,
    from: i64,
    to: i64,
    id: Option<i64>,
) -> rusqlite::Result<Vec<DayUsage>> {
    let mut stmt = db.prepare_cached(
        "SELECT t.t, a.path, a.name, SUM(t.down), SUM(t.up), SUM(t.pdown), SUM(t.pup)
         FROM day t JOIN apps a ON a.id = t.app
         WHERE t.t BETWEEN ?1 AND ?2 AND (?3 IS NULL OR t.host = ?3)
         GROUP BY t.t, t.app
         ORDER BY t.t",
    )?;
    let rows = stmt.query_map(params![from, to, id], |r| {
        let app = app_totals(r, 1)?;
        Ok((r.get::<_, i64>(0)?, app))
    })?;
    let mut days: Vec<DayUsage> = Vec::new();
    for row in rows {
        let (day, app) = row?;
        match days.last_mut() {
            Some(d) if d.day == day => d.apps.push(app),
            _ => days.push(DayUsage {
                day,
                apps: vec![app],
            }),
        }
    }
    Ok(days)
}

/// Host `id`'s traffic per app in `step_ms`-long bins (aligned to the epoch), from the hour
/// table for whole-hour steps, else minutes. Bins with traffic only, oldest first.
fn host_bins(
    db: &Connection,
    id: i64,
    from_ms: u64,
    to_ms: u64,
    step_ms: u64,
) -> rusqlite::Result<Vec<Tick>> {
    let (table, unit) = if step_ms.is_multiple_of(HOUR_MS) {
        ("hour", HOUR_MS)
    } else {
        ("minute", MINUTE_MS)
    };
    let mut stmt = db.prepare_cached(&format!(
        "SELECT (t.t * ?3 / ?4) * ?4 AS b, a.path, a.name,
                SUM(t.down), SUM(t.up), SUM(t.pdown), SUM(t.pup)
         FROM {table} t JOIN apps a ON a.id = t.app
         WHERE t.t BETWEEN ?1 AND ?2 AND t.host = ?5
         GROUP BY b, t.app
         ORDER BY b"
    ))?;
    let keys = params![
        key(from_ms, unit),
        key(to_ms, unit),
        int(unit),
        int(step_ms),
        id
    ];
    let rows = stmt.query_map(keys, |r| {
        let app = app_totals(r, 1)?;
        Ok((r.get::<_, i64>(0)?.unsigned_abs(), app))
    })?;
    let mut bins: Vec<Tick> = Vec::new();
    for row in rows {
        let (at, app) = row?;
        let bin = match bins.last_mut() {
            Some(b) if b.at == at => b,
            _ => {
                bins.push(Tick {
                    at,
                    ..Tick::default()
                });
                bins.last_mut().expect("just pushed")
            }
        };
        bin.down += app.down;
        bin.up += app.up;
        bin.apps.push(app);
    }
    Ok(bins)
}

/// An app's path, name and summed down / up / packets from column `first` on (no hosts).
fn app_totals(r: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<AppRate> {
    let n = |i| r.get::<_, i64>(first + i).map(i64::unsigned_abs);
    Ok(AppRate {
        path: r.get(first)?,
        name: r.get(first + 1)?,
        down: n(2)?,
        up: n(3)?,
        packets_down: n(4)?,
        packets_up: n(5)?,
        hosts: Vec::new(),
    })
}

impl Store {
    /// Per-app totals in `step_ms`-long bins (aligned to the epoch) from `from_ms` to `to_ms`,
    /// read from the hour table when `step_ms` is whole hours, else the minute table. Only the
    /// app at `hosts_of` gets its hosts. Bins with traffic only, oldest first, `at` = bin start.
    ///
    /// # Errors
    /// On any SQLite failure.
    pub fn series(
        &self,
        from_ms: u64,
        to_ms: u64,
        step_ms: u64,
        hosts_of: Option<&str>,
    ) -> rusqlite::Result<Vec<Tick>> {
        let (table, unit) = if step_ms.is_multiple_of(HOUR_MS) {
            ("hour", HOUR_MS)
        } else {
            ("minute", MINUTE_MS)
        };
        let keys = [
            key(from_ms, unit),
            key(to_ms, unit),
            int(unit),
            int(step_ms),
        ];
        // Both queries see the same snapshot, whatever the recorder writes meanwhile.
        let tx = self.db.unchecked_transaction()?;
        let mut stmt = tx.prepare_cached(&format!(
            "SELECT (t.t * ?3 / ?4) * ?4 AS b, a.path, a.name,
                    SUM(t.down), SUM(t.up), SUM(t.pdown), SUM(t.pup)
             FROM {table} t JOIN apps a ON a.id = t.app
             WHERE t.t BETWEEN ?1 AND ?2
             GROUP BY b, t.app
             ORDER BY b"
        ))?;
        let rows = stmt.query_map(keys, |r| {
            let n = |i| r.get::<_, i64>(i).map(i64::unsigned_abs);
            let app = AppRate {
                path: r.get(1)?,
                name: r.get(2)?,
                down: n(3)?,
                up: n(4)?,
                packets_down: n(5)?,
                packets_up: n(6)?,
                hosts: Vec::new(),
            };
            Ok((n(0)?, app))
        })?;
        let mut bins: Vec<Tick> = Vec::new();
        for row in rows {
            let (at, app) = row?;
            let bin = match bins.last_mut() {
                Some(b) if b.at == at => b,
                _ => {
                    bins.push(Tick {
                        at,
                        ..Tick::default()
                    });
                    bins.last_mut().expect("just pushed")
                }
            };
            bin.down += app.down;
            bin.up += app.up;
            bin.apps.push(app);
        }
        drop(stmt);
        let Some(path) = hosts_of else {
            return Ok(bins);
        };
        let mut stmt = tx.prepare_cached(&format!(
            "SELECT (t.t * ?3 / ?4) * ?4 AS b, h.host, h.service, h.domain, h.country, h.city,
                    h.lat, h.lon, h.asn, h.network, SUM(t.down), SUM(t.up), SUM(t.pdown), SUM(t.pup),
                    h.device, h.maker, h.port, h.addrs
             FROM {table} t JOIN apps a ON a.id = t.app JOIN hosts h ON h.id = t.host
             WHERE t.t BETWEEN ?1 AND ?2 AND a.path = ?5
             GROUP BY b, t.host"
        ))?;
        let [from, to, unit, step] = keys;
        let rows = stmt.query_map(params![from, to, unit, step, path], |r| {
            let n = |i| r.get::<_, i64>(i).map(i64::unsigned_abs);
            let host = HostRate {
                host: r.get(1)?,
                service: r.get(2)?,
                domain: r.get(3)?,
                country: r.get(4)?,
                city: r.get(5)?,
                lat: r.get(6)?,
                lon: r.get(7)?,
                asn: r.get(8)?,
                network: r.get(9)?,
                down: n(10)?,
                up: n(11)?,
                packets_down: n(12)?,
                packets_up: n(13)?,
                device: r.get(14)?,
                maker: r.get(15)?,
                port: r.get(16)?,
                addrs: addrs(r.get(17)?),
            };
            Ok((n(0)?, host))
        })?;
        for row in rows {
            let (at, host) = row?;
            let app = bins
                .iter_mut()
                .find(|b| b.at == at)
                .and_then(|b| b.apps.iter_mut().find(|a| a.path == path));
            app.expect("one snapshot: every host row has its app row")
                .hosts
                .push(host);
        }
        drop(stmt);
        tx.commit()?;
        Ok(bins)
    }
}

/// Folds per-second ticks into the current minute and writes each minute when it ends.
pub struct Recorder {
    store: Store,
    /// Minute key and the merged traffic of the minute being collected.
    minute: Option<(i64, u64, Vec<AppRate>)>,
    /// The minute's addresses and ports.
    ends: Ends,
    pruned_hour: i64,
}

impl Recorder {
    #[must_use]
    pub fn new(store: Store) -> Self {
        Self {
            store,
            minute: None,
            ends: HashMap::new(),
            pruned_hour: 0,
        }
    }

    /// Adds one tick; writes the previous minute when this tick starts a new one.
    ///
    /// # Errors
    /// When writing a finished minute fails; that minute is dropped.
    pub fn add(&mut self, tick: &Tick) -> rusqlite::Result<()> {
        // A tick stamped 12:00:00.000 covers 11:59:59 to 12:00:00, so it belongs to 11:59.
        let at = tick.at.saturating_sub(1);
        let minute = key(at, MINUTE_MS);
        let mut result = Ok(());
        if self.minute.as_ref().is_some_and(|(m, ..)| *m != minute) {
            result = self.flush();
        }
        let (_, last_at, apps) = self.minute.get_or_insert_with(|| (minute, at, Vec::new()));
        *last_at = at;
        merge(apps, &tick.apps);
        for e in &tick.ends {
            let v = self
                .ends
                .entry((e.host.clone(), e.ip.clone(), e.proto.clone(), e.port))
                .or_default();
            v.0 += e.down;
            v.1 += e.up;
        }
        result
    }

    /// Writes the minute collected so far (call on shutdown too).
    ///
    /// # Errors
    /// On any SQLite failure; the minute is dropped.
    pub fn flush(&mut self) -> rusqlite::Result<()> {
        let Some((_, at, apps)) = self.minute.take() else {
            return Ok(());
        };
        let ends = std::mem::take(&mut self.ends);
        if !apps.is_empty() {
            self.store.add(at, local_offset(), &apps, &ends)?;
        }
        let hour = key(at, HOUR_MS);
        if hour != self.pruned_hour {
            self.store.prune(at)?;
            self.pruned_hour = hour;
        }
        Ok(())
    }

    /// Deletes all history, the minute being collected included.
    ///
    /// # Errors
    /// On any SQLite failure.
    pub fn clear(&mut self) -> rusqlite::Result<()> {
        self.minute = None;
        self.ends.clear();
        self.store.clear()
    }

    /// Deletes history from before local day `before`, or all of it when `None`.
    ///
    /// # Errors
    /// On any SQLite failure.
    pub fn delete(&mut self, before: Option<i64>) -> rusqlite::Result<()> {
        match before {
            Some(day) => self.store.trim(day, local_offset()),
            None => self.clear(),
        }
    }
}

/// The `addrs` column: space-separated addresses.
fn addrs(column: Option<String>) -> Vec<String> {
    column
        .map(|s| s.split(' ').map(str::to_owned).collect())
        .unwrap_or_default()
}

/// Adds `more` into `into`, matching apps by path and hosts by name; newer metadata wins.
fn merge(into: &mut Vec<AppRate>, more: &[AppRate]) {
    for app in more {
        let pos = into.iter().position(|a| a.path == app.path);
        let a = match pos {
            Some(i) => &mut into[i],
            None => {
                into.push(AppRate {
                    path: app.path.clone(),
                    ..AppRate::default()
                });
                into.last_mut().expect("just pushed")
            }
        };
        a.name.clone_from(&app.name);
        for h in &app.hosts {
            match a.hosts.iter_mut().find(|x| x.host == h.host) {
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
                None => a.hosts.push(h.clone()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: u64 = 1_795_440_000_000; // 2026-11-23 13:20:00 UTC
    const DAY_MS: u64 = 86_400_000;

    impl Store {
        fn put(&mut self, at_ms: u64, offset: i64, apps: &[AppRate]) -> rusqlite::Result<()> {
            self.add(at_ms, offset, apps, &Ends::new())
        }
    }

    fn ends(list: &[(&str, &str, &str, u16, u64, u64)]) -> Ends {
        list.iter()
            .map(|&(h, ip, proto, port, down, up)| {
                ((h.into(), ip.into(), proto.into(), port), (down, up))
            })
            .collect()
    }

    #[test]
    fn usage_and_daily_filter_to_one_host() {
        let mut s = Store::open_in_memory().unwrap();
        s.put(
            T0,
            0,
            &[
                app("a", vec![host("x.com", 100, 0), host("y.com", 5, 0)]),
                app("b", vec![host("y.com", 7, 0)]),
            ],
        )
        .unwrap();
        let usage = s
            .usage(T0 - HOUR_MS, T0 + HOUR_MS, T0, 0, Some("y.com"))
            .unwrap();
        let mut got: Vec<_> = summary(&usage);
        got.sort();
        assert_eq!(
            got,
            vec![
                ("A".into(), 5, vec![("y.com".into(), 5, 0)]),
                ("B".into(), 7, vec![("y.com".into(), 7, 0)]),
            ]
        );
        let today = day_key(T0, 0);
        let days = s.daily(today, today, Some("x.com")).unwrap();
        assert_eq!(days[0].apps.len(), 1);
        assert_eq!(days[0].apps[0].down, 100);
        assert!(s.daily(today, today, Some("nope.com")).unwrap().is_empty());
    }

    #[test]
    fn host_detail_gathers_bins_days_totals_addresses_and_ports() {
        let mut s = Store::open_in_memory().unwrap();
        let today = day_key(T0, 0);
        s.add(
            T0 - DAY_MS,
            0,
            &[app("a", vec![host("x.com", 1000, 10)])],
            &ends(&[("x.com", "192.0.2.1", "tcp", 443, 1000, 10)]),
        )
        .unwrap();
        s.add(
            T0,
            0,
            &[
                app("a", vec![host("x.com", 100, 1)]),
                app("b", vec![host("x.com", 50, 2), host("y.com", 9, 0)]),
            ],
            &ends(&[
                ("x.com", "192.0.2.1", "tcp", 443, 30, 1),
                ("x.com", "2001:db8::1", "udp", 443, 120, 2),
                ("y.com", "192.0.2.9", "tcp", 443, 9, 0),
                ("gone.com", "192.0.2.7", "tcp", 80, 1, 1),
            ]),
        )
        .unwrap();
        let d = s
            .host_detail(
                "x.com",
                (T0 - HOUR_MS, T0 + MINUTE_MS, 10 * MINUTE_MS),
                (today - 29, today),
            )
            .unwrap();
        assert_eq!(d.host.as_ref().map(|h| h.host.as_str()), Some("x.com"));
        assert_eq!(d.bins.len(), 1);
        let mut apps: Vec<_> = d.bins[0]
            .apps
            .iter()
            .map(|a| (a.name.clone(), a.down))
            .collect();
        apps.sort();
        assert_eq!(apps, [("A".into(), 100), ("B".into(), 50)]);
        let days: Vec<_> = d
            .days
            .iter()
            .map(|d| (d.day, d.apps.iter().map(|a| a.down).sum::<u64>()))
            .collect();
        assert_eq!(days, [(today - 1, 1000), (today, 150)]);
        assert_eq!((d.all_down, d.all_up), (1150, 13));
        assert_eq!(d.first_day, Some(today - 1));
        assert_eq!(d.last_seen, Some(T0 + MINUTE_MS));
        let ips: Vec<_> = d.addrs.iter().map(|a| a.ip.as_str()).collect();
        assert_eq!(ips, ["192.0.2.1", "2001:db8::1"]);
        assert_eq!(d.addrs[0].last, T0);
        assert_eq!(d.addr_count, 2);
        assert_eq!(
            d.ports,
            [
                HostPort {
                    proto: "tcp".into(),
                    port: 443,
                    down: 1030,
                    up: 11
                },
                HostPort {
                    proto: "udp".into(),
                    port: 443,
                    down: 120,
                    up: 2
                },
            ]
        );
        assert_eq!(
            s.host_detail("nope.com", (0, 0, 0), (0, 0)).unwrap(),
            HostDetail::default()
        );
    }

    #[test]
    fn the_recorder_keeps_each_minutes_ends_and_clearing_drops_them() {
        let mut r = Recorder::new(Store::open_in_memory().unwrap());
        let end = |down| parcel_ipc::messages::HostEnd {
            host: "x.com".into(),
            ip: "192.0.2.1".into(),
            proto: "udp".into(),
            port: 443,
            down,
            up: 1,
        };
        for (s, down) in [(1, 10), (2, 20)] {
            r.add(&Tick {
                ends: vec![end(down)],
                ..tick(T0 + s * 1000, vec![app("a", vec![host("x.com", down, 1)])])
            })
            .unwrap();
        }
        r.flush().unwrap();
        let d = r.store.host_detail("x.com", (0, 0, 0), (0, 0)).unwrap();
        assert_eq!((d.ports[0].down, d.ports[0].up), (30, 2));
        r.add(&Tick {
            ends: vec![end(5)],
            ..tick(T0 + 61_000, vec![app("a", vec![host("x.com", 5, 1)])])
        })
        .unwrap();
        r.clear().unwrap();
        r.flush().unwrap();
        for table in ["host_addr", "host_port"] {
            let n: i64 = r
                .store
                .db
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |x| x.get(0))
                .unwrap();
            assert_eq!(n, 0, "{table}");
        }
    }

    fn host(name: &str, down: u64, up: u64) -> HostRate {
        HostRate {
            host: name.into(),
            service: Some(name.into()),
            down,
            up,
            packets_down: 1,
            packets_up: 1,
            ..HostRate::default()
        }
    }

    fn app(path: &str, hosts: Vec<HostRate>) -> AppRate {
        AppRate {
            path: path.into(),
            name: path.to_uppercase(),
            down: hosts.iter().map(|h| h.down).sum(),
            up: hosts.iter().map(|h| h.up).sum(),
            hosts,
            ..AppRate::default()
        }
    }

    fn tick(at: u64, apps: Vec<AppRate>) -> Tick {
        Tick {
            at,
            apps,
            ..Tick::default()
        }
    }

    /// Per app: name, down, then per host: name, down, up.
    type Summary = Vec<(String, u64, Vec<(String, u64, u64)>)>;

    fn summary(apps: &[AppRate]) -> Summary {
        apps.iter()
            .map(|a| {
                let hosts = a
                    .hosts
                    .iter()
                    .map(|h| (h.host.clone(), h.down, h.up))
                    .collect();
                (a.name.clone(), a.down, hosts)
            })
            .collect()
    }

    #[test]
    fn local_days_follow_the_offset() {
        // 23:30 UTC is already the next day at UTC+1, still the same day at UTC-5.
        let late = 1_795_390_200_000; // 2026-11-22 23:30 UTC
        let utc = day_key(late, 0);
        assert_eq!(day_key(late, 3600), utc + 1);
        assert_eq!(day_key(late, -5 * 3600), utc);
    }

    #[test]
    fn minutes_add_into_every_resolution() {
        let mut s = Store::open_in_memory().unwrap();
        s.put(T0, 0, &[app("a", vec![host("x.com", 100, 10)])])
            .unwrap();
        s.put(T0 + MINUTE_MS, 0, &[app("a", vec![host("x.com", 50, 5)])])
            .unwrap();
        for table in ["minute", "hour", "day"] {
            let (rows, down): (i64, i64) =
                s.db.query_row(
                    &format!("SELECT COUNT(*), SUM(down) FROM {table}"),
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            let want_rows = if table == "minute" { 2 } else { 1 };
            assert_eq!((rows, down), (want_rows, 150), "{table}");
        }
    }

    #[test]
    fn usage_sums_per_app_and_host_busiest_first() {
        let mut s = Store::open_in_memory().unwrap();
        s.put(
            T0,
            0,
            &[
                app("a", vec![host("x.com", 100, 0), host("y.com", 5, 0)]),
                app("b", vec![host("x.com", 500, 0)]),
            ],
        )
        .unwrap();
        s.put(T0 + MINUTE_MS, 0, &[app("a", vec![host("y.com", 200, 0)])])
            .unwrap();
        let usage = s
            .usage(T0 - HOUR_MS, T0 + HOUR_MS, T0 + MINUTE_MS, 0, None)
            .unwrap();
        assert_eq!(
            summary(&usage),
            vec![
                ("B".into(), 500, vec![("x.com".into(), 500, 0)]),
                (
                    "A".into(),
                    305,
                    vec![("y.com".into(), 205, 0), ("x.com".into(), 100, 0)]
                ),
            ]
        );
    }

    #[test]
    fn usage_reads_the_resolution_that_still_covers_the_range() {
        let mut s = Store::open_in_memory().unwrap();
        s.put(T0, 0, &[app("a", vec![host("x.com", 100, 0)])])
            .unwrap();
        let later = T0 + 2 * DAY_MS;
        s.prune(later).unwrap();
        // Minute rows are gone after 24 h; a 30-day range still finds the hour rows.
        assert!(
            s.usage(later - HOUR_MS, later, later, 0, None)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            s.usage(later - 30 * DAY_MS, later, later, 0, None).unwrap()[0].down,
            100
        );
        // Past 30 days only day rows remain.
        let much_later = T0 + 40 * DAY_MS;
        s.prune(much_later).unwrap();
        assert_eq!(
            s.usage(0, much_later, much_later, 0, None).unwrap()[0].down,
            100
        );
    }

    #[test]
    fn series_bins_minutes_with_hosts_for_one_app() {
        let mut s = Store::open_in_memory().unwrap();
        // T0 is on a 10-minute boundary; minutes 0 and 9 share a bin, 10 starts the next.
        s.put(
            T0,
            0,
            &[
                app("a", vec![host("x.com", 100, 10), host("y.com", 5, 0)]),
                app("b", vec![host("x.com", 7, 1)]),
            ],
        )
        .unwrap();
        s.put(
            T0 + 9 * MINUTE_MS,
            0,
            &[app("a", vec![host("x.com", 1, 0)])],
        )
        .unwrap();
        s.put(
            T0 + 10 * MINUTE_MS,
            0,
            &[app("b", vec![host("z.com", 3, 0)])],
        )
        .unwrap();
        let step = 10 * MINUTE_MS;
        let bins = s.series(T0, T0 + HOUR_MS, step, Some("a")).unwrap();
        let at: Vec<u64> = bins.iter().map(|b| b.at).collect();
        assert_eq!(at, [T0, T0 + step]);
        assert_eq!((bins[0].down, bins[0].up), (113, 11));
        let mut first = bins[0].apps.clone();
        first.sort_by(|x, y| x.path.cmp(&y.path));
        let a = summary(&first[..1]);
        assert_eq!(a[0].1, 106);
        let mut hosts = a[0].2.clone();
        hosts.sort();
        assert_eq!(hosts, [("x.com".into(), 101, 10), ("y.com".into(), 5, 0)]);
        assert!(first[1].hosts.is_empty(), "only the asked app gets hosts");
        assert_eq!(summary(&bins[1].apps), [("B".into(), 3, vec![])]);
    }

    #[test]
    fn series_reads_hours_for_whole_hour_steps() {
        let mut s = Store::open_in_memory().unwrap();
        s.put(T0, 0, &[app("a", vec![host("x.com", 100, 0)])])
            .unwrap();
        let later = T0 + 2 * DAY_MS;
        s.prune(later).unwrap();
        let bins = s
            .series(later - 30 * DAY_MS, later, 4 * HOUR_MS, None)
            .unwrap();
        assert_eq!(bins.len(), 1);
        assert_eq!(bins[0].at, T0 / (4 * HOUR_MS) * 4 * HOUR_MS);
        assert_eq!(bins[0].down, 100);
    }

    #[test]
    fn daily_totals_each_app_per_local_day_in_range() {
        let mut s = Store::open_in_memory().unwrap();
        let today = day_key(T0, 0);
        s.put(
            T0,
            0,
            &[app("a", vec![host("x.com", 100, 10), host("y.com", 5, 0)])],
        )
        .unwrap();
        s.put(T0 + MINUTE_MS, 0, &[app("b", vec![host("x.com", 7, 1)])])
            .unwrap();
        s.put(T0 + DAY_MS, 0, &[app("a", vec![host("x.com", 3, 0)])])
            .unwrap();
        s.put(T0 + 5 * DAY_MS, 0, &[app("a", vec![host("x.com", 9, 0)])])
            .unwrap();
        let days = s.daily(today, today + 1, None).unwrap();
        let got: Vec<(i64, Vec<_>)> = days
            .iter()
            .map(|d| {
                let mut apps: Vec<_> = d
                    .apps
                    .iter()
                    .map(|a| (a.name.clone(), a.down, a.up))
                    .collect();
                apps.sort();
                (d.day, apps)
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (today, vec![("A".into(), 105, 10), ("B".into(), 7, 1)]),
                (today + 1, vec![("A".into(), 3, 0)]),
            ]
        );
        assert!(
            days.iter()
                .all(|d| d.apps.iter().all(|a| a.hosts.is_empty()))
        );
    }

    #[test]
    fn host_metadata_follows_the_latest_minute() {
        let mut s = Store::open_in_memory().unwrap();
        s.put(T0, 0, &[app("a", vec![host("x.com", 1, 0)])])
            .unwrap();
        let mut renamed = host("x.com", 1, 0);
        renamed.service = Some("X".into());
        s.put(T0 + MINUTE_MS, 0, &[app("a", vec![renamed])])
            .unwrap();
        let usage = s.usage(T0 - HOUR_MS, T0 + HOUR_MS, T0, 0, None).unwrap();
        assert_eq!(usage[0].hosts[0].service.as_deref(), Some("X"));
        assert_eq!(usage[0].hosts[0].down, 2);
    }

    fn lan_host(port: Option<&str>) -> HostRate {
        HostRate {
            device: Some("Living Room".into()),
            maker: Some("Sonos".into()),
            port: port.map(Into::into),
            addrs: vec!["192.168.1.19".into(), "fe80::19".into()],
            ..host("5c:aa:fd:01:02:03", 1, 0)
        }
    }

    #[test]
    fn lan_devices_keep_their_details_and_last_known_port() {
        let mut s = Store::open_in_memory().unwrap();
        s.put(T0, 0, &[app("a", vec![lan_host(Some("mDNS"))])])
            .unwrap();
        s.put(T0 + MINUTE_MS, 0, &[app("a", vec![lan_host(None)])])
            .unwrap();
        let usage = s.usage(T0 - HOUR_MS, T0 + HOUR_MS, T0, 0, None).unwrap();
        assert_eq!(
            usage[0].hosts[0],
            HostRate {
                down: 2,
                packets_down: 2,
                packets_up: 2,
                ..lan_host(Some("mDNS"))
            }
        );
        let bins = s
            .series(T0, T0 + 2 * MINUTE_MS, MINUTE_MS, Some("a"))
            .unwrap();
        assert_eq!(bins[0].apps[0].hosts[0].addrs.len(), 2);
    }

    #[test]
    fn an_old_hosts_table_gains_the_device_columns() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE hosts (id INTEGER PRIMARY KEY, host TEXT NOT NULL UNIQUE,
               service TEXT, domain TEXT, country TEXT, city TEXT, asn INTEGER, network TEXT);",
        )
        .unwrap();
        let mut s = Store::init(db).unwrap();
        s.put(T0, 0, &[app("a", vec![lan_host(Some("DNS"))])])
            .unwrap();
    }

    #[test]
    fn recorder_writes_each_minute_when_the_next_begins() {
        let mut r = Recorder::new(Store::open_in_memory().unwrap());
        let one = || vec![app("a", vec![host("x.com", 10, 1)])];
        for s in 1..=60 {
            r.add(&tick(T0 + s * 1000, one())).unwrap();
        }
        let count = |r: &Recorder| -> i64 {
            r.store
                .db
                .query_row("SELECT COUNT(*) FROM minute", [], |x| x.get(0))
                .unwrap()
        };
        assert_eq!(count(&r), 0, "the minute isn't over yet");
        r.add(&tick(T0 + 61_000, one())).unwrap();
        assert_eq!(count(&r), 1);
        let usage = r
            .store
            .usage(T0, T0 + MINUTE_MS, T0 + MINUTE_MS, 0, None)
            .unwrap();
        assert_eq!((usage[0].down, usage[0].up), (600, 60));
        assert_eq!(usage[0].packets_down, 60);
        r.flush().unwrap();
        assert_eq!(count(&r), 2);
    }

    #[test]
    fn empty_minutes_write_nothing() {
        let mut r = Recorder::new(Store::open_in_memory().unwrap());
        r.add(&tick(T0 + 1000, Vec::new())).unwrap();
        r.flush().unwrap();
        let n: i64 = r
            .store
            .db
            .query_row("SELECT COUNT(*) FROM apps", [], |x| x.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn clearing_drops_history_and_the_minute_being_collected() {
        let mut r = Recorder::new(Store::open_in_memory().unwrap());
        r.add(&tick(T0 + 1000, vec![app("a", vec![host("x.com", 10, 1)])]))
            .unwrap();
        r.add(&tick(
            T0 + 61_000,
            vec![app("b", vec![host("y.com", 20, 2)])],
        ))
        .unwrap();
        r.clear().unwrap();
        r.flush().unwrap();
        for table in ["minute", "hour", "day", "apps", "hosts"] {
            let n: i64 = r
                .store
                .db
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |x| x.get(0))
                .unwrap();
            assert_eq!(n, 0, "{table}");
        }
        r.add(&tick(
            T0 + 121_000,
            vec![app("c", vec![host("z.com", 5, 1)])],
        ))
        .unwrap();
        r.flush().unwrap();
        let usage = r
            .store
            .usage(T0, T0 + DAY_MS, T0 + DAY_MS, 0, None)
            .unwrap();
        assert_eq!(
            summary(&usage),
            vec![("C".into(), 5, vec![("z.com".into(), 5, 1)])]
        );
    }

    fn count(store: &Store, sql: &str) -> i64 {
        store.db.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn trimming_drops_old_rows_and_what_only_they_named() {
        let mut s = Store::open_in_memory().unwrap();
        let later = T0 + 3 * DAY_MS;
        let end = |host: &str, ip: &str| ((host.into(), ip.into(), "tcp".into(), 443), (1, 1));
        s.add(
            T0,
            0,
            &[app("a", vec![host("x.com", 10, 1), host("old.com", 5, 1)])],
            &Ends::from([end("x.com", "192.0.2.1"), end("old.com", "192.0.2.9")]),
        )
        .unwrap();
        s.add(
            later,
            0,
            &[app("b", vec![host("x.com", 20, 2), host("y.com", 7, 1)])],
            &Ends::from([end("x.com", "192.0.2.2")]),
        )
        .unwrap();

        s.trim(day_key(later, 0), 0).unwrap();

        let names = |sql| {
            let mut stmt = s.db.prepare(sql).unwrap();
            stmt.query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
        };
        assert_eq!(names("SELECT path FROM apps"), vec!["b"]);
        assert_eq!(
            names("SELECT host FROM hosts ORDER BY host"),
            vec!["x.com", "y.com"]
        );
        assert_eq!(names("SELECT ip FROM host_addr"), vec!["192.0.2.2"]);
        assert_eq!(count(&s, "SELECT COUNT(*) FROM host_port"), 1);
        for table in ["minute", "hour", "day"] {
            assert_eq!(
                count(&s, &format!("SELECT COUNT(*) FROM {table}")),
                2,
                "{table}"
            );
        }

        let st = s.storage().unwrap();
        assert_eq!((st.days, st.first_day), (1, Some(day_key(later, 0))));
        assert_eq!((st.apps, st.hosts), (1, 2));
        assert!(st.day_bytes > 0 && st.hour_bytes > 0 && st.minute_bytes > 0 && st.names_bytes > 0);
    }

    #[test]
    fn trimming_follows_local_midnight() {
        let mut s = Store::open_in_memory().unwrap();
        // 23:30 local the day before `T0`'s local day, at UTC+2.
        let offset = 7200;
        let day = day_key(T0, offset);
        let late = u64::try_from((day * 86_400 - offset - 1800) * 1000).unwrap();
        s.put(late, offset, &[app("a", vec![host("x.com", 1, 1)])])
            .unwrap();
        s.put(T0, offset, &[app("b", vec![host("y.com", 1, 1)])])
            .unwrap();
        s.trim(day, offset).unwrap();
        for table in ["minute", "hour", "day"] {
            assert_eq!(
                count(&s, &format!("SELECT COUNT(*) FROM {table}")),
                1,
                "{table}"
            );
        }
        assert_eq!(count(&s, "SELECT COUNT(*) FROM apps"), 1);
    }

    #[test]
    fn reopening_keeps_history() {
        let dir = std::env::temp_dir().join(format!("parcel-store-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("parcel.db");
        Store::open(&path)
            .unwrap()
            .put(T0, 0, &[app("a", vec![host("x.com", 7, 0)])])
            .unwrap();
        let read = Store::open_read(&path).unwrap();
        let down = read.usage(T0 - HOUR_MS, T0 + HOUR_MS, T0, 0, None).unwrap()[0].down;
        drop(read);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(down, 7);
    }

    #[test]
    fn migrates_hosts_table_without_coordinates() {
        let dir = std::env::temp_dir().join(format!("parcel-migrate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("parcel.db");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE apps (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, name TEXT NOT NULL);
                 CREATE TABLE hosts (id INTEGER PRIMARY KEY, host TEXT NOT NULL UNIQUE,
                   service TEXT, domain TEXT, country TEXT, city TEXT, asn INTEGER, network TEXT);
                 CREATE TABLE minute (t INTEGER NOT NULL, app INTEGER NOT NULL, host INTEGER NOT NULL,
                   down INTEGER NOT NULL, up INTEGER NOT NULL, pdown INTEGER NOT NULL, pup INTEGER NOT NULL,
                   PRIMARY KEY (t, app, host)) WITHOUT ROWID;
                 CREATE TABLE hour (t INTEGER NOT NULL, app INTEGER NOT NULL, host INTEGER NOT NULL,
                   down INTEGER NOT NULL, up INTEGER NOT NULL, pdown INTEGER NOT NULL, pup INTEGER NOT NULL,
                   PRIMARY KEY (t, app, host)) WITHOUT ROWID;
                 CREATE TABLE day (t INTEGER NOT NULL, app INTEGER NOT NULL, host INTEGER NOT NULL,
                   down INTEGER NOT NULL, up INTEGER NOT NULL, pdown INTEGER NOT NULL, pup INTEGER NOT NULL,
                   PRIMARY KEY (t, app, host)) WITHOUT ROWID;",
            )
            .unwrap();
        }
        let mut store = Store::open(&path).unwrap();
        let mut h = host("x.com", 42, 3);
        h.country = Some("BE".into());
        h.city = Some("Brussels".into());
        h.lat = Some(50.85);
        h.lon = Some(4.35);
        store.put(T0, 0, &[app("a", vec![h])]).unwrap();
        let usage = store
            .usage(T0 - HOUR_MS, T0 + HOUR_MS, T0, 0, None)
            .unwrap();
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            (usage[0].hosts[0].lat, usage[0].hosts[0].lon),
            (Some(50.85), Some(4.35))
        );
    }
}
