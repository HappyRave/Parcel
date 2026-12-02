import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";

/** Traffic of one app over a span (History's totals), in bytes. */
export interface AppRate {
  /** Executable path, the app's identity; "" for traffic with no known owner. */
  path: string;
  name: string;
  down: number;
  up: number;
  /** Zero without Npcap. */
  packetsDown: number;
  packetsUp: number;
  /** Busiest first. */
  hosts: HostRate[];
}

export interface HostRate {
  /** Hostname from DNS or SNI, else the IP address. */
  host: string;
  /** Brand ("YouTube"), else the registered domain, else (bare IP) the network's owner. */
  service: string | null;
  /** Registered domain (the favicon comes from the service's home domain instead). */
  domain: string | null;
  /** ISO 3166-1 alpha-2. */
  country: string | null;
  city: string | null;
  lat: number | null;
  lon: number | null;
  asn: number | null;
  /** AS organization, e.g. "Google LLC". */
  network: string | null;
  /** LAN and loopback rows: the device ("Router", "Living Room") or the app on the other end. */
  device: string | null;
  /** LAN rows: the hardware maker or "private MAC"; loopback rows: "This PC". */
  maker: string | null;
  /** LAN and loopback rows: the well-known port in use ("DNS"). */
  port: string | null;
  /** LAN and loopback rows: the device's addresses, IPv4 first. */
  addrs: string[];
  down: number;
  up: number;
  packetsDown: number;
  packetsUp: number;
}

/** What the Live tab spans: 5 minutes of live seconds, or longer from history. */
export type Range = "5m" | "1h" | "24h" | "30d";

/** Words and axis labels per range. */
export const RANGES: Record<Range, { last: string; span: string; spark: string; ticks: string[] }> = {
  "5m": { last: "last 5 min", span: "the last 5 minutes", spark: "60 s", ticks: ["-5:00", "-4:00", "-3:00", "-2:00", "-1:00", "now"] },
  "1h": { last: "last hour", span: "the last hour", spark: "1 h", ticks: ["-60m", "-45m", "-30m", "-15m", "now"] },
  "24h": { last: "last 24 h", span: "the last 24 hours", spark: "24 h", ticks: ["-24h", "-18h", "-12h", "-6h", "now"] },
  "30d": { last: "last 30 days", span: "the last 30 days", spark: "30 d", ticks: ["-30d", "-24d", "-18d", "-12d", "-6d", "now"] },
};

/** Everything the Live tab draws, sent by the Rust side every second. */
export interface LiveView {
  range: Range;
  /** When the graph ends, ms since the epoch: the newest second, or where it was dragged to. */
  end: number;
  /** Held at `end` instead of following the newest second. */
  paused: boolean;
  kpis: Kpis;
  graph: Graph;
  /** Busiest first, over the range. */
  apps: AppRow[];
  /** The app whose hosts are listed. */
  selected: string | null;
  hosts: HostRow[];
}

export interface Kpis {
  down: number;
  up: number;
  todayDown: number;
  todayUp: number;
  /** null without Npcap. */
  packetsPerMin: number | null;
  appsNow: number;
  hostsNow: number;
}

/** The KPI a breakdown is sorted by. */
export type BreakdownBy = "down" | "up" | "todayDown" | "todayUp" | "packets" | "hosts";
export type BreakdownGroup = "apps" | "hosts";

export interface BreakdownView {
  /** The snapshot second, ms since the epoch; 0 before the first tick. */
  at: number;
  by: BreakdownBy;
  group: BreakdownGroup;
  rows: BreakdownRow[];
}

/** An app (its hosts as `children`) or a host. */
export interface BreakdownRow {
  /** The app's path, or the hostname. */
  key: string;
  /** The app's name; empty for hosts. */
  name: string;
  exe: string;
  color: number | null;
  service: string | null;
  device: string | null;
  maker: string | null;
  port: string | null;
  addrs: string[];
  country: string | null;
  /** The snapshot second; packets null without Npcap. */
  down: number;
  up: number;
  packets: number | null;
  avgPacket: number | null;
  smallPackets: boolean;
  /** Apps: hosts in the snapshot second; hosts: apps talking to it. */
  count: number;
  /** Apps: hosts first seen in the last minute; hosts: 1 when it is. */
  newCount: number;
  todayDown: number;
  todayUp: number;
  /** Bytes both ways per second over the last minute. */
  spark: number[];
  children: BreakdownRow[];
}

export interface Graph {
  /** Time of the first slot, ms since the epoch. */
  start: number;
  /** Slot length in ms. */
  step: number;
  downMax: number;
  upMax: number;
  /** Bytes per second, averaged over each slot. */
  down: number[];
  up: number[];
  /** Stacked from the axis outwards: the top apps, then "other". */
  bands: Band[];
}

export interface Band {
  name: string;
  /** Palette index (`--c0`…`--c9`); null is grey. */
  color: number | null;
  down: number[];
  up: number[];
}

/** The History tab's bars (R4 Y1), built by the Rust side. */
export interface HistoryView {
  /** Days per bar: 1, or 7 for Monday-to-Sunday weeks. */
  step: number;
  /** First local day (days since 1970-01-01) counted; a week's bar can start before it. */
  from: number;
  /** Local day each bar starts on; the last bar holds today. */
  bars: number[];
  today: number;
  downMax: number;
  upMax: number;
  down: number[];
  up: number[];
  bands: Band[];
}

export interface AppRow {
  path: string;
  name: string;
  /** e.g. "chrome.exe"; empty for System and stand-ins. */
  exe: string;
  color: number | null;
  down: number;
  up: number;
}

export interface HostRow {
  host: string;
  color: number | null;
  service: string | null;
  domain: string | null;
  country: string | null;
  city: string | null;
  asn: number | null;
  network: string | null;
  device: string | null;
  maker: string | null;
  port: string | null;
  addrs: string[];
  packets: number;
  down: number;
  up: number;
  /** Bytes in 60 cells: the last 60 s at 5m, else the whole range. */
  spark: number[];
}

/** What the host drawer's totals and graph span: a view's range, or History's local days. */
export type HostScope = { kind: "range"; range: Range } | { kind: "days"; from: number; to: number };

/** The R10 D1 host drawer, built by the Rust side. */
export interface HostView {
  host: string;
  color: number | null;
  service: string | null;
  domain: string | null;
  country: string | null;
  /** "Netherlands" for "NL". */
  countryName: string | null;
  city: string | null;
  lat: number | null;
  lon: number | null;
  asn: number | null;
  network: string | null;
  device: string | null;
  maker: string | null;
  port: string | null;
  /** Over the scope. */
  down: number;
  up: number;
  packets: number;
  todayDown: number;
  todayUp: number;
  allDown: number;
  allUp: number;
  firstDay: number | null;
  /** ms since the epoch. */
  lastSeen: number | null;
  /** Traffic in the last few seconds. */
  active: boolean;
  graph: Graph;
  /** Every app talking to it over the scope, by download. */
  apps: AppRow[];
  /** The last 30 local days, today last. */
  days: { day: number; down: number; up: number }[];
  today: number;
  /** Newest first; a LAN device's own addresses lead. */
  addrs: string[];
  addrCount: number;
  /** Busiest first. */
  ports: { proto: string; port: number; down: number; up: number }[];
}

export interface Capture {
  npcap: boolean;
  etw: boolean;
}

export type ServiceState =
  | { state: "connecting" }
  | { state: "connected"; service: string; capture: Capture }
  | { state: "offline"; reason: string };

/** The service's data, for the settings sheet. */
export interface Status {
  /** "YYYY-MM" of the DB-IP files in use; null before the first download. */
  geoMonth: string | null;
  geoChecking: boolean;
  /** Why the last DB-IP check failed. */
  geoError: string | null;
  /** The DB-IP download under way, compressed bytes; total 0 when unknown. */
  geoProgress: Progress;
  /** History database on disk, write-ahead log included. */
  historyBytes: number;
  npcap: { running: boolean; progress: Progress; installer: string | null; error: string | null };
}

export interface Progress {
  done: number;
  total: number;
}

/** The history database, part by part; free pages and the write-ahead log are in no part. */
export interface Storage {
  bytes: number;
  dayBytes: number;
  hourBytes: number;
  minuteBytes: number;
  /** Apps, hosts, their addresses and ports. */
  namesBytes: number;
  /** Local days with traffic, and the first one. */
  days: number;
  firstDay: number | null;
  apps: number;
  hosts: number;
}

/** What a busy setup step is doing. */
export type Phase = "permission" | "download" | "installer" | "starting";

/** One step of the first-run wizard. */
export type Step =
  | { state: "ready" }
  | { state: "needed"; error: string | null }
  | { state: "busy"; phase: Phase; done: number; total: number }
  | { state: "unknown" };

export type StepKey = "service" | "npcap" | "geo";

/** The first-run wizard's state (R7 W1), built by the Rust side. */
export interface SetupView {
  /** First launch, and something to do. */
  wizard: boolean;
  service: Step;
  npcap: Step;
  geo: Step;
  /** "YYYY-MM" of the location data in use. */
  geoMonth: string | null;
}

export type Theme = "system" | "dark" | "light";
export type GraphMode = "apps" | "two";
export type Palette = "postal" | "vivid";
export type Scale = "linear" | "log";
export type Layers = "stacked" | "overlap";

export interface HomeLocation {
  label: string;
  country: string;
  lat: number;
  lon: number;
}

export interface MapView {
  range: Range;
  downRate: number;
  upRate: number;
  home: HomeLocation;
  homeAuto: boolean;
  apps: MapAppOption[];
  cities: CityNode[];
  countries: CountryGroup[];
  local: HostBucket;
  unlocated: HostBucket;
  maxDistanceKm: number | null;
  remoteHosts: number;
  countryCount: number;
}

export interface MapAppOption {
  path: string;
  name: string;
  color: number | null;
}

export interface CityNode {
  country: string;
  city: string;
  lat: number;
  lon: number;
  down: number;
  up: number;
  packets: number;
  hostCount: number;
  distanceKm: number;
  active: boolean;
}

export interface CountryGroup {
  code: string;
  name: string;
  down: number;
  up: number;
  packets: number;
  services: string[];
  hosts: MapHostRow[];
}

export interface HostBucket {
  down: number;
  up: number;
  hosts: MapHostRow[];
}

export interface MapHostRow {
  host: string;
  service: string | null;
  color: number | null;
  country: string | null;
  city: string | null;
  appPath: string;
  appName: string;
  appColor: number | null;
  asn: number | null;
  network: string | null;
  packets: number;
  down: number;
  up: number;
}

export type FlowGroup = "services" | "networks" | "countries";
export type FlowDir = "both" | "down" | "up";
export type FlowPick =
  | { kind: "edge"; app: string; target: string }
  | { kind: "app"; app: string }
  | { kind: "target"; target: string };

export interface FlowView {
  range: Range;
  group: FlowGroup;
  dir: FlowDir;
  totalDown: number;
  totalUp: number;
  appCount: number;
  targetCount: number;
  left: FlowNode[];
  right: FlowNode[];
  edges: FlowEdge[];
  selected: FlowDetail | null;
}

export interface FlowNode {
  id: string;
  name: string;
  iconKey: string | null;
  color: number | null;
  value: number;
  down: number;
  up: number;
  isOther: boolean;
}

export interface FlowEdge {
  from: string;
  to: string;
  color: number | null;
  value: number;
  down: number;
  up: number;
}

export interface FlowDetail {
  pick: FlowPick;
  leftLabel: string;
  leftIcon: string | null;
  leftColor: number | null;
  rightLabel: string;
  rightIcon: string | null;
  rightColor: number | null;
  down: number;
  up: number;
  packets: number;
  hosts: FlowHostRow[];
}

export interface FlowHostRow {
  host: string;
  service: string | null;
  color: number | null;
  country: string | null;
  city: string | null;
  appName: string;
  network: string | null;
  device: string | null;
  maker: string | null;
  addrs: string[];
  packets: number;
  down: number;
  up: number;
}

export interface TrayView {
  downRate: number;
  upRate: number;
  todayDown: number;
  todayUp: number;
  graph: Graph;
  apps: TrayApp[];
}

export interface TrayApp {
  path: string;
  name: string;
  color: number | null;
  down: number;
  up: number;
  hosts: TrayHost[];
}

export interface TrayHost {
  host: string;
  service: string | null;
  color: number | null;
  country: string | null;
  device: string | null;
  maker: string | null;
  addrs: string[];
  down: number;
  up: number;
}

export interface Navigate {
  tab: string | null;
  openSettings: boolean;
  openNpcap: boolean;
}

export interface Settings {
  theme: Theme;
  graph: GraphMode;
  scale: Scale;
  layers: Layers;
  /** Live graph blur strength in seconds (3 ≈ σ 2.5 s); 0 is off. */
  smoothing: number;
  palette: Palette;
  home: HomeLocation | null;
  skippedUpdate: string | null;
}

export interface UpdateInfo {
  version: string;
  current: string;
  notes: string | null;
  installed: boolean;
  page: string;
}

export interface UpdateProgress {
  downloaded: number;
  total: number | null;
}

export interface AppStats {
  /** Share of the whole machine, 0–100. */
  cpu: number;
  appBytes: number;
  viewBytes: number;
  serviceBytes: number;
}

export interface Commands {
  service_state: () => ServiceState;
  history: (args: { days: number | null; host: string | null }) => HistoryView;
  usage: (args: { from: number; to: number; host: string | null }) => AppRate[];
  host_detail: (args: { host: string; scope: HostScope }) => HostView;
  breakdown: (args: { by: BreakdownBy; group: BreakdownGroup }) => BreakdownView;
  select_app: (args: { path: string | null }) => void;
  set_range: (args: { range: Range }) => void;
  pan_live: (args: { at: number | null }) => void;
  map_view: (args: { range: Range; appFilter: string | null }) => MapView;
  flow_view: (args: { range: Range; group: FlowGroup; dir: FlowDir; pick: FlowPick | null }) => FlowView;
  home_presets: () => HomeLocation[];
  tray_view: () => TrayView;
  open_main: (args: { tab: string | null; appPath: string | null; openSettings: boolean; openNpcap: boolean }) => void;
  resize_tray: (args: { height: number }) => void;
  hide_tray: () => void;
  status: () => Status;
  update_geo: () => Status;
  clear_history: (args: { olderThanDays: number | null }) => Status;
  storage: () => Storage;
  get_settings: () => Settings;
  set_settings: (args: { settings: Settings }) => void;
  setup_view: () => SetupView;
  finish_setup: () => void;
  install_service: () => void;
  install_npcap: () => void;
  update_check: (args: { manual: boolean }) => UpdateInfo | null;
  update_install: () => void;
  app_stats: () => AppStats;
}

/** The CSS colour for a palette index. */
export const paint = (color: number | null) => (color === null ? "var(--other)" : `var(--c${color})`);
/** A tile's letter colour on `paint(color)`: white unless the theme sets `--cN-ink`. */
export const ink = (color: number | null) => (color === null ? "#fff" : `var(--c${color}-ink, #fff)`);

/** The exe's own icon, for apps with a real path (not System or Unknown app). */
export const appIcon = (path: string) => (path.includes("\\") ? convertFileSrc(`app/${path}`, "icon") : null);
/** The favicon of a host's service, fetched by the service; a miss is retried later. */
export const siteIcon = (service: string | null) => (service ? convertFileSrc(`site/${service}`, "icon") : null);

export const serviceState = () => invoke<ServiceState>("service_state");

/** The History bars over the last `days` local days (null: every recorded day); one host's when set. */
export const history = (days: number | null, host: string | null = null) =>
  invoke<HistoryView>("history", { days, host });

/** History totals per app and host over local days `from` to `to` (both included), busiest first. */
export const usage = (from: number, to: number, host: string | null = null) =>
  invoke<AppRate[]>("usage", { from, to, host });

/** One host's detail over `scope`, for the drawer. */
export const hostDetail = (host: string, scope: HostScope) => invoke<HostView>("host_detail", { host, scope });

/** The R13 K3 breakdown behind a KPI, at the newest second. */
export const breakdown = (by: BreakdownBy, group: BreakdownGroup) => invoke<BreakdownView>("breakdown", { by, group });

/** Picks the app whose hosts the Live tab lists; null follows the busiest. */
export const selectApp = (path: string | null) => invoke<void>("select_app", { path });

/** Switches what the Live tab spans; the next `live` view follows. */
export const setRange = (range: Range) => invoke<void>("set_range", { range });

/** Holds the Live tab so its graph ends at `at` (ms); null, or past the newest second, follows live. */
export const panLive = (at: number | null) => invoke<void>("pan_live", { at });

/** Aggregated routes and country breakdown for the Map tab. */
export const mapView = (range: Range, appFilter: string | null) =>
  invoke<MapView>("map_view", { range, appFilter });

/** Curated offline city presets for the Map home pin. */
export const homePresets = () => invoke<HomeLocation[]>("home_presets");

/** 2-column Sankey flows and host breakdown for the Flow tab. */
export const flowView = (range: Range, group: FlowGroup, dir: FlowDir, pick: FlowPick | null) =>
  invoke<FlowView>("flow_view", { range, group, dir, pick });

export const trayView = () => invoke<TrayView>("tray_view");

export const openMain = (opts: {
  tab?: string | null;
  appPath?: string | null;
  openSettings?: boolean;
  openNpcap?: boolean;
} = {}) =>
  invoke<void>("open_main", {
    tab: opts.tab ?? null,
    appPath: opts.appPath ?? null,
    openSettings: opts.openSettings ?? false,
    openNpcap: opts.openNpcap ?? false,
  });

export const resizeTray = (height: number) => invoke<void>("resize_tray", { height });

export const hideTray = () => invoke<void>("hide_tray");

export const onTray = (cb: (view: TrayView) => void): Promise<UnlistenFn> =>
  listen<TrayView>("tray", (e) => cb(e.payload));

export const onNavigate = (cb: (nav: Navigate) => void): Promise<UnlistenFn> =>
  listen<Navigate>("navigate", (e) => cb(e.payload));

/** DB-IP month and history size. */
export const status = () => invoke<Status>("status");

/** Starts a DB-IP check; `status` reports `geoChecking` until it ends. */
export const updateGeo = () => invoke<Status>("update_geo");

/** Deletes recorded history more than `olderThanDays` days old, or all of it. */
export const clearHistory = (olderThanDays: number | null = null) =>
  invoke<Status>("clear_history", { olderThanDays });

/** What the history database holds, part by part. */
export const storage = () => invoke<Storage>("storage");

export const getSettings = () => invoke<Settings>("get_settings");

/** Saves the settings; every window hears it as `settings`. */
export const setSettings = (settings: Settings) => invoke<void>("set_settings", { settings });

/** The first-run wizard's steps; poll it while the wizard is open. */
export const setupView = () => invoke<SetupView>("setup_view");

/** First run is over: no wizard on later launches. */
export const finishSetup = () => invoke<void>("finish_setup");

/** Installs or repairs the service (one UAC prompt); `setupView` follows it. */
export const installService = () => invoke<void>("install_service");

/** Downloads Npcap's installer and opens it; `setupView` follows it. */
export const installNpcap = () => invoke<void>("install_npcap");

/** Checks for a newer GitHub release; debug builds skip startup checks unless `manual`. */
export const updateCheck = (manual: boolean) => invoke<UpdateInfo | null>("update_check", { manual });

/** Downloads and runs the NSIS installer, restarting Parcel on success. */
export const updateInstall = () => invoke<void>("update_install");

export const appStats = () => invoke<AppStats>("app_stats");

export const onUpdateProgress = (cb: (progress: UpdateProgress) => void): Promise<UnlistenFn> =>
  listen<UpdateProgress>("update-progress", (e) => cb(e.payload));

/** Opens the GitHub release page for uninstalled builds. */
export const openReleasePage = (url: string) => openUrl(url);

export const onSettings =(cb: (settings: Settings) => void): Promise<UnlistenFn> =>
  listen<Settings>("settings", (e) => cb(e.payload));

/** Opens DB-IP's site, the attribution its licence asks for. */
export const openDbIp = () => openUrl("https://db-ip.com");

export const onLive = (cb: (view: LiveView) => void): Promise<UnlistenFn> =>
  listen<LiveView>("live", (e) => cb(e.payload));

export const onService = (cb: (state: ServiceState) => void): Promise<UnlistenFn> =>
  listen<ServiceState>("service", (e) => cb(e.payload));
