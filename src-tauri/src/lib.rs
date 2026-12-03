use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use parcel_ipc::frame::Error;
use parcel_ipc::messages::{AppRate, Capture, HostDetail, Reply, Request, Status, Storage, Tick};
use parcel_ipc::pipe::{Connection, PIPE_NAME, Requester};
use percent_encoding::percent_decode_str;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::app_stats::{AppStats, ProcessMonitor};
use crate::breakdown::{BreakdownView, By, Group};
use crate::flow::{FlowDir, FlowGroup, FlowPick, FlowView};
use crate::history::HistoryView;
use crate::home::HomeLocation;
use crate::host::{HostView, Scope};
use crate::live::{Live, Range, local_midnight, merge_usage};
use crate::map::MapView;
use crate::settings::Settings;
use crate::setup::Setup;

mod app_stats;
mod breakdown;
mod elevate;
mod flow;
mod history;
mod home;
mod host;
mod icons;
mod live;
mod map;
mod settings;
mod setup;
mod tray;
mod updater;

/// The settings sheet's choices and where they're saved.
struct Prefs {
    path: PathBuf,
    current: Mutex<Settings>,
}

/// The UI's link to `parcel-service`, mirrored to the frontend as the `service` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
enum ServiceState {
    Connecting,
    Connected { service: String, capture: Capture },
    Offline { reason: String },
}

struct Link {
    state: Mutex<ServiceState>,
    requester: Mutex<Option<Requester>>,
    live: Mutex<Live>,
}

#[tauri::command]
fn service_state(link: State<'_, Link>) -> ServiceState {
    link.state.lock().expect("link lock").clone()
}

fn requester(link: &Link) -> Result<Requester, String> {
    link.requester
        .lock()
        .expect("link lock")
        .clone()
        .ok_or_else(|| "the service isn't connected".to_owned())
}

/// The History tab's bars over the last `days` local days, or every recorded day when `None`;
/// only `host`'s traffic when set.
#[tauri::command]
async fn history(
    link: State<'_, Link>,
    days: Option<i64>,
    host: Option<String>,
) -> Result<HistoryView, String> {
    let today = history::day_of(now_millis(), local_offset());
    let from = days.map(|d| today - d + 1);
    let request = Request::Daily {
        from: from.unwrap_or(i64::MIN),
        to: today,
        host,
    };
    match requester(&link)?.request(request).await {
        Ok(Reply::Daily { days }) => Ok(history::view(&days, from, today)),
        Ok(Reply::Error { message }) => Err(message),
        Ok(other) => Err(format!("unexpected reply {other:?}")),
        Err(e) => Err(e.to_string()),
    }
}

/// History totals per app and host over local days `from` to `to` (both included), busiest
/// first; only `host`'s traffic when set.
#[tauri::command]
async fn usage(
    link: State<'_, Link>,
    from: i64,
    to: i64,
    host: Option<String>,
) -> Result<Vec<AppRate>, String> {
    let (from, to) = history::day_span(from, to, local_offset());
    match requester(&link)?
        .request(Request::Usage { from, to, host })
        .await
    {
        Ok(Reply::Usage { apps }) => Ok(apps),
        Ok(Reply::Error { message }) => Err(message),
        Ok(other) => Err(format!("unexpected reply {other:?}")),
        Err(e) => Err(e.to_string()),
    }
}

/// The last host-detail answer from history; it holds for the rest of its minute.
#[derive(Default)]
struct HostCache(Mutex<Option<(Request, HostDetail)>>);

/// The R10 host drawer for `host` over `scope`.
#[tauri::command]
async fn host_detail(app: AppHandle, host: String, scope: Scope) -> Result<HostView, String> {
    let now = now_millis();
    let offset = local_offset();
    let today = history::day_of(now, offset);
    let as_of = host::as_of(now);
    let request = host::request(&host, scope, as_of, today);
    let cached = app
        .state::<HostCache>()
        .0
        .lock()
        .expect("host cache lock")
        .as_ref()
        .filter(|(r, _)| *r == request)
        .map(|(_, d)| d.clone());
    let stored = match cached {
        Some(d) => d,
        None => {
            let link = app.state::<Link>();
            let d = match requester(&link)?.request(request.clone()).await {
                Ok(Reply::HostDetail(d)) => *d,
                Ok(Reply::Error { message }) => return Err(message),
                Ok(other) => return Err(format!("unexpected reply {other:?}")),
                Err(e) => return Err(e.to_string()),
            };
            *app.state::<HostCache>().0.lock().expect("host cache lock") =
                Some((request, d.clone()));
            d
        }
    };
    let link = app.state::<Link>();
    let live = link.live.lock().expect("live lock");
    let ticks = host::narrow(live.ticks(), &host);
    let colors: HashMap<String, Option<u8>> = live
        .view()
        .apps
        .into_iter()
        .map(|a| (a.path, a.color))
        .collect();
    drop(live);
    Ok(host::build(
        &host,
        &host::Inputs {
            scope,
            stored: &stored,
            as_of,
            live: &ticks,
            colors: &colors,
            now,
            offset,
            today,
        },
    ))
}

async fn ask_status(requester: &Requester, request: Request) -> Result<Status, String> {
    match requester.request(request).await {
        Ok(Reply::Status(status)) => Ok(status),
        Ok(Reply::Error { message }) => Err(message),
        Ok(other) => Err(format!("unexpected reply {other:?}")),
        Err(e) => Err(e.to_string()),
    }
}

/// DB-IP month and history size, for the settings sheet.
#[tauri::command]
async fn status(link: State<'_, Link>) -> Result<Status, String> {
    ask_status(&requester(&link)?, Request::Status).await
}

/// Starts a DB-IP check; poll `status` until `geoChecking` clears.
#[tauri::command]
async fn update_geo(link: State<'_, Link>) -> Result<Status, String> {
    ask_status(&requester(&link)?, Request::UpdateGeo).await
}

/// What the history database holds, part by part.
#[tauri::command]
async fn storage(link: State<'_, Link>) -> Result<Storage, String> {
    match requester(&link)?.request(Request::Storage).await {
        Ok(Reply::Storage(s)) => Ok(s),
        Ok(Reply::Error { message }) => Err(message),
        Ok(other) => Err(format!("unexpected reply {other:?}")),
        Err(e) => Err(e.to_string()),
    }
}

/// Deletes recorded history more than `older_than_days` local days old (all of it when
/// `None`), then refreshes the Live tab's "today".
#[tauri::command]
async fn clear_history(app: AppHandle, older_than_days: Option<i64>) -> Result<Status, String> {
    let requester = requester(&app.state::<Link>())?;
    let today = history::day_of(now_millis(), local_offset());
    let before = older_than_days.map(|n| today - n.max(1));
    let status = ask_status(&requester, Request::ClearHistory { before }).await?;
    if let Err(e) = refresh_today(&app, &requester).await {
        eprintln!("today's totals after clearing: {e}");
    }
    emit_live(&app);
    Ok(status)
}

#[tauri::command]
fn get_settings(prefs: State<'_, Prefs>) -> Settings {
    prefs.current.lock().expect("prefs lock").clone()
}

/// Saves the settings and tells every window.
#[tauri::command]
fn set_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    let prefs = app.state::<Prefs>();
    settings.save(&prefs.path)?;
    *prefs.current.lock().expect("prefs lock") = settings.clone();
    app.emit("settings", settings).map_err(|e| e.to_string())
}

#[tauri::command]
fn home_presets() -> Vec<HomeLocation> {
    home::presets()
}

/// Merged per-app and per-host totals over `range` (`5m` live window, or history + live seconds).
pub(crate) async fn range_apps(app: &AppHandle, range: Range) -> Result<Vec<AppRate>, String> {
    let link = app.state::<Link>();
    if range == Range::Minutes5 {
        return Ok(link
            .live
            .lock()
            .expect("live lock")
            .recent_usage(live::WINDOW));
    }
    let now = now_millis();
    let (step, slots) = range.bins();
    let span = u64::try_from(slots).unwrap_or(1) * step;
    let from = now.saturating_sub(span);
    let as_of = now / 60_000 * 60_000;
    let requester = requester(&link)?;
    let request = Request::Usage {
        from,
        to: now,
        host: None,
    };
    let mut apps = match requester.request(request).await {
        Ok(Reply::Usage { apps }) => apps,
        Ok(Reply::Error { message }) => return Err(message),
        Ok(other) => return Err(format!("unexpected reply {other:?}")),
        Err(e) => return Err(e.to_string()),
    };
    let tail = link.live.lock().expect("live lock").ticks_after(as_of);
    merge_usage(&mut apps, tail);
    Ok(apps)
}

#[tauri::command]
async fn map_view(
    app: AppHandle,
    range: Range,
    app_filter: Option<String>,
) -> Result<MapView, String> {
    let apps = range_apps(&app, range).await?;
    let (home, home_auto) = match app
        .state::<Prefs>()
        .current
        .lock()
        .expect("prefs lock")
        .home
        .clone()
    {
        Some(h) => (h, false),
        None => (home::default_home(local_offset()), true),
    };
    let link = app.state::<Link>();
    let live = link.live.lock().expect("live lock");
    let rates = live.current_rates();
    let active = if range == Range::Minutes5 {
        live.active_hosts(8)
    } else {
        std::collections::HashSet::new()
    };
    Ok(map::build(
        range,
        &apps,
        &active,
        app_filter.as_deref(),
        home,
        home_auto,
        rates,
    ))
}

#[tauri::command]
async fn flow_view(
    app: AppHandle,
    range: Range,
    group: FlowGroup,
    dir: FlowDir,
    pick: Option<FlowPick>,
) -> Result<FlowView, String> {
    let apps = range_apps(&app, range).await?;
    Ok(flow::build(range, group, dir, &apps, pick))
}

/// Picks the app whose hosts the Live tab lists; `None` follows the busiest.
pub(crate) fn pick_app(app: &AppHandle, path: Option<String>) {
    app.state::<Link>()
        .live
        .lock()
        .expect("live lock")
        .select(path);
    emit_live(app);
    spawn_refresh_range(app.clone());
}

#[tauri::command]
fn select_app(app: AppHandle, path: Option<String>) {
    pick_app(&app, path);
}

/// The R13 K3 breakdown behind a KPI, at the newest second.
#[tauri::command]
fn breakdown(link: State<'_, Link>, by: By, group: Group) -> BreakdownView {
    let live = link.live.lock().expect("live lock");
    let ticks: Vec<&Tick> = live.held().collect();
    let today = live.today_usage();
    let colors: HashMap<String, Option<u8>> = live
        .view()
        .apps
        .into_iter()
        .map(|a| (a.path, a.color))
        .collect();
    breakdown::build(
        &breakdown::Inputs {
            ticks: &ticks,
            today: &today,
            colors: &colors,
            npcap: live.npcap(),
        },
        by,
        group,
    )
}

/// Switches the Live tab's range and fetches its history.
#[tauri::command]
fn set_range(app: AppHandle, range: Range) {
    app.state::<Link>()
        .live
        .lock()
        .expect("live lock")
        .set_range(range);
    emit_live(&app);
    spawn_refresh_range(app);
}

/// Holds the Live tab at `at` (ms), or follows the newest second again (`None`, or past it).
#[tauri::command]
fn pan_live(app: AppHandle, at: Option<u64>) {
    let long = {
        let link = app.state::<Link>();
        let mut live = link.live.lock().expect("live lock");
        live.set_pan(at);
        live.range() != Range::Minutes5
    };
    emit_live(&app);
    if long {
        spawn_refresh_range(app);
    }
}

fn spawn_refresh_range(app: AppHandle) {
    let Ok(requester) = requester(&app.state::<Link>()) else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        if let Err(e) = refresh_range(&app, &requester).await {
            eprintln!("range history: {e}");
        }
    });
}

/// Fetches the Live range's bins from history, with hosts for the app the view lists, then
/// sends the view. Asks twice when the listed app changes with the history (no pick: the busiest).
async fn refresh_range(app: &AppHandle, requester: &Requester) -> Result<(), Error> {
    for _ in 0..2 {
        let (range, pan, listed) = {
            let link = app.state::<Link>();
            let live = link.live.lock().expect("live lock");
            (live.range(), live.pan(), live.view().selected)
        };
        if range == Range::Minutes5 {
            return Ok(());
        }
        let (step, slots) = range.bins();
        let now = now_millis();
        let end = pan.unwrap_or(now);
        let from = (end / step * step).saturating_sub((slots as u64 - 1) * step);
        let to = pan.map_or(now, |_| from + slots as u64 * step);
        let as_of = (now / 60_000 * 60_000).min(to);
        let request = Request::Series {
            from,
            to,
            step,
            hosts_of: listed.clone(),
        };
        match requester.request(request).await? {
            Reply::Series { bins } => {
                let link = app.state::<Link>();
                let mut live = link.live.lock().expect("live lock");
                live.set_history(range, pan, bins, as_of);
                if live.view().selected == listed {
                    break;
                }
            }
            other => {
                eprintln!("range history: {other:?}");
                return Ok(());
            }
        }
    }
    emit_live(app);
    Ok(())
}

/// Icons served on `icon://`, kept for the app's lifetime: exe icons drawn once per path (`None`
/// when the exe has none), site icons once the service has one.
#[derive(Default)]
struct IconCache {
    apps: Mutex<HashMap<String, Option<Icon>>>,
    sites: Mutex<HashMap<String, Icon>>,
}

/// An image and its MIME type.
type Icon = (String, Vec<u8>);

/// `icon://localhost/app/<exe path>` or `.../site/<service>`, the key percent-encoded.
async fn icon(app: &AppHandle, uri_path: &str) -> Option<Icon> {
    let Ok(decoded) = percent_decode_str(uri_path.trim_start_matches('/')).decode_utf8() else {
        eprintln!("icon: bad path {uri_path}");
        return None;
    };
    let Some((kind, key)) = decoded.split_once('/') else {
        eprintln!("icon: bad path {decoded}");
        return None;
    };
    let cache = app.state::<IconCache>();
    match kind {
        "app" => {
            if let Some(found) = cache.apps.lock().expect("icon lock").get(key) {
                return found.clone();
            }
            let path = key.to_owned();
            let drawn = tauri::async_runtime::spawn_blocking(move || {
                icons::exe_icon(&path, icons::APP_ICON_SIZE)
            })
            .await;
            let found = match drawn {
                Ok(Ok(png)) => Some(("image/png".to_owned(), png)),
                Ok(Err(e)) => {
                    eprintln!("app icon: {e}");
                    None
                }
                Err(e) => {
                    eprintln!("app icon {key}: {e}");
                    None
                }
            };
            cache
                .apps
                .lock()
                .expect("icon lock")
                .insert(key.to_owned(), found.clone());
            found
        }
        "site" => {
            if let Some(found) = cache.sites.lock().expect("icon lock").get(key) {
                return Some(found.clone());
            }
            let request = Request::Icon {
                service: key.to_owned(),
            };
            let reply = requester(&app.state::<Link>()).ok()?.request(request).await;
            let found = match reply {
                Ok(Reply::Icon { icon: Some(icon) }) => {
                    match base64::engine::general_purpose::STANDARD.decode(&icon.data) {
                        Ok(bytes) => (icon.mime, bytes),
                        Err(e) => {
                            eprintln!("site icon {key}: {e}");
                            return None;
                        }
                    }
                }
                Ok(Reply::Icon { icon: None }) => return None,
                Ok(other) => {
                    eprintln!("site icon {key}: unexpected reply {other:?}");
                    return None;
                }
                Err(e) => {
                    eprintln!("site icon {key}: {e}");
                    return None;
                }
            };
            cache
                .sites
                .lock()
                .expect("icon lock")
                .insert(key.to_owned(), found.clone());
            Some(found)
        }
        _ => {
            eprintln!("icon: unknown kind {kind}");
            None
        }
    }
}

/// A miss is a 404 the webview won't cache, so the tile can ask again later.
fn icon_response(found: Option<Icon>) -> tauri::http::Response<Vec<u8>> {
    let builder = tauri::http::Response::builder();
    match found {
        Some((mime, bytes)) => builder
            .header(tauri::http::header::CONTENT_TYPE, mime)
            .header(tauri::http::header::CACHE_CONTROL, "max-age=86400")
            .body(bytes),
        None => builder
            .status(404)
            .header(tauri::http::header::CACHE_CONTROL, "no-store")
            .body(Vec::new()),
    }
    .expect("static headers are valid")
}

fn emit_live(app: &AppHandle) {
    let link = app.state::<Link>();
    let view = link.live.lock().expect("live lock").view();
    let (down, up) = (view.kpis.down, view.kpis.up);
    if let Err(e) = app.emit("live", view) {
        eprintln!("emit live: {e}");
    }
    let state = link.state.lock().expect("link lock").clone();
    tray::update_status(app, &state, down, up);
    tray::emit_tray(app);
}

fn set_state(app: &AppHandle, state: ServiceState) {
    let link = app.state::<Link>();
    let mut current = link.state.lock().expect("link lock");
    if *current == state {
        return;
    }
    current.clone_from(&state);
    drop(current);
    let (down, up) = link.live.lock().expect("live lock").current_rates();
    tray::update_status(app, &state, down, up);
    if let Err(e) = app.emit("service", state) {
        eprintln!("emit service: {e}");
    }
}

fn set_requester(app: &AppHandle, requester: Option<Requester>) {
    *app.state::<Link>().requester.lock().expect("link lock") = requester;
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn local_offset() -> i64 {
    time::UtcOffset::current_local_offset().map_or(0, |o| i64::from(o.whole_seconds()))
}

/// Sets the Live tab's "today" totals from history. `Err` only when the link failed.
async fn refresh_today(app: &AppHandle, requester: &Requester) -> Result<(), Error> {
    let now = now_millis();
    // History holds whole minutes; ticks after the minute's start are added live.
    let as_of = now / 60_000 * 60_000;
    let from = local_midnight(now, local_offset());
    let request = Request::Usage {
        from,
        to: now,
        host: None,
    };
    match requester.request(request).await? {
        Reply::Usage { apps } => {
            app.state::<Link>()
                .live
                .lock()
                .expect("live lock")
                .set_today(apps, as_of);
        }
        other => eprintln!("today's totals: {other:?}"),
    }
    Ok(())
}

/// Keeps the Live tab's "today" totals and range in step with history, once a minute, just
/// after the service has written the minute.
async fn follow_history(app: AppHandle, requester: Requester) {
    loop {
        if let Err(e) = refresh_today(&app, &requester).await {
            eprintln!("today's totals: {e}");
            return;
        }
        if let Err(e) = refresh_range(&app, &requester).await {
            eprintln!("range history: {e}");
            return;
        }
        let into_minute = now_millis() % 60_000;
        tokio::time::sleep(Duration::from_millis(62_000 - into_minute)).await;
    }
}

/// Stays connected to the service for the app's lifetime, sending the Live view every second.
async fn keep_linked(app: AppHandle) {
    loop {
        match Connection::open(PIPE_NAME).await {
            Ok(mut conn) => {
                let greeting = std::mem::take(&mut conn.greeting);
                {
                    let link = app.state::<Link>();
                    let mut live = link.live.lock().expect("live lock");
                    live.reset(greeting.capture.npcap);
                    for tick in greeting.recent {
                        live.push(tick);
                    }
                }
                set_requester(&app, Some(conn.requester()));
                set_state(
                    &app,
                    ServiceState::Connected {
                        service: greeting.service,
                        capture: greeting.capture,
                    },
                );
                emit_live(&app);
                let today = tokio::spawn(follow_history(app.clone(), conn.requester()));
                let reason = loop {
                    match conn.next().await {
                        Ok(Some(tick)) => {
                            app.state::<Link>()
                                .live
                                .lock()
                                .expect("live lock")
                                .push(tick);
                            emit_live(&app);
                        }
                        Ok(None) => break "the service stopped".to_owned(),
                        Err(e) => break e.to_string(),
                    }
                };
                today.abort();
                set_requester(&app, None);
                set_state(&app, ServiceState::Offline { reason });
            }
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                set_state(
                    &app,
                    ServiceState::Offline {
                        reason: "the service isn't running".to_owned(),
                    },
                );
            }
            Err(e) => set_state(
                &app,
                ServiceState::Offline {
                    reason: e.to_string(),
                },
            ),
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

struct Monitor(Mutex<ProcessMonitor>);

/// Parcel's own CPU and memory across the app, WebView2, and `parcel-service`.
#[tauri::command]
async fn app_stats(monitor: State<'_, Monitor>) -> Result<AppStats, String> {
    monitor.0.lock().expect("monitor lock").sample()
}

/// Starts the Parcel app.
///
/// # Panics
/// When Tauri fails to start.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("icon", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_owned();
            tauri::async_runtime::spawn(async move {
                responder.respond(icon_response(icon(&app, &path).await));
            });
        })
        .manage(IconCache::default())
        .manage(HostCache::default())
        .manage(updater::PendingUpdate::default())
        .manage(Monitor(Mutex::new(ProcessMonitor::new(std::process::id()))))
        .manage(Link {
            state: Mutex::new(ServiceState::Connecting),
            requester: Mutex::new(None),
            live: Mutex::new(Live::default()),
        })
        .setup(|app| {
            let config = app.path().app_config_dir()?;
            app.manage(Setup::new(&config));
            let path = config.join("settings.json");
            let settings = Settings::load(&path).unwrap_or_else(|e| {
                eprintln!("settings: {e}; using the defaults");
                Settings::default()
            });
            app.manage(Prefs {
                path,
                current: Mutex::new(settings),
            });
            tray::setup(app.handle())?;
            tauri::async_runtime::spawn(keep_linked(app.handle().clone()));
            // Windows are built last (`create: false` in the config): a page's first command
            // must find every piece of state managed.
            for window in app.config().app.windows.clone() {
                tauri::WebviewWindowBuilder::from_config(app, &window)?.build()?;
            }
            Ok(())
        })
        .on_window_event(|window, event| match (window.label(), event) {
            ("main", tauri::WindowEvent::CloseRequested { api, .. }) => {
                api.prevent_close();
                let _ = window.hide();
            }
            ("tray", tauri::WindowEvent::Focused(false)) => {
                tray::record_blur(window.app_handle());
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            service_state,
            history,
            usage,
            host_detail,
            breakdown,
            select_app,
            set_range,
            pan_live,
            map_view,
            flow_view,
            home_presets,
            tray::tray_view,
            tray::open_main,
            tray::resize_tray,
            tray::hide_tray,
            status,
            update_geo,
            clear_history,
            storage,
            get_settings,
            set_settings,
            setup::setup_view,
            setup::finish_setup,
            setup::install_service,
            setup::install_npcap,
            updater::update_check,
            updater::update_install,
            app_stats
        ])
        .run(tauri::generate_context!())
        .expect("error while running Parcel");
}
