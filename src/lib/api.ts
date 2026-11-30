import { invoke } from "@tauri-apps/api/core";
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
  /** Registered domain, for the favicon. */
  domain: string | null;
  /** ISO 3166-1 alpha-2. */
  country: string | null;
  city: string | null;
  asn: number | null;
  /** AS organization, e.g. "Google LLC". */
  network: string | null;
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
  packets: number;
  down: number;
  up: number;
  /** Bytes in 60 cells: the last 60 s at 5m, else the whole range. */
  spark: number[];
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
  /** History database on disk, write-ahead log included. */
  historyBytes: number;
}

export type Theme = "system" | "dark" | "light";
export type GraphMode = "apps" | "two";
export type Palette = "postal" | "vivid";

export interface Settings {
  theme: Theme;
  graph: GraphMode;
  palette: Palette;
}

export interface Commands {
  service_state: () => ServiceState;
  history: (args: { days: number | null }) => HistoryView;
  usage: (args: { from: number; to: number }) => AppRate[];
  select_app: (args: { path: string | null }) => void;
  set_range: (args: { range: Range }) => void;
  status: () => Status;
  update_geo: () => Status;
  clear_history: () => Status;
  get_settings: () => Settings;
  set_settings: (args: { settings: Settings }) => void;
}

/** The CSS colour for a palette index. */
export const paint = (color: number | null) => (color === null ? "var(--other)" : `var(--c${color})`);
/** A tile's letter colour on `paint(color)`: white unless the theme sets `--cN-ink`. */
export const ink = (color: number | null) => (color === null ? "#fff" : `var(--c${color}-ink, #fff)`);

export const serviceState = () => invoke<ServiceState>("service_state");

/** The History bars over the last `days` local days; null for every recorded day. */
export const history = (days: number | null) => invoke<HistoryView>("history", { days });

/** History totals per app and host over local days `from` to `to` (both included), busiest first. */
export const usage = (from: number, to: number) => invoke<AppRate[]>("usage", { from, to });

/** Picks the app whose hosts the Live tab lists; null follows the busiest. */
export const selectApp = (path: string | null) => invoke<void>("select_app", { path });

/** Switches what the Live tab spans; the next `live` view follows. */
export const setRange = (range: Range) => invoke<void>("set_range", { range });

/** DB-IP month and history size. */
export const status = () => invoke<Status>("status");

/** Starts a DB-IP check; `status` reports `geoChecking` until it ends. */
export const updateGeo = () => invoke<Status>("update_geo");

/** Deletes all recorded history. */
export const clearHistory = () => invoke<Status>("clear_history");

export const getSettings = () => invoke<Settings>("get_settings");

/** Saves the settings; every window hears it as `settings`. */
export const setSettings = (settings: Settings) => invoke<void>("set_settings", { settings });

export const onSettings = (cb: (settings: Settings) => void): Promise<UnlistenFn> =>
  listen<Settings>("settings", (e) => cb(e.payload));

/** Opens DB-IP's site, the attribution its licence asks for. */
export const openDbIp = () => openUrl("https://db-ip.com");

export const onLive = (cb: (view: LiveView) => void): Promise<UnlistenFn> =>
  listen<LiveView>("live", (e) => cb(e.payload));

export const onService = (cb: (state: ServiceState) => void): Promise<UnlistenFn> =>
  listen<ServiceState>("service", (e) => cb(e.payload));
