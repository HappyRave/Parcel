# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Parcel is a lightweight desktop network monitor. It shows live PC network traffic and where it goes:
per remote host, with the company/service logo, geographic origin, packet counts and data volume.
The look takes inspiration from GlassWire's mechanics (live traffic graph, per-app / per-host
breakdown) but is our own design, not a copy of its visuals.

**State (2026-11-30):** capture, attribution, naming, GeoIP, history and the Windows service
work. The service (installed, or in console mode) runs Npcap (packets, DNS and SNI names), ETW
(per-process transfers + DNS-client names, admin only) and a 1 s socket-table poll into the
engine, which sends per-second ticks by app and remote host over the pipe and records them to
SQLite. The app's Live tab is the R3 home mock: custom title bar (tabs, npcap / etw / service
pills, own window buttons), KPI row, the mirrored by-app graph over 5 minutes (H3 scales, by app
| 2 colours, hover tooltip), apps over 5 minutes and the picked app's hosts (icon tiles,
stamps, network, packets, 60 s sparkline). The S1 settings sheet, History Y1, the icon tiles,
first run (R7 W1), Map (R8 A1 dot-matrix), Flow (R8 F1), the tray flyout (R8 M3b), the per-machine
NSIS installer (registers/stops/removes the `Parcel` service) and the Tauri GitHub Releases updater
work. Update this file as pieces land.

First run (R7 W1, built 2026-11-30): `src-tauri/src/setup.rs` turns the link, the service's
`Status` and the app's own jobs into a `SetupView` (service / npcap / geo steps: ready, needed
with the last error, busy with a phase and bytes, unknown), command `setup_view`, polled by
`lib/setup/Setup.svelte` (+ `Rail.svelte`). The wizard opens on first launch when a step is
needed; when nothing is, first run ends by itself. First run is over once `setup-done` exists in
the app config folder (`finish_setup`). `install_service` runs the `parcel-service.exe` next to
the app (`elevate.rs`: ShellExecuteEx "runas", one UAC prompt) with `install`, which also
repairs an existing registration (points it at this exe, starts it). `install_npcap` asks the
service for the installer (`Request::FetchNpcap`: `npcap_fetch.rs` reads npcap.com's home page
for `dist/npcap-<version>.exe`, downloads it to `npcap\` in the data folder and checks its
Authenticode signature with WinVerifyTrust; ignored test `real_installer_downloads_and_checks_out`),
then opens it elevated and waits. Every run polls every 3 s (`npcap::AdapterWatch`) and restarts
its capture in-process (`runner::session`; the live seconds survive, clients reconnect) when
Npcap is ready (wpcap.dll + the `npcap` driver running) and a hardware adapter is up that the
capture didn't see at its start (Npcap just installed, an adapter plugged in or back), or when a
capture thread failed (adapter removed, e.g. a USB NIC during a router restart). An adapter that
only goes down keeps its thread. DB-IP downloads
report bytes (`Status.geo_progress`). Later, the "Not recording" banner opens the service step
and the "ETW only" banner the Npcap step. `pnpm package` builds the release service, ships it as a
Tauri sidecar (`tauri.bundle.conf.json`, `scripts/sidecar.mjs`), builds the signed NSIS installer,
and writes `latest.json` locally; GitHub Actions (`.github/workflows/release.yml`) builds and
publishes releases on `v*` tags. In dev the app finds the service in `target\debug`. `/?mock&firstrun`
runs the wizard against the fake backend.

Icons (R6 I3, built 2026-11-30): `Tile.svelte` shows an icon on a paper plate (apps ringed in
their colour), a letter tile until it loads or when there is none, and asks again after a miss
(15 s, doubling to 10 min). Exe icons: `src-tauri/src/icons.rs` draws the exe's first icon at
48 px to PNG (`SHDefExtractIconW`; mask-only icons get alpha from the mask), local absolute
paths only. Favicons: `parcel-service/src/favicon.rs` queues each service the first time a tick
shows it (`Naming::icon_domain`: the brand's home domain, else a registered-domain service;
none for networks and the local network), fetches `https://<domain>/` (then `www.`), reads the
first 512 KB for `<link rel=icon | apple-touch-icon>` (SVG and the largest size first), then
`/favicon.ico`; checks the format by its bytes (png / ico / svg / gif / jpg / webp, 256 KB max)
and saves `favicons/<domain>.<ext>` in the data folder, or `<domain>.none`. Icons are refetched
after 30 days, misses after 7. Both reach the webview through the `icon` URI scheme
(`api.ts` `appIcon` / `siteIcon`: `app/<path>`, `site/<service>`); site icons come over the
pipe (`Request::Icon { service }`, base64) and both are cached in memory for the app's
lifetime. SVG favicons render with `color-scheme: light` (the plate is light in both themes).
The ignored test `real_sites_have_icons` fetches a few real sites.

Live ranges (built 2026-11-30): the graph's 5m / 1h / 24h / 30d (`set_range`, `live::Range`).
Past 5m the whole tab but the KPIs follows the range (the owner picked "Graph + apps + hosts"),
in bins of 1 m / 10 m / 4 h (the owner picked "1m / 10m / 4h"), each drawn as its average
B/s, the open bin over the seconds it has run. `Request::Series { from, to, step, hosts_of }`
→ `Store::series` (minute table, hour table for whole-hour steps) gives per-app bins, hosts
only for the listed app; live ticks after the last recorded minute are added on top. The app
refetches 2 s past each minute (with "today"), on a range change and on an app pick. Host
sparklines span the range in 60 cells. Dragging the graph pans it (built 2026-12-02, the owner's
spec): a click pauses it, a "live ▸" strip on the right or a drag past the newest second follows
live again; while paused it holds still and the apps and hosts follow it (the owner picked "Follow
the window"), the KPIs stay live. `pan_live { at }` → `Live::set_pan`, clamped to what the range
can show: the app keeps 1 h of seconds for 5m (the owner picked "Keep 1 h"), 1h / 24h reach back
24 h (minute rows), 30d 30 days (hour rows), so 24h and 30d can pause but not pan. A range switch
follows live again.

History (Y1, built 2026-11-30): `Request::Daily { from, to }` (local day keys) → `Store::daily`,
per-app totals per day from the `day` table. `src-tauri/src/history.rs` builds the `HistoryView`
(command `history { days }`, `None` = all): a bar per day, or per Monday-to-Sunday week once the
range passes 90 days (decided 2026-11-30, the owner picked "Weekly over 90 days"); the range's top
4 apps get bands with Live's colours (hash + K2), the rest is "other". `HistoryGraph.svelte` draws
them mirrored like Live (H3 scales, by app | 2 colours, per-bar tooltip like Live's, the owner's
"Yes, like Live"), with the ranges 30 days / 12 months / all at its top right. Drag selects bars
(snapped to them; a grip drags an edge; a click picks one bar, clicking it again clears); the
tables below follow through `usage { from, to }`, now in local days.

Settings (S1, built 2026-11-30 with the owner's OK on Claude's picks): the title bar's gear opens
`lib/chrome/Settings.svelte` over the app (✕, Esc or a click outside closes it). Theme, graph
mode and app palette are the app's own (`src-tauri/src/settings.rs`, `settings.json` in the app
config folder, commands `get_settings` / `set_settings`, event `settings`); `settings.svelte.ts`
sets `data-theme` / `data-palette` on `<html>`, resolving System from Windows. The graph's own
"by app | 2 colours" toggle is the same setting. Location data and history come from the service:
`Request::Status` (DB-IP month, a check running, its last error, history size on disk incl. WAL),
`Request::UpdateGeo` (wakes the DB-IP thread and answers at once; the sheet polls `status`
until the check ends, then says "up to date" if the month didn't change), `Request::ClearHistory`
(an inline confirm; the engine thread clears between ticks through the `Recorder`, dropping the
minute being collected, then VACUUM + WAL truncate; the app refetches "today").

History size (built 2026-12-02, the owner asked for gitgud's cache look and OK'd Claude's picks):
the footer's drum (`lib/chrome/HistorySize.svelte`, inside `AppStatsBar`) shows the database size
(`status`, every 30 s) and opens a popover: a bar and rows per part (per day, per hour, per
minute, apps & hosts, free space & log) from `Request::Storage` → `Store::storage` (SQLite's
`dbstat` page sizes, day count and first day, app / host counts), "Delete older than 30 d / 90 d
/ 1 yr" and "Clear all", both with an inline confirm and a "Freed" note. `clear_history
{ olderThanDays }` turns days into a local cutoff day: `Request::ClearHistory { before }` →
`Recorder::delete` → `Store::trim` (rows before local midnight of that day, addresses last seen
before it, then apps and hosts no row names, with their addresses and ports; VACUUM).
`PROTOCOL = 15`.

Live (`src-tauri/src/live.rs`): the service keeps the last 300 ticks in memory and sends them in
the greeting (`Greeting { service, capture, recent }`), so a new window opens with a full graph.
`live::Live` turns the window into a `LiveView` every second (emitted as `live`): KPIs (today =
history since local midnight, refreshed each minute, + live ticks after that minute), graph
series (top 4 apps by ↓+↑ get bands, the rest is "other"), apps sorted by ↓, the picked app's
hosts (`select_app`). Colours are palette indices (`--c0`…`--c9` in `app.css`); an unnamed host
gets a grey "?" tile.

KPI breakdown (R13 K3, built 2026-12-02; the owner: "ok go with K3, your picks for the rest", then
picked "Active in last 60 s" and new hosts against "The last hour"): clicking a KPI swaps the apps
and hosts panes for `lib/live/Breakdown.svelte`, one table with every measure (↓ / ↑ / packets in
the newest second, average packet size, hosts, today ↓ / ↑, 60 s trace) sorted by the clicked KPI
(or a column header). It's a snapshot (`breakdown { by, group }` → `breakdown.rs`, from `Live`'s
held hour of ticks and `today_usage`, i.e. history's per-app usage since midnight + later ticks);
⟳ refresh takes another, live re-asks every second. Rows are apps with traffic in the last minute
(every app with traffic today for today ↓ / ↑), expanding into their hosts, or hosts (apps | hosts);
a host row opens the host drawer. Hints: "many small packets" (≥ 400 packets in the second averaging
< 100 B), "+N new hosts" (a host this app reached in the last minute but not in the held hour before,
shown only once 10 min of earlier ticks exist). Esc closes the drawer or a sheet first, then the
breakdown.

Windows service (`service.rs`, `runner.rs`): `parcel-service install` registers service `Parcel`
(automatic start, LocalSystem, restarts 5 s / 30 s / 5 min after a failure, also on an error
exit) with this exe and the argument `run`, then starts it; `uninstall` stops and deletes it.
Both need admin and say so plainly otherwise. Console and service share `runner::run`, which
stops on Ctrl+C or the Service Control Manager's stop / shutdown. The service logs to
`parcel-service.log` in the data folder, fresh each start. While installed from `target\debug`
it locks that exe: uninstall (or stop it) before rebuilding `parcel-service`. Verified live
2026-11-23: install, runs as LocalSystem with ETW on, the app connects, uninstall leaves no
service and no ETW session.

History (`store.rs`): `parcel.db` in the data folder, WAL. Tables `apps`, `hosts` (latest
metadata) and `minute` / `hour` / `day` totals keyed (t, app, host), never packets. The
`Recorder` folds ticks into the current minute and writes all three resolutions in one
transaction when the minute ends (and on shutdown); minute rows go after 24 h, hour rows after
30 days, day rows never. `host_addr` / `host_port` keep each host's addresses and ports forever. Day keys are local calendar days (decided 2026-11-30, the owner
picked "Local midnight": "today" follows the user's clock, the UTC offset taken at write time). `Store::usage` reads the finest table still
covering the range's start, so edges snap to that resolution. The app asks through the pipe
(`Request::Usage` → `Reply::Usage`, matched by id between ticks); the service answers from a
read-only connection on a blocking thread.

Naming (`naming.rs`): hostname → registered domain (`psl`) → `brands.json` on the registered
domain, else on the public suffix (so `x.github.io` is GitHub) → service = brand, else the
registered domain. A bare IP (`Naming::bare_ip`) is "Local network" when it's LAN-side
(private, link-local, loopback, multicast, broadcast; not carrier-grade NAT), else its AS
organization without legal suffixes (`geo::org_name`: "Fastly, Inc." → "Fastly") put through
`networks.json` (brand → network names: "Amazon.com" → Amazon, "Facebook" → Meta). `brands.json`
(350 brands, 830+ domains) is Claude's draft. The owner reviewed it against real traffic on
2026-11-30: took the proposed additions, asked to "get as much as possible of the most
important brands", wanted the network aliases and "Local network", and kept Facebook /
Instagram / WhatsApp / Meta "apart". Tests keep every domain a lowercase registered domain or
public suffix listed once, and every network name cleaned, listed once, under a brand that
exists in `brands.json`.

LAN devices (built 2026-12-01; the owner asked for all five sources and picked "A: name first",
"Embed in repo", "Merge" and loopback "Include it"): LAN-side hosts and neighbour-table addresses
(public IPv6 too) keep service "Local network" (Map / Flow grouping) and add `HostRate.device` /
`maker` / `port` / `addrs`; the host tables read `device` over "port · first address", and
(R11 A, decided 2026-12-02, the owner: "I prefer A") location shows a house-in-a-flag (`Flag.svelte`
without a code, flag-sized; R12 H1, the owner: "go with your pick": home at night in dark, by day in light) plus `format.ts` `localPlace` (This PC / Router / Multicast /
Link-local / LAN, from `maker`, `device` and the first address), network the maker. Same in History's
tables, the host drawer, Flow's inspector and Countries node, and the tray.
`lan.rs` keys a device by MAC (so its IPv4, `fe80::` and EUI-64 addresses are one row), names it
"Router" (default gateway), else its best name (mDNS instance > mDNS host > NetBIOS > PTR >
LLMNR, serials and MAC-like names dropped by `announce::readable`), else "<maker> device".
Names come from `announce.rs` (mDNS / LLMNR / NetBIOS replies sent by devices, Npcap only) and
the service's `capture/lan.rs` (every 10 s: `GetIpNetTable2`, `GetIpForwardTable2`, and one
`GetNameInfoW` reverse lookup per new IPv4 neighbour, redone hourly; that traffic is Parcel's).
Makers: `oui.tsv` (IEEE MA-L, trimmed by `node scripts/oui.mjs`), `private MAC` for randomised
ones. `lan::port_label` names well-known ports (remote, else local), the busiest labelled flow
per row. Loopback: ETW's transfers count even with Npcap (which can't see them), stay out of
the KPI totals, and name the app owning the other port (`maker` "This PC").

GeoIP (`geo.rs`, `parcel-service/src/dbip.rs`): DB-IP City Lite + ASN Lite, memory-mapped, in
the data folder (`PARCEL_DATA`, else `%ProgramData%\Parcel`) as `dbip-{city,asn}-lite-YYYY-MM.mmdb`.
The service checks daily, downloads the current month (last month's if not published yet) from
`https://download.db-ip.com/free/<name>.gz`, validates it, swaps it into the engine's
`Arc<RwLock<Geo>>` and deletes older months. Files are never rewritten in place (that is what
makes the mmap safe). ASN fields are `autonomous_system_number` / `_organization` (checked
against the real file; DB-IP's docs don't list them). The ignored test `real_databases_answer`
runs against real files: `PARCEL_DATA=C:\ProgramData\Parcel cargo test -p parcel-core -- --ignored`.
The credit "IP Geolocation by DB-IP" links to db-ip.com via `tauri-plugin-opener` (scoped to
that URL). Lite data is coarse: anycast IPs land anywhere (1.1.1.1 → Sydney), and city names
can carry a district in parentheses.

Attribution: a flow's owner is keyed by (protocol, local port), learned from ETW transfers and
the socket-table poll; pid 0 (TIME_WAIT sockets) never replaces an owner. A process is named
when its pid is first seen, since short-lived ones are gone by the tick. Bytes with no owner yet
are held up to 2 ticks and given to their owner if one turns up, else to "Unknown app"
(decided 2026-11-23, the owner picked "Hold back up to 2 s": ETW delivers in ~1 s batches, often
after Npcap's packets; holding took a short-download test from 5.7 of 15 MB unknown to none).
The KPI totals are not held. ETW's Kernel-Process start events (`Event::ProcessStart`, image
mapped from `\Device\HarddiskVolumeN\...` to a drive path by `ntpath.rs`) give each pid its exe
path, so a process that exits before ETW's batch names it is still named; a start event also
drops the cached app for a reused pid. Verified 2026-11-23: five 0.25 s curl downloads, 15.5 MB,
all attributed to curl. Without ETW (no admin) an exited process is still "Process <pid>".
Apps are keyed by exe path (decided 2026-11-23, the owner: "Keep path identity", so two exes
with one description stay two rows) and named by the exe's `FileDescription` (what Task Manager shows),
else its file name (decided 2026-11-30, the owner picked "Description, else file"; curl shows as "The curl executable"). pids 0 and 4 are
"System", the service itself "Parcel", an unreadable pid "Process <pid>". Hosts take the SNI
name, else the DNS name, else the IP. Without admin, ETW is off and ownership comes from the
poll alone, so short-lived flows can land in "Unknown app". ETW bytes (no-Npcap mode) are not
filtered to hardware adapters yet, so they include VPN / WSL / Hyper-V traffic.

## Commands

```powershell
cargo run -p parcel-service -- console   # the service in this terminal (pnpm service); admin for ETW
target\debug\parcel-service.exe install   # admin: register + start the Parcel service; `uninstall` removes it
cargo run -p parcel-service -- console --record events.jsonl   # also dump every Event (holds real hostnames: never commit one)
pnpm tauri dev                           # the app, unelevated, connects to \\.\pipe\parcel
pnpm dev                                 # UI only in a browser; open /?mock for the fake backend
pnpm package [-Notes "..."]              # local signed per-machine NSIS installer + sidecar + latest.json
pnpm release -Version x.y.z [-Notes ...] # checks, bump, commit, tag vX.Y.Z, push (triggers GitHub Actions)
cargo test --workspace; pnpm test; pnpm check
cargo fmt --all; cargo clippy --workspace --all-targets
```

**Admin commands: run them yourself** (decided 2026-11-30, the owner: "either paste complete
paths, or execute them yourself"). The Run button and Claude's shells aren't elevated, so a bare
`sc.exe stop Parcel` fails. Wrap the steps in one elevated PowerShell (`Start-Process powershell
-Verb RunAs -Wait`, script passed with `-EncodedCommand`, output kept with `Start-Transcript` to a
log you read back): the owner approves a single UAC prompt. Rebuilding the installed service:
stop it, wait until `Stopped`, `cargo build -p parcel-service`, start it.

## Layout

```
crates/parcel-core      portable logic: event.rs (the Event stream), capture.rs (CaptureSource),
                        engine.rs (byte rule, owners, names, per-app / per-host ticks, run loop),
                        packet.rs (Ethernet frame → Packet, DNS reply / TLS SNI → Hostname),
                        announce.rs (mDNS / LLMNR / NetBIOS → DeviceName), lan.rs (LAN
                        devices, port labels), oui.rs + oui.tsv (MAC → maker),
                        process.rs (App, the Processes trait), geo.rs (DB-IP lookup),
                        store.rs (SQLite history, Recorder),
                        naming.rs + brands.json + networks.json
                        (hostname → service); tests/replay.rs replays
                        tests/fixtures/*.jsonl (hand-written, documentation IPs only)
crates/parcel-ipc       messages.rs (wire types, PROTOCOL), frame.rs (u32 LE length + JSON),
                        pipe.rs (Windows server with a request Handler / Connection + Requester;
                        SDDL: SYSTEM, admins, interactive users)
                        feature `pipe` (default); parcel-core takes only the messages
crates/parcel-service   binary; main.rs parses console / install / uninstall / run, runner.rs
                        starts the sources, engine thread and pipe server until told to stop,
                        service.rs talks to the Service Control Manager, data.rs is the data
                        folder. capture/npcap.rs (one thread per hardware adapter, adapters.rs
                        matches them by GUID), capture/etw.rs (session `Parcel-KernelNetwork`:
                        Kernel-Network, DNS-Client, Kernel-Process), ntpath.rs (device → drive
                        paths),
                        capture/ports.rs (socket-table poll), capture/lan.rs (neighbours,
                        gateways, reverse lookups), process.rs (pid → exe path + name),
                        dbip.rs (monthly DB-IP download, `GeoState`), favicon.rs (site icon
                        fetch + disk cache), npcap_fetch.rs (Npcap installer download + signature
                        check), counted.rs (download progress), history.rs (answers every
                        Request: usage, status, DB-IP check, clear, icon, Npcap fetch).
                        build.rs makes wpcap.lib from lib/wpcap.def with lib.exe (needs the VS C++
                        build tools), delay-loads wpcap.dll, and pins WaitOnAddress /
                        WakeByAddress* to synchronization.lib ahead of pcap's windows-sys 0.36
src-tauri               keeps one pipe Connection, live.rs builds the Live view, history.rs the
                        History bars, host.rs the host drawer, breakdown.rs the KPI breakdown,
                        settings.rs the saved settings,
                        icons.rs exe icons and the
                        `icon` URI scheme (in lib.rs), setup.rs the first-run wizard, elevate.rs
                        UAC launches, app_stats.rs Parcel's CPU & RAM monitor (app, WebView2,
                        parcel-service via NtQuerySystemInformation), updater.rs GitHub Releases
                        update checks/installs; windows are `create: false` in tauri.conf.json
                        and built at the end of the setup hook (Tauri builds config windows
                        before it, and a page's first command would find state unmanaged); emits `live`, `service`, `settings`,
                        `update-progress`; commands `service_state`, `history`, `usage`,
                        `host_detail`, `breakdown`,
                        `select_app`, `set_range`, `map_view`, `flow_view`, `home_presets`,
                        `tray_view`, `open_main`, `resize_tray`, `hide_tray`, `status`,
                        `update_geo`, `clear_history`, `storage`, `get_settings`, `set_settings`,
                        `setup_view`, `finish_setup`, `install_service`, `install_npcap`,
                        `update_check`, `update_install`, `app_stats`; windows/hooks.nsh
                        registers/stops/removes the `Parcel` service in the perMachine NSIS
                        installer; window decorations off
src/                    lib/api.ts wraps invoke/listen; lib/dev/mock.ts (fake backend);
                        lib/settings.svelte.ts (settings state, theme + palette on <html>);
                        lib/updates.svelte.ts (startup + manual update check state);
                        lib/appStats.svelte.ts (2 s app_stats poll + CPU trace helpers);
                        lib/setup/ Setup, Rail (first-run wizard);
                        routes/+page.svelte; lib/chrome/ TitleBar, Settings, UpdateDialog,
                        AppStatsBar, HistorySize; lib/live/ Kpis, LiveGraph, AppList, HostTable, Breakdown, Tile (Live
                        tab), Apps.svelte (History's tables); lib/history/ History (bars +
                        tables), HistoryGraph; lib/host/ HostDrawer, HostGraph,
                        drawer.svelte.ts (open host, scope, jump focus)
spikes/                 throwaway research code, not in the workspace
```

The app icon (`src-tauri/icons/app-icon.svg`, a tied parcel) is a placeholder, never given a design
round. The identifier `com.happyrave.parcel` copies gitgud's.

## Stack (decided)

- Tauri 2 shell, Rust backend, SvelteKit frontend (Svelte 5 runes, `adapter-static`).
- Rust/Tauri/Svelte rules come from `~/.claude/rules/rust.md` (imported by the untracked
  `CLAUDE.local.md`). The main one: **all logic lives in Rust**: capture, aggregation, lookups and
  state. Svelte only calls commands, listens to events and renders.
- Sibling project `../gitgud` uses the same stack. Reuse its proven setup (workspace with a
  Tauri-free `crates/<name>-core`, thin `src-tauri`, `src/lib/api.ts` wrapping `invoke()`, a mock
  backend for `pnpm dev`, Playwright E2E over WebView2 CDP) unless the owner picks otherwise.

## Capture (decided 2026-11-23, after `spikes/etw-spike` and `spikes/npcap-spike`)

The owner: "we should use npcap, with ETW for tying traffic to apps, and as a fallback if the user don't
want npcap", then "Always elevated".

- **Npcap + `pcap` crate is the primary source**: exact bytes and packets, plus hostnames from DNS
  replies and the TLS site name (SNI). The user installs Npcap themselves (free for up to 5 machines;
  bundling or silent install needs a paid OEM license).
- **ETW `Microsoft-Windows-Kernel-Network`** (`7dd42a49-5329-4832-8dfd-43d979153a88`) ties traffic
  to apps: its events carry the process ID plus addresses and ports, so Parcel maps each connection
  to a process ID and tags Npcap packets with it. Without Npcap, ETW is the whole source: bytes only,
  no real packet counts, no hostnames from Chrome's DNS lookups.
- **Always elevated**: ETW needs admin, so capture runs in an elevated Windows service. The Tauri app
  is unelevated UI talking to it.

Spike findings to keep:

- `pcap` links `wpcap.lib` at build time. The spike generated an import library from the installed
  DLL (`dumpbin /exports` → `.def` → `lib.exe`), then used `/DELAYLOAD:wpcap.dll`
  plus `SetDllDirectoryW("C:\Windows\System32\Npcap")` so the exe starts without Npcap.
- Use the manifest Kernel-Network provider, not the legacy kernel logger (`EVENT_TRACE_FLAG_NETWORK_TCPIP`),
  which reports no UDP at all, and most traffic is QUIC over UDP. Send/recv event ids:
  TCP 10/11 (v4) 26/27 (v6), UDP 42/43 (v4) 58/59 (v6). Id 18 duplicates id 11's bytes: skip it.
  `daddr` is always the remote side. Events are send/recv calls, not packets (up to 126 KB each).
- A killed process leaves its ETW session running and the next start fails with `AlreadyExist`:
  stop the session by name before starting.
- Windows' DNS-client ETW events miss Chrome's own DNS lookups (9% of bytes named vs 90% from Npcap's
  DNS replies + SNI). QUIC SNI needs Initial-packet decryption: not built.

## Product calls (decided 2026-11-23, the owner picked from listed options)

- **GeoIP + ASN: DB-IP Lite** (country, city, ASN; MMDB; CC BY 4.0, bundled, monthly updates).
  Credit "IP Geolocation by DB-IP" with a link to db-ip.com. Read it with the `maxminddb` crate.
- **Naming a remote:** SNI / DNS hostname → registered domain (`psl` crate) → curated brand table
  (`googlevideo.com` → YouTube) → ASN org name → raw IP.
- **Logos: fetch the site's own favicon** directly from the site (never through a third-party
  favicon service, which would leak browsing), cached on disk. Parcel's own favicon requests show
  up in its capture.
- **Platforms: Windows first, portable.** Capture and app attribution sit behind an interface so
  macOS / Linux can be added later; only Windows is built.
- **History: SQLite totals at shrinking detail**, per app + remote host, never packets: per second
  in memory for the live graph, per minute 24 h, per hour 30 days, per day indefinitely (periods
  confirmed by the owner 2026-11-23).

## Scope, architecture, shipping (decided 2026-11-23, the owner picked from listed options)

- **v1 is monitor only**: no alerts, no blocking. The owner chose this over the recommended
  "monitor + first-seen alerts".
- **`parcel-service`** is a Windows service (starts at boot, records with the UI closed; admin
  only at install). The UI talks to it over a **named pipe** restricted to logged-in users.
- **Layout like gitgud**: `crates/parcel-core` (naming, aggregation, storage, no Windows capture),
  `crates/parcel-service` (Npcap + ETW capture, the service), `src-tauri` thin client, `src/` Svelte.
- **Npcap first run**: detect it; if missing, a first-run card links to npcap.com and ETW captures
  meanwhile.
- **DB-IP**: the service downloads the new monthly file itself (that traffic shows as Parcel's).
- **Brand table**: hand-curated JSON in the repo (~200 domains to start), ASN owner as fallback.
- **Shipping**: per-machine NSIS installer (registers the service via `hooks.nsh`) built and
  published on GitHub Releases by `.github/workflows/release.yml` on `v*` tags, with Tauri's
  updater (`latest.json`). Code signing starts at the first public release.
- **Tests**: core unit tests, recorded-capture replays through the pipeline, Playwright over
  WebView2 for the GUI (gitgud's approach). Claude's default from the global testing rule, not
  separately asked.

## Architecture (decided 2026-11-23, the owner picked Claude's recommended options)

- **`crates/parcel-ipc`** holds the wire protocol and the named-pipe code, shared by service and UI;
  `src-tauri` depends on it alone, never on `parcel-core`.
- **Length-prefixed JSON** frames on the pipe.
- **The service fetches favicons** (with the DB-IP download) into its ProgramData cache; the UI never
  goes online.
- Capture is one portable `parcel_core::event::Event` stream; only its producers are Windows code.
  With Npcap, Npcap alone counts bytes and ETW only supplies process ids; without it, ETW's
  `Transfer` events are the bytes.

## UI

Design rounds live on `design/lab/index.html` (`design-round` skill), never decided in chat.

- **R1 main window (decided 2026-11-23):** the owner: "A, with B/C tabs". Home is A Timeline: KPI row, a
  mirrored graph with download above the line and upload below, then apps on the left and the selected
  app's hosts on the right. B Atlas (map) and C Flow (app → company ribbons) are tabs. D Manifest
  was not chosen. The tab bar in A's mock (Live · Map · Flow · History) came along without separate
  discussion.

- **R2 (decided 2026-11-23):**
  - Graph, the owner: "mirrored, download and upload by app. Setting to just show 2 colors". Download
    above the line and upload below, both split by app; a setting switches to plain two-colour
    in / out. Default is by app (the owner: "By app"). Drawn in R3.
  - Theme, the owner: "T2": dark + light, following the Windows setting. Every screen is designed and
    checked in both.
  - Parcel touches, the owner: "P2": postage-stamp country codes (straight, not tilted), parcels moving
    on the Map tab only, no tracking numbers. Country stamps reversed 2026-12-02, the owner:
    "replace all the country badge ( [US], [BE] etc) by small flags" (`lib/live/Flag.svelte`,
    `flag-icons` SVGs bundled; Windows doesn't render flag emoji).
  - Mini mode, the owner: "M3": a tray flyout with current speed, a 60 s graph and the top apps; closes
    on click-away. No always-on-top mini window.

- **R3 upload scale (decided 2026-11-23):** the owner: "H3". Upload has its own scale, labelled on the
  left (▲ download max, ▼ upload max), in a shorter, paler lower half so download stays the
  headline. The home mock also showed a by-app hover tooltip and a "by app | 2 colours" toggle
  on the graph; those came along without separate discussion.
- **R4 (decided 2026-11-23, the owner picked from listed options):**
  - Light palette **L1 Paper** (warm off-white; values in the lab page's `.light` CSS block).
  - History tab **Y1**: daily bars by app, mirrored like Live (upload paler, shorter); drag a range
    and the tables below follow it. Ranges: 30 days / 12 months / all.
  - First run **O2**: a welcome checklist on first launch (service, Npcap, location data); skipping
    it leaves the R1 state-1 banner until Npcap is installed.
  - Settings **S1**: a gear in the title bar opens a sheet: theme (System / Dark / Light), graph
    (By app / 2 colours), service and Npcap status, DB-IP date + "Update now", history size +
    "Clear…", version and the DB-IP credit.
  - Map and Flow tabs: build from R1's B and C drawings with R2's P2 rules. Tray flyout: build from
    R2's M3 drawing.
- **Live build calls (decided 2026-11-23, the owner picked Claude's recommended options):**
  - Window: custom title bar as drawn (decorations off; brand, tabs, status pills, own
    min / max / close; draggable). Windows' snap-layout flyout on the maximize button is lost.
  - App colours: stable per app, the exe path hashed into a fixed 10-colour palette (two apps
    can share a colour); "other" and Unknown app are grey. Palette replaced by R5 below.
  - Live graph: the top 4 apps of the window get their own band, the rest fold into "other".
- **R5 app colours (decided 2026-11-30):** the owner: "P3 And P4 (P3 by default, but can change in
  settings)", and "k2".
  - Palettes P3 Postal inks (default) and P4 Vivid, each with its own dark and light values (OKLCH
    in the lab page's R5 script). A palette choice joins the S1 settings sheet (came with the verdict,
    the row itself not drawn).
  - K2: while two apps with their own band share a hashed colour, the lower-ranked one takes the
    next free palette colour; otherwise colours stay the hash's.
  - Tiles (decided 2026-11-30, the owner: "Dark letters"): a colour where white letters fall under
    3:1 contrast gets dark letters (`#1a1206`), as drawn.
  - Applied 2026-11-30: P3 in `app.css` (`--cN`, `--cN-ink` for dark letters), K2 in
    `live::spread_colors` (list and band colours agree). P4 Vivid applied
    2026-11-30 with the settings sheet (`data-palette="vivid"`, values from the lab's R5 script).
- **R6 icon tiles (decided 2026-11-30):** the owner: "I3 Ring". An icon sits on a paper plate
  (`#f4f1ea` dark, white with a line in light) with a 2 px ring in the app's colour, so the tile
  still links to the graph band; host plates have no ring; no icon keeps the letter tile. Came
  along as drawn without a separate answer: 16 px favicons are scaled with hard pixels. Brand
  icons come from the brand's home domain, the first one listed in `brands.json` (the owner
  picked "First listed"); the service reads the homepage's `<link rel=icon>`, else
  `/favicon.ico` (the owner picked "Homepage + /favicon.ico").
- **First run (decided 2026-11-30, the owner):** O2 becomes a wizard, one screen per step, a step
  already in place skipped; bundle what can be bundled. Npcap's free license forbids bundling it or
  a silent install, so Parcel downloads the official installer from npcap.com and opens it (the
  owner picked "Download + launch"). DB-IP is not bundled: the service downloads it on first start
  and the step shows progress ("Download on first start"). The service exe ships inside the app
  and installs with one UAC prompt; the NSIS installer stays a separate task ("Wizard only").
  **R7 verdict (2026-11-30):** "W1 ROute Rail"; nothing to do on first launch: "no wizard"; the
  wizard is "only first launch, and the poarticular step is shown when clicking the banner" (the
  Npcap banner opens the Npcap step, a missing service's banner the service step); the location
  step moves on while the download continues ("yes"); copy left to Claude.
- **R8 Map, Flow and tray flyout (decided 2026-11-30, supersedes R4's R1/R2 sketch call):**
  pre-round calls: Map "you" pin is an offline region/timezone default, editable on the map or in
  Settings (`"Region/timezone default, editable"`); clicking `✕` on the main window hides to tray
  and `Quit Parcel` lives in the tray menu (`"Hide to tray"`). **Verdict (2026-11-30):**
  - Map: `"A1 atlas rail, but with the map in dot matrix, like the first mockups"`, framing
    `"active default"` (with `World` / `Europe` toggles), selected country's arcs in kraft and
    moving parcels on `5m` only (`"your picks"`). Came along as drawn without separate discussion:
    `5m / 1h / 24h / 30d` range bar, app filter, pinned `Local network` row, DB-IP-downloading /
    quiet states. Rejected: `A2` wide lower-split, `A3` choropleth, filled polygon continents.
  - Flow: `"F1"` (2-column Sankey + permanent 340 px right host inspector), right column defaults
    to `Services` with toggle to `Networks` / `Countries` (`"your picks"`). Came along as drawn:
    no top graph, no `proto` column, `↓+↑ | ↓ | ↑` direction toggle, 3 px ribbon floor, rolled-up
    `other` tail. Rejected: `F2` 3-column, `F3` scrollable rails.
  - Tray flyout: `"M3b"` (380 px peek-able flyout: 60 s H3 graph, top apps, clicking an app
    expands its top 3 active hosts inline), right-click menu `Open Parcel` / `Settings` / `Quit
    Parcel` with `"Capture service keeps recording."` (`"your picks"`). Came along as drawn: tray
    icon status badges (`capturing` / amber `ETW only` / red `offline`), live `↓/↑` tooltip,
    2-colour graph mode support. Rejected: `M3a` glance-only, `M3c` 460 px split card.
  - **Applied 2026-11-30:** Map (`A1` dot-matrix + `Active` default, DB-IP `lat`/`lon` in `geo.rs`
    + `store.rs`, `PROTOCOL = 12`, offline home pin in `home.rs` + `settings.home`), Flow (`F1`
    2-column Sankey + host inspector in `flow.rs` + `lib/flow/`), and Tray flyout (`M3b`
    peek-able `/tray` window, hide-to-tray `CloseRequested`, status badge icons + tooltip +
    context menu in `tray.rs`).
- **R9 Live graph look (decided 2026-12-01):** the owner: "G2 Rounded stack", "with option to use G1
  too (stacked or overlap)". G2: stacked bands, Gaussian blur, sampled every 2 s, drawn as a
  B-spline (`lib/live/curve.ts`); G1 overlaps each app's own hill, blurred twice as wide, biggest
  behind. Not answered, Claude's picks: the "Live smoothing" row stays as the blur strength
  (3 s ≈ σ 2.5 s), the ▲/▼ labels show the smoothed peak, "Graph layers" sits on the settings
  sheet only. Log on stacks (Live and History) log-scales the total, then splits it by app share,
  so the bottom app doesn't swallow the height. The lin | log toggle sits on both graphs.
- **R10 host detail (decided 2026-12-01):** the owner: "D1". Clicking a host row opens a 400 px
  drawer on the right under the title bar (another row switches it; ✕ or Esc closes): name + copy,
  location, network, first / last seen, ports; totals for the range / today / all time; the host's
  graph by app; every app talking to it (not only the picked one); last 30 days; mini dot map (LAN
  rows: role, maker, MAC) and addresses; Show on Map / Show in Flow / Copy name. Contents as
  drawn ("no" changes). The service keeps each host's addresses and ports (the owner: "yes"); a
  History action opens History filtered to the host (the owner: "yes", the filter itself not
  drawn); the drawer opens from host rows in Live, Map and the other views ("yes also map and
  other views"). **Built 2026-12-01:** the engine tags each tick with `Tick.ends` (host, remote
  IP, tcp/udp, service port = the lower of the flow's two ports; none for loopback); the
  `Recorder` writes them per minute to `host_addr` (ip, last seen) and `host_port` (bytes).
  `Request::HostDetail` → `Store::host_detail` (bins, days, all-time, first day, last seen, 16
  addresses, 8 ports); `Usage` / `Daily` take an optional `host` (History's filter chip).
  `PROTOCOL = 14`. `src-tauri/src/host.rs` joins it with live seconds (`host_detail { host,
  scope }`, the store answer cached for its minute); `lib/host/HostDrawer.svelte` polls it every
  second. Claude's picks, OK'd with the plan: the scope follows the view (Live / Map / Flow
  range, History's picked days); the tray doesn't open it; Show on Map / Show in Flow / History
  close the drawer (it would cover Map's rail and Flow's inspector) and focus the target view
  (`lib/host/drawer.svelte.ts` `focus`). The owner's follow-ups (2026-12-01): sections keep fixed
  heights across hosts; the map is a 100°-wide 4:3 crop around the pin with the city and country
  name beside it; a click anywhere but the drawer or a `data-host` row closes it; from Map and
  Flow, "Show in Live" sets Live's range, picks the host's busiest app and keeps the drawer.
- **Parcel's own traffic (decided 2026-11-23):** the owner: "Parcel's own favicon traffic is shown as
  Parcel's traffic". Parcel is listed like any other app.
