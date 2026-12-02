use std::io::Cursor;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Rect, State, WebviewWindow,
};

use crate::live::{Graph, Live, app_colors, color_of};
use crate::{Link, ServiceState, pick_app};

const ICON_PNG: &[u8] = include_bytes!("../icons/32x32.png");
const BLUR_DEBOUNCE: Duration = Duration::from_millis(250);
const TRAY_MARGIN: i32 = 8;

/// Visual state badge stamped on the tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayBadge {
    Ok,
    Warn,
    Bad,
}

impl TrayBadge {
    #[must_use]
    pub fn from_service(state: &ServiceState) -> Self {
        match state {
            ServiceState::Connected { capture, .. } if capture.npcap => Self::Ok,
            ServiceState::Connected { .. } | ServiceState::Connecting => Self::Warn,
            ServiceState::Offline { .. } => Self::Bad,
        }
    }
}

/// Everything the `M3b` tray flyout draws.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayView {
    pub down_rate: u64,
    pub up_rate: u64,
    pub today_down: u64,
    pub today_up: u64,
    pub graph: Graph,
    pub apps: Vec<TrayApp>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayApp {
    pub path: String,
    pub name: String,
    pub color: Option<u8>,
    pub down: u64,
    pub up: u64,
    pub hosts: Vec<TrayHost>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayHost {
    pub host: String,
    pub service: Option<String>,
    pub color: Option<u8>,
    pub country: Option<String>,
    /// LAN and loopback rows: see `HostRate`.
    pub device: Option<String>,
    pub maker: Option<String>,
    pub addrs: Vec<String>,
    pub down: u64,
    pub up: u64,
}

/// Event sent to the main window when opened from the tray flyout or context menu.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Navigate {
    pub tab: Option<String>,
    pub open_settings: bool,
    pub open_npcap: bool,
}

/// Builds the 60-second tray flyout view from `live`.
#[must_use]
pub fn build_view(live: &Live) -> TrayView {
    let (graph, apps, (down_rate, up_rate), (today_down, today_up)) = live.tray_window();
    let colors = app_colors(apps.iter().map(|a| (a.path.as_str(), a.down, a.up)));
    let top_apps = apps
        .into_iter()
        .take(5)
        .map(|a| {
            let color = colors.get(&a.path).copied().flatten();
            let hosts = a
                .hosts
                .into_iter()
                .take(3)
                .map(|h| TrayHost {
                    host: h.host,
                    color: h.service.as_deref().and_then(color_of),
                    service: h.service,
                    country: h.country,
                    device: h.device,
                    maker: h.maker,
                    addrs: h.addrs,
                    down: h.down,
                    up: h.up,
                })
                .collect();
            TrayApp {
                path: a.path,
                name: a.name,
                color,
                down: a.down,
                up: a.up,
                hosts,
            }
        })
        .collect();
    TrayView {
        down_rate,
        up_rate,
        today_down,
        today_up,
        graph,
        apps: top_apps,
    }
}

/// Formats bytes per second to match `format.ts`: `4.1 MB/s`, `96.0 KB/s`, `120 KB/s`, `0 B/s`.
#[must_use]
pub fn format_rate(bytes_per_sec: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes_per_sec as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 || value >= 100.0 {
        format!("{:.0} {}/s", value.round(), UNITS[unit])
    } else {
        format!("{value:.1} {}/s", UNITS[unit])
    }
}

/// Tooltip text shown when hovering the Windows notification-area icon.
#[must_use]
pub fn tooltip_text(state: &ServiceState, down: u64, up: u64) -> String {
    match state {
        ServiceState::Connecting => "Parcel — connecting…".to_owned(),
        ServiceState::Offline { .. } => "Parcel — service offline".to_owned(),
        ServiceState::Connected { .. } => {
            format!("Parcel — ↓ {} · ↑ {}", format_rate(down), format_rate(up))
        }
    }
}

fn decode_base_icon() -> (Vec<u8>, u32, u32) {
    let mut decoder = png::Decoder::new(Cursor::new(ICON_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().expect("embedded 32x32 PNG header");
    let mut buf = vec![0; reader.output_buffer_size().expect("PNG buffer size")];
    let info = reader
        .next_frame(&mut buf)
        .expect("embedded 32x32 PNG frame");
    buf.truncate(info.buffer_size());
    (buf, info.width, info.height)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn stamp_badge(rgba: &mut [u8], w: u32, h: u32, badge: TrayBadge) {
    let dot = match badge {
        TrayBadge::Ok => return,
        TrayBadge::Warn => [0xf2u8, 0xc1, 0x4e],
        TrayBadge::Bad => [0xefu8, 0x6f, 0x6c],
    };
    let (cx, cy) = (f64::from(w) - 7.5, f64::from(h) - 7.5);
    let r_inner = 5.0;
    let r_outer = 6.6;
    for y in 0..h {
        for x in 0..w {
            let d = (f64::from(x) - cx).hypot(f64::from(y) - cy);
            if d > r_outer {
                continue;
            }
            let idx = ((y * w + x) * 4) as usize;
            let color = if d <= r_inner {
                dot
            } else {
                [0x12, 0x14, 0x18]
            };
            rgba[idx] = color[0];
            rgba[idx + 1] = color[1];
            rgba[idx + 2] = color[2];
            rgba[idx + 3] = 0xff;
        }
    }
}

fn build_icon(badge: TrayBadge) -> Image<'static> {
    let (mut rgba, w, h) = decode_base_icon();
    stamp_badge(&mut rgba, w, h, badge);
    Image::new_owned(rgba, w, h)
}

#[derive(Debug, Clone, Copy)]
struct Anchor {
    x: i32,
    y: i32,
    min_y: i32,
    max_y: i32,
    above: bool,
}

pub struct TrayState {
    icon: TrayIcon,
    badge: Mutex<TrayBadge>,
    last_blur: Mutex<Option<Instant>>,
    anchor: Mutex<Option<Anchor>>,
}

/// Builds the tray icon, right-click menu, and left-click flyout toggle.
///
/// # Errors
/// When the menu or tray icon fails to register with the OS.
pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Parcel", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Parcel", true, None::<&str>)?;
    let note = MenuItem::with_id(
        app,
        "note",
        "Capture service keeps recording",
        false,
        None::<&str>,
    )?;
    let menu = Menu::with_items(app, &[&open, &settings, &sep, &quit, &note])?;

    let icon = TrayIconBuilder::with_id("main")
        .icon(build_icon(TrayBadge::Warn))
        .tooltip("Parcel — connecting…")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => {
                show_main(app, Navigate::default());
            }
            "settings" => {
                show_main(
                    app,
                    Navigate {
                        open_settings: true,
                        ..Navigate::default()
                    },
                );
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } => toggle_flyout(tray.app_handle(), rect),
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                let app = tray.app_handle();
                // Windows follows the double-click with one more click-up: don't reopen the flyout.
                record_blur(app);
                show_main(app, Navigate::default());
            }
            _ => {}
        })
        .build(app)?;

    app.manage(TrayState {
        icon,
        badge: Mutex::new(TrayBadge::Warn),
        last_blur: Mutex::new(None),
        anchor: Mutex::new(None),
    });
    Ok(())
}

/// Records when the tray flyout lost focus so clicking the icon doesn't re-open it at once.
pub fn record_blur(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayState>() {
        *state.last_blur.lock().expect("blur lock") = Some(Instant::now());
    }
}

/// Refreshes the tray icon badge, live tooltip, and flyout stream (if open).
pub fn update_status(app: &AppHandle, service: &ServiceState, down: u64, up: u64) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    let next_badge = TrayBadge::from_service(service);
    {
        let mut badge = state.badge.lock().expect("badge lock");
        if *badge != next_badge {
            *badge = next_badge;
            if let Err(e) = state.icon.set_icon(Some(build_icon(next_badge))) {
                eprintln!("tray icon: {e}");
            }
        }
    }
    if let Err(e) = state
        .icon
        .set_tooltip(Some(&tooltip_text(service, down, up)))
    {
        eprintln!("tray tooltip: {e}");
    }
}

/// Emits the latest `tray` snapshot when the flyout window is open.
pub fn emit_tray(app: &AppHandle) {
    let Some(win) = app.get_webview_window("tray") else {
        return;
    };
    if !win.is_visible().unwrap_or(false) {
        return;
    }
    let view = {
        let link = app.state::<Link>();
        let live = link.live.lock().expect("live lock");
        build_view(&live)
    };
    if let Err(e) = win.emit("tray", view) {
        eprintln!("emit tray: {e}");
    }
}

fn toggle_flyout(app: &AppHandle, icon_rect: Rect) {
    let Some(win) = app.get_webview_window("tray") else {
        return;
    };
    let state = app.state::<TrayState>();
    let blurred_recently = state
        .last_blur
        .lock()
        .expect("blur lock")
        .take()
        .is_some_and(|t| t.elapsed() < BLUR_DEBOUNCE);
    if win.is_visible().unwrap_or(false) || blurred_recently {
        let _ = win.hide();
        return;
    }

    let view = {
        let link = app.state::<Link>();
        let live = link.live.lock().expect("live lock");
        build_view(&live)
    };
    let svc = app.state::<Link>().state.lock().expect("link lock").clone();
    let _ = win.emit("tray", view);
    let _ = win.emit("service", svc);

    position_flyout(&win, &state, icon_rect);
    let _ = win.show();
    let _ = win.set_focus();
}

#[allow(clippy::cast_possible_wrap)]
fn position_flyout(win: &WebviewWindow, state: &TrayState, icon_rect: Rect) {
    let scale = win.scale_factor().unwrap_or(1.0);
    let icon_pos = icon_rect.position.to_physical::<i32>(scale);
    let icon_size = icon_rect.size.to_physical::<u32>(scale);
    let win_size = win
        .outer_size()
        .unwrap_or(tauri::PhysicalSize::new(380, 400));

    let monitor = win
        .available_monitors()
        .ok()
        .and_then(|ms| {
            let cx = icon_pos.x + (icon_size.width as i32) / 2;
            let cy = icon_pos.y + (icon_size.height as i32) / 2;
            ms.into_iter().find(|m| {
                let p = m.position();
                let s = m.size();
                cx >= p.x && cx < p.x + s.width as i32 && cy >= p.y && cy < p.y + s.height as i32
            })
        })
        .or_else(|| win.current_monitor().ok().flatten());

    let (min_x, min_y, max_x, max_y) = if let Some(m) = monitor {
        let w = m.work_area();
        (
            w.position.x + TRAY_MARGIN,
            w.position.y + TRAY_MARGIN,
            w.position.x + w.size.width as i32 - TRAY_MARGIN,
            w.position.y + w.size.height as i32 - TRAY_MARGIN,
        )
    } else {
        (
            TRAY_MARGIN,
            TRAY_MARGIN,
            1920 - TRAY_MARGIN,
            1080 - TRAY_MARGIN,
        )
    };

    let center_x = icon_pos.x + (icon_size.width as i32) / 2;
    let x = (center_x - win_size.width as i32 / 2)
        .clamp(min_x, (max_x - win_size.width as i32).max(min_x));
    let above_y = icon_pos.y - win_size.height as i32 - TRAY_MARGIN;
    let above = above_y >= min_y;
    let y = if above {
        above_y
    } else {
        (icon_pos.y + icon_size.height as i32 + TRAY_MARGIN)
            .clamp(min_y, (max_y - win_size.height as i32).max(min_y))
    };

    let anchor_y = if above {
        (icon_pos.y - TRAY_MARGIN).min(max_y)
    } else {
        y
    };
    *state.anchor.lock().expect("anchor lock") = Some(Anchor {
        x,
        y: anchor_y,
        min_y,
        max_y,
        above,
    });
    let _ = win.set_position(PhysicalPosition::new(x, y));
}

fn show_main(app: &AppHandle, nav: Navigate) {
    if let Some(tray) = app.get_webview_window("tray") {
        let _ = tray.hide();
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
        let _ = main.emit("navigate", nav);
    }
}

#[tauri::command]
pub fn tray_view(link: State<'_, Link>) -> TrayView {
    let live = link.live.lock().expect("live lock");
    build_view(&live)
}

#[tauri::command]
pub fn open_main(
    app: AppHandle,
    tab: Option<String>,
    app_path: Option<String>,
    open_settings: bool,
    open_npcap: bool,
) {
    if app_path.is_some() {
        pick_app(&app, app_path);
    }
    show_main(
        &app,
        Navigate {
            tab,
            open_settings,
            open_npcap,
        },
    );
}

#[tauri::command]
#[allow(clippy::cast_possible_truncation)]
pub fn resize_tray(app: AppHandle, height: f64) {
    let Some(win) = app.get_webview_window("tray") else {
        return;
    };
    let h = height.clamp(160.0, 620.0).ceil();
    let _ = win.set_size(LogicalSize::new(380.0, h));
    if let Some(state) = app.try_state::<TrayState>()
        && let Some(anchor) = *state.anchor.lock().expect("anchor lock")
        && let Ok(size) = win.outer_size()
    {
        let h_px = size.height.cast_signed();
        let y = if anchor.above {
            (anchor.y - h_px).max(anchor.min_y)
        } else {
            anchor.y.min((anchor.max_y - h_px).max(anchor.min_y))
        };
        let _ = win.set_position(PhysicalPosition::new(anchor.x, y));
    }
}

#[tauri::command]
pub fn hide_tray(app: AppHandle) {
    if let Some(win) = app.get_webview_window("tray") {
        let _ = win.hide();
    }
}

#[cfg(test)]
mod tests {
    use parcel_ipc::messages::{AppRate, Capture, HostRate, Tick};

    use super::*;

    fn host(name: &str, down: u64) -> HostRate {
        HostRate {
            host: name.into(),
            service: Some(name.into()),
            country: Some("US".into()),
            down,
            up: down / 10,
            ..HostRate::default()
        }
    }

    fn app(path: &str, hosts: Vec<HostRate>) -> AppRate {
        AppRate {
            path: path.into(),
            name: path.rsplit('\\').next().unwrap().into(),
            down: hosts.iter().map(|h| h.down).sum(),
            up: hosts.iter().map(|h| h.up).sum(),
            hosts,
            ..AppRate::default()
        }
    }

    #[test]
    fn builds_top_five_apps_and_top_three_hosts() {
        let mut live = Live::default();
        live.reset(true);
        let apps: Vec<AppRate> = (0..7)
            .map(|k| {
                let hosts = (0..5)
                    .map(|j| host(&format!("h{k}-{j}.com"), 100 * (5 - j) + (7 - k)))
                    .collect();
                app(&format!(r"C:\app{k}.exe"), hosts)
            })
            .collect();
        live.push(Tick {
            at: 1_795_440_000_000,
            down: 5000,
            up: 500,
            apps,
            ends: Vec::new(),
        });
        let view = build_view(&live);
        assert_eq!(view.apps.len(), 5);
        assert_eq!(view.apps[0].hosts.len(), 3);
        assert_eq!(view.graph.down.len(), 60);
        assert_eq!((view.down_rate, view.up_rate), (5000, 500));
    }

    #[test]
    fn formats_live_tooltip_and_badge_icon() {
        let connected = ServiceState::Connected {
            service: "0.1".into(),
            capture: Capture {
                npcap: true,
                etw: true,
            },
        };
        assert_eq!(
            tooltip_text(&connected, 4_100_000, 96_000),
            "Parcel — ↓ 4.1 MB/s · ↑ 96.0 KB/s"
        );
        assert_eq!(
            tooltip_text(&ServiceState::Connecting, 0, 0),
            "Parcel — connecting…"
        );
        assert_eq!(
            tooltip_text(
                &ServiceState::Offline {
                    reason: "stopped".into()
                },
                0,
                0
            ),
            "Parcel — service offline"
        );
        let (mut rgba, w, h) = decode_base_icon();
        assert_eq!((w, h), (32, 32));
        stamp_badge(&mut rgba, w, h, TrayBadge::Warn);
        let idx = ((25 * 32 + 25) * 4) as usize;
        assert_eq!(&rgba[idx..idx + 4], &[0xf2, 0xc1, 0x4e, 0xff]);
    }
}
