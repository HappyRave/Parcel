use std::collections::{HashMap, HashSet};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use base64::Engine as _;
use parcel_core::naming::Naming;
use parcel_ipc::messages::{Icon, Tick};
use url::Url;

/// A found icon is fetched again after this long.
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// A site without a usable icon is asked again after this long.
const RETRY: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MAX_PAGE: u64 = 512 * 1024;
const MAX_ICON: u64 = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);
/// File extensions an icon is saved under; `none` marks a site without one.
const EXTS: [&str; 7] = ["png", "ico", "svg", "gif", "jpg", "webp", "none"];

/// Site icons, fetched from each site itself on its own thread and cached as
/// `<domain>.<ext>` in a folder. The fetches go through Parcel's capture and show as Parcel's
/// traffic.
#[derive(Clone)]
pub struct Favicons {
    inner: Arc<Inner>,
}

struct Inner {
    dir: PathBuf,
    naming: Naming,
    fetch: Sender<String>,
    /// Services already seen in ticks.
    services: Mutex<HashSet<String>>,
    /// Domains sent to the fetch thread, and when.
    queued: Mutex<HashMap<String, Instant>>,
}

impl Favicons {
    /// Starts the fetch thread over `dir`, created if missing. The thread stops once every
    /// `Favicons` clone is dropped.
    ///
    /// # Errors
    /// When the folder can't be created.
    pub fn spawn(dir: PathBuf) -> io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let (fetch, domains) = mpsc::channel();
        let thread_dir = dir.clone();
        std::thread::spawn(move || run(&thread_dir, &domains));
        Ok(Self {
            inner: Arc::new(Inner {
                dir,
                naming: Naming::default(),
                fetch,
                services: Mutex::new(HashSet::new()),
                queued: Mutex::new(HashMap::new()),
            }),
        })
    }

    /// Queues the icons of services seen for the first time.
    pub fn see_tick(&self, tick: &Tick) {
        let mut services = self.inner.services.lock().expect("favicon services lock");
        for host in tick.apps.iter().flat_map(|a| &a.hosts) {
            if let Some(service) = &host.service
                && !services.contains(service)
            {
                services.insert(service.clone());
                if let Some(domain) = self.inner.naming.icon_domain(service) {
                    self.want(&domain);
                }
            }
        }
    }

    /// The cached icon of `service`, queueing a fetch when it's missing or old.
    pub fn get(&self, service: &str) -> Option<Icon> {
        let domain = self.inner.naming.icon_domain(service)?;
        self.want(&domain);
        let path = cached(&self.inner.dir, &domain)?;
        let ext = path.extension()?.to_str()?;
        let mime = mime(ext)?;
        match std::fs::read(&path) {
            Ok(bytes) => Some(Icon {
                mime: mime.to_owned(),
                data: base64::engine::general_purpose::STANDARD.encode(bytes),
            }),
            Err(e) => {
                tracing::error!("favicon {}: {e}", path.display());
                None
            }
        }
    }

    fn want(&self, domain: &str) {
        if !is_safe(domain) {
            tracing::error!("favicon: refusing domain {domain:?}");
            return;
        }
        let mut queued = self.inner.queued.lock().expect("favicon queue lock");
        if queued.get(domain).is_some_and(|at| at.elapsed() < RETRY) {
            return;
        }
        if !stale(&self.inner.dir, domain, SystemTime::now()) {
            return;
        }
        queued.insert(domain.to_owned(), Instant::now());
        // A closed channel means the thread died, which it logs.
        let _ = self.inner.fetch.send(domain.to_owned());
    }
}

/// Only names a domain can have, so a request can't reach outside the folder.
fn is_safe(domain: &str) -> bool {
    !domain.is_empty()
        && !domain.starts_with('.')
        && !domain.contains("..")
        && domain
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
}

fn run(dir: &Path, domains: &Receiver<String>) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .user_agent(concat!("Parcel/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    for domain in domains {
        if !stale(dir, &domain, SystemTime::now()) {
            continue;
        }
        let found = fetch(&agent, &domain);
        if let Err(e) = save(dir, &domain, found.as_ref()) {
            tracing::error!("favicon {domain}: can't save: {e}");
            continue;
        }
        match found {
            Some((ext, _)) => tracing::info!("favicon {domain}: {ext}"),
            None => tracing::info!("favicon {domain}: none"),
        }
    }
}

/// The site's best icon: its homepage's `<link rel=icon>` tags, then `/favicon.ico`.
fn fetch(agent: &ureq::Agent, domain: &str) -> Option<(&'static str, Vec<u8>)> {
    let mut candidates = Vec::new();
    for home in [
        format!("https://{domain}/"),
        format!("https://www.{domain}/"),
    ] {
        match get(agent, &home, MAX_PAGE, true) {
            Ok((url, page)) => {
                candidates = icon_links(&String::from_utf8_lossy(&page), &url);
                candidates.extend(url.join("/favicon.ico").ok());
                break;
            }
            Err(e) => tracing::debug!("favicon {home}: {e}"),
        }
    }
    if candidates.is_empty() {
        candidates.extend(Url::parse(&format!("https://{domain}/favicon.ico")).ok());
    }
    candidates.iter().find_map(|url| {
        let (_, bytes) = get(agent, url.as_str(), MAX_ICON, false)
            .map_err(|e| tracing::debug!("favicon {url}: {e}"))
            .ok()?;
        Some((sniff(&bytes)?, bytes))
    })
}

/// The body and the URL it came from after redirects. A `page` is cut at `limit` (the icon
/// links sit in its head); anything else over `limit` is an error.
fn get(
    agent: &ureq::Agent,
    url: &str,
    limit: u64,
    page: bool,
) -> Result<(Url, Vec<u8>), ureq::Error> {
    let response = agent.get(url).call()?;
    let landed = ureq::ResponseExt::get_uri(&response).to_string();
    let landed = Url::parse(&landed).map_err(|e| ureq::Error::BadUri(e.to_string()))?;
    let mut body = response.into_body();
    let bytes = if page {
        let mut bytes = Vec::new();
        body.as_reader().take(limit).read_to_end(&mut bytes)?;
        bytes
    } else {
        body.with_config().limit(limit).read_to_vec()?
    };
    Ok((landed, bytes))
}

/// `<link rel=icon>` and `apple-touch-icon` targets in `html`, best first: SVG and the largest
/// declared size (up to 256) lead, undeclared sizes trail.
fn icon_links(html: &str, base: &Url) -> Vec<Url> {
    // ASCII lowercasing keeps every byte offset, so indices carry over to `html`.
    let lower = html.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find("<link") {
        let start = at + i + "<link".len();
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        at = end;
        let attrs = attributes(&html[start..end]);
        let attr = |name: &str| {
            attrs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        };
        let rel = attr("rel").unwrap_or("").to_ascii_lowercase();
        let touch = rel
            .split_whitespace()
            .any(|r| r.starts_with("apple-touch-icon"));
        if !touch && !rel.split_whitespace().any(|r| r == "icon") {
            continue;
        }
        let Some(url) = attr("href").and_then(|h| base.join(&h.replace("&amp;", "&")).ok()) else {
            continue;
        };
        if !matches!(url.scheme(), "http" | "https") {
            continue;
        }
        let svg = attr("type").is_some_and(|t| t.eq_ignore_ascii_case("image/svg+xml"))
            || url.path().to_ascii_lowercase().ends_with(".svg");
        let declared = attr("sizes").and_then(|s| {
            s.split_whitespace()
                .filter_map(|wh| wh.split(['x', 'X']).next()?.parse::<u32>().ok())
                .max()
        });
        let score = match (svg, declared) {
            (true, _) => 256,
            (false, Some(n)) => n.min(256),
            (false, None) if touch => 180,
            (false, None) => 16,
        };
        found.push((score, url));
    }
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    found.into_iter().map(|(_, url)| url).collect()
}

/// A tag's attributes, names lowercased: `a=b`, `a="b"`, `a='b'`, bare `a`.
fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag.trim_start();
    while !rest.is_empty() {
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len());
        let name = rest[..name_end].to_ascii_lowercase();
        rest = rest[name_end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let (v, tail) = match after.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let body = &after[1..];
                    let close = body.find(q).unwrap_or(body.len());
                    (&body[..close], body.get(close + 1..).unwrap_or(""))
                }
                _ => {
                    let close = after.find(char::is_whitespace).unwrap_or(after.len());
                    (&after[..close], &after[close..])
                }
            };
            value = v.to_owned();
            rest = tail;
        } else if name.is_empty() {
            // A stray `/` or `=`: skip one character.
            rest = rest.get(1..).unwrap_or("");
        }
        if !name.is_empty() {
            out.push((name, value));
        }
        rest = rest.trim_start();
    }
    out
}

/// The image format by its first bytes, as a file extension.
fn sniff(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0, 0, 1, 0, ..] => Some("ico"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => {
            let head =
                String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
            let head = head.trim_start_matches('\u{feff}').trim_start();
            (head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg")))
                .then_some("svg")
        }
    }
}

fn mime(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "png" => "image/png",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "gif" => "image/gif",
        "jpg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return None,
    })
}

/// The domain's file in `dir`, an icon or the `none` marker.
fn cached(dir: &Path, domain: &str) -> Option<PathBuf> {
    EXTS.iter()
        .map(|ext| dir.join(format!("{domain}.{ext}")))
        .find(|p| p.is_file())
}

/// No file yet, or one past its time.
fn stale(dir: &Path, domain: &str, now: SystemTime) -> bool {
    let Some(path) = cached(dir, domain) else {
        return true;
    };
    let max = if path.extension().is_some_and(|e| e == "none") {
        RETRY
    } else {
        KEEP
    };
    std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .map_or(true, |at| now.duration_since(at).unwrap_or_default() >= max)
}

/// Replaces the domain's file with `found`, or the `none` marker.
fn save(dir: &Path, domain: &str, found: Option<&(&'static str, Vec<u8>)>) -> io::Result<()> {
    let (ext, bytes) = found.map_or(("none", &[][..]), |(ext, b)| (*ext, b.as_slice()));
    let part = dir.join(format!("{domain}.part"));
    std::fs::write(&part, bytes)?;
    for old in EXTS.iter().filter(|e| **e != ext) {
        match std::fs::remove_file(dir.join(format!("{domain}.{old}"))) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    std::fs::rename(&part, dir.join(format!("{domain}.{ext}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://www.example.com/start/").unwrap()
    }

    fn links(html: &str) -> Vec<String> {
        icon_links(html, &base())
            .into_iter()
            .map(String::from)
            .collect()
    }

    #[test]
    fn icon_links_resolve_and_rank() {
        let html = r#"<html><head>
            <link rel="stylesheet" href="/a.css">
            <LINK REL="shortcut icon" href="/favicon.ico">
            <link rel=icon sizes="32x32" href="icon-32.png">
            <link rel="icon" type="image/png" sizes="16x16 192x192" href='//cdn.example.com/i.png?a=1&amp;b=2'>
            <link rel="apple-touch-icon" href="/touch.png"/>
            <link rel="mask-icon" href="/mask.svg">
            <link rel="icon" href="data:image/png;base64,AAAA">
        </head>"#;
        assert_eq!(
            links(html),
            [
                "https://cdn.example.com/i.png?a=1&b=2",
                "https://www.example.com/touch.png",
                "https://www.example.com/start/icon-32.png",
                "https://www.example.com/favicon.ico",
            ]
        );
    }

    #[test]
    fn svg_icons_lead() {
        let html =
            r#"<link rel="icon" sizes="64x64" href="/64.png"><link rel="icon" href="/i.svg">"#;
        assert_eq!(
            links(html),
            [
                "https://www.example.com/i.svg",
                "https://www.example.com/64.png"
            ]
        );
    }

    #[test]
    fn pages_without_icons_give_nothing() {
        assert!(links("<html><link rel=preload href=x.js></html>").is_empty());
        assert!(links("<link rel=\"icon\"").is_empty(), "no href");
    }

    #[test]
    fn attributes_take_every_quoting() {
        assert_eq!(
            attributes(r#" rel=icon href="/a b.png" sizes='32x32' defer /"#),
            [
                ("rel".to_owned(), "icon".to_owned()),
                ("href".to_owned(), "/a b.png".to_owned()),
                ("sizes".to_owned(), "32x32".to_owned()),
                ("defer".to_owned(), String::new()),
            ]
        );
    }

    #[test]
    fn sniff_knows_the_formats() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n...."), Some("png"));
        assert_eq!(sniff(&[0, 0, 1, 0, 1, 0]), Some("ico"));
        assert_eq!(sniff(b"GIF89a"), Some("gif"));
        assert_eq!(sniff(&[0xff, 0xd8, 0xff, 0xe0]), Some("jpg"));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(sniff(b"\xef\xbb\xbf  <svg xmlns=..."), Some("svg"));
        assert_eq!(sniff(b"<?xml version=\"1.0\"?>\n<svg>"), Some("svg"));
        assert_eq!(sniff(b"<!doctype html><html>"), None);
        assert_eq!(sniff(b""), None);
    }

    #[test]
    fn unsafe_domains_are_refused() {
        assert!(is_safe("example.co.uk"));
        assert!(is_safe("1e100.net"));
        for bad in [
            "",
            "..",
            "../x",
            "a\\b",
            "a/b",
            "C:x",
            ".hidden",
            "Example.com",
        ] {
            assert!(!is_safe(bad), "{bad}");
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("parcel-favicon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn saving_replaces_the_old_file() {
        let dir = temp_dir("save");
        save(&dir, "example.com", None).unwrap();
        assert_eq!(
            cached(&dir, "example.com"),
            Some(dir.join("example.com.none"))
        );
        save(&dir, "example.com", Some(&("png", b"\x89PNG".to_vec()))).unwrap();
        assert_eq!(
            cached(&dir, "example.com"),
            Some(dir.join("example.com.png"))
        );
        assert!(!dir.join("example.com.none").exists());
        assert!(!dir.join("example.com.part").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn icons_and_misses_expire() {
        let dir = temp_dir("stale");
        // A minute ahead, so files written just after this still count as written before it.
        let now = SystemTime::now() + Duration::from_secs(60);
        assert!(stale(&dir, "example.com", now), "nothing cached");
        save(&dir, "example.com", None).unwrap();
        assert!(!stale(&dir, "example.com", now));
        assert!(stale(&dir, "example.com", now + RETRY));
        save(&dir, "example.com", Some(&("png", b"\x89PNG".to_vec()))).unwrap();
        assert!(!stale(&dir, "example.com", now + RETRY));
        assert!(stale(&dir, "example.com", now + KEEP));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Goes online: `cargo test -p parcel-service -- --ignored real_sites`.
    #[test]
    #[ignore = "fetches from real sites"]
    fn real_sites_have_icons() {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .build()
            .into();
        for domain in [
            "github.com",
            "youtube.com",
            "wikipedia.org",
            "steampowered.com",
        ] {
            let (ext, bytes) = fetch(&agent, domain).unwrap_or_else(|| panic!("{domain}"));
            println!("{domain}: {ext}, {} bytes", bytes.len());
        }
    }

    #[test]
    fn cached_icons_come_back_as_base64() {
        let dir = temp_dir("get");
        save(&dir, "youtube.com", Some(&("png", b"\x89PNG".to_vec()))).unwrap();
        let favicons = Favicons::spawn(dir.clone()).unwrap();
        let icon = favicons.get("YouTube").unwrap();
        assert_eq!(icon.mime, "image/png");
        assert_eq!(icon.data, "iVBORw==");
        assert_eq!(favicons.get("Local network"), None);
        drop(favicons);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
