import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import type {
  AppRate,
  BreakdownBy,
  BreakdownGroup,
  BreakdownRow,
  BreakdownView,
  CityNode,
  Commands,
  CountryGroup,
  FlowDetail,
  FlowDir,
  FlowEdge,
  FlowGroup,
  FlowHostRow,
  FlowNode,
  FlowPick,
  FlowView,
  HistoryView,
  HomeLocation,
  HostRow,
  HostScope,
  HostView,
  LiveView,
  MapHostRow,
  MapView,
  Phase,
  Range,
  ServiceState,
  Settings,
  SetupView,
  Status,
  Storage,
  Step,
  TrayView,
} from "$lib/api";

const WINDOW = 300;

type MockHost = Omit<HostRow, "down" | "up" | "packets" | "spark"> & {
  lat: number | null;
  lon: number | null;
  share: number;
};

const host = (
  name: string,
  service: string | null,
  country: string | null,
  city: string | null,
  lat: number | null,
  lon: number | null,
  asn: number | null,
  network: string | null,
  color: number | null,
  share: number,
): MockHost => ({
  host: name,
  service,
  domain: null,
  country,
  city,
  lat,
  lon,
  asn,
  network,
  device: null,
  maker: null,
  port: null,
  addrs: [],
  color,
  share,
});

/** A LAN device or (maker "This PC") a loopback peer. */
const lan = (key: string, device: string | null, maker: string | null, port: string | null, addrs: string[], share: number): MockHost => ({
  ...host(key, "Local network", null, null, null, null, null, null, null, share),
  device,
  maker,
  port,
  addrs,
});

/** Fake apps: a share of the download / upload, a palette colour, hosts. */
const APPS = [
  {
    path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
    name: "Google Chrome",
    color: 6,
    down: 0.62,
    up: 0.45,
    hosts: [
      host("rr3---sn-5hne6nzk.googlevideo.com", "YouTube", "US", "Mountain View", 37.39, -122.08, 15169, "Google LLC", 0, 0.52),
      host("www.youtube.com", "YouTube", "BE", "Saint-Ghislain", 50.45, 3.82, 15169, "Google LLC", 0, 0.2),
      host("github.githubassets.com", "GitHub", "NL", "Amsterdam", 52.37, 4.9, 54113, "Fastly, Inc.", 9, 0.15),
      host("www.google.com", "Google", "BE", "Saint-Ghislain", 50.45, 3.82, 15169, "Google LLC", 6, 0.08),
      host("151.101.65.140", "Fastly", "US", "San Francisco", 37.77, -122.42, 54113, "Fastly, Inc.", 0, 0.04),
      lan("a0:36:bc:01:02:03", "Router", "TP-Link", "DNS", ["192.168.1.1"], 0.01),
    ],
  },
  {
    path: "C:\\Program Files (x86)\\Steam\\steam.exe",
    name: "Steam",
    color: 4,
    down: 0.18,
    up: 0.05,
    hosts: [
      host("cache4-ams1.steamcontent.com", "Steam", "NL", "Amsterdam", 52.37, 4.9, 32590, "Valve Corporation", 4, 0.9),
      lan("5c:aa:fd:01:02:03", "Living Room", "Sonos", "Steam Remote Play", ["192.168.1.19", "fe80::5eaa:fdff:fe01:203"], 0.05),
      lan("3a:11:22:01:02:03", null, "private MAC", "mDNS", ["fe80::c28:46ff:fe43:6a09"], 0.02),
      lan("loopback:steamwebhelper", "steamwebhelper", "This PC", "HTTP", ["127.0.0.1"], 0.03),
    ],
  },
  {
    path: "C:\\Users\\me\\AppData\\Local\\AnthropicClaude\\claude.exe",
    name: "Claude",
    color: 1,
    down: 0.09,
    up: 0.25,
    hosts: [host("api.anthropic.com", "Anthropic", "US", "Ashburn", 39.04, -77.49, 399358, "Anthropic, PBC", 1, 1)],
  },
  {
    path: "C:\\Users\\me\\AppData\\Local\\Discord\\app-1.0\\Discord.exe",
    name: "Discord",
    color: 7,
    down: 0.06,
    up: 0.1,
    hosts: [host("gateway.discord.gg", "Discord", "US", "San Jose", 37.34, -121.89, 13335, "Cloudflare, Inc.", 7, 1)],
  },
  {
    path: "C:\\Program Files\\Spotify\\Spotify.exe",
    name: "Spotify",
    color: 2,
    down: 0.03,
    up: 0.07,
    hosts: [host("audio-ak.spotifycdn.com", "Spotify", "SE", "Stockholm", 59.33, 18.07, 16625, "Akamai Technologies", 2, 1)],
  },
  {
    path: "C:\\Program Files\\Parcel\\parcel-service.exe",
    name: "Parcel",
    color: 3,
    down: 0.02,
    up: 0.08,
    hosts: [host("www.cloudflare.com", "Cloudflare", "FR", "Paris", 48.86, 2.35, 13335, "Cloudflare, Inc.", 1, 1)],
  },
];

const svg = (body: string) =>
  `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">${body}</svg>`)}`;

/** Stand-in icons from the R6 lab drawings, keyed like `icon://` paths; the rest show letters. */
const MOCK_ICONS: Record<string, string> = {
  [`app/${APPS[0].path}`]: svg(
    `<circle cx="16" cy="16" r="15" fill="#db4437"/><path d="M16 16 L3 23.5 A15 15 0 0 1 3 8.5Z" fill="#0f9d58"/><path d="M16 16 L29 23.5 A15 15 0 0 1 3 23.5Z" fill="#f4b400"/><circle cx="16" cy="16" r="7" fill="#fff"/><circle cx="16" cy="16" r="5.4" fill="#4285f4"/>`,
  ),
  [`app/${APPS[1].path}`]: svg(
    `<circle cx="16" cy="16" r="15" fill="#171a21"/><circle cx="20" cy="12" r="5" fill="none" stroke="#c7d5e0" stroke-width="2"/><circle cx="11" cy="21" r="3.4" fill="#c7d5e0"/><path d="M11 21 L20 12" stroke="#c7d5e0" stroke-width="2"/>`,
  ),
  [`app/${APPS[2].path}`]: svg(
    `<rect width="32" height="32" rx="7" fill="#d97757"/>${[0, 30, 60, 90, 120, 150].map((a) => `<rect x="15" y="5" width="2.4" height="22" rx="1.2" fill="#fff" transform="rotate(${a} 16 16)"/>`).join("")}`,
  ),
  [`app/${APPS[3].path}`]: svg(
    `<rect width="32" height="32" rx="8" fill="#5865f2"/><path d="M8 11 Q16 7 24 11 L26 22 Q22 25 19 24 L18 22 Q16 23 14 22 L13 24 Q10 25 6 22Z" fill="#fff"/><circle cx="12.5" cy="17" r="2" fill="#5865f2"/><circle cx="19.5" cy="17" r="2" fill="#5865f2"/>`,
  ),
  [`app/${APPS[4].path}`]: svg(`<circle cx="16" cy="16" r="15" fill="#1ed760"/><path d="M8 12 Q16 8 24 12 M9 17 Q16 14 23 17 M10 22 Q16 19.5 22 22" stroke="#000" stroke-width="2.4" fill="none" stroke-linecap="round"/>`),
  "site/YouTube": svg(`<rect x="1" y="6" width="30" height="20" rx="6" fill="#ff0000"/><path d="M13 11 L21 16 L13 21Z" fill="#fff"/>`),
  "site/GitHub": svg(
    `<circle cx="16" cy="16" r="15" fill="#0d1117"/><path d="M10 25 V21 Q7 21 7 17 Q7 13 9.5 12 L9 8 L12.5 10 Q16 9 19.5 10 L23 8 L22.5 12 Q25 13 25 17 Q25 21 22 21 V25" fill="#fff"/>`,
  ),
  "site/Steam": svg(`<circle cx="16" cy="16" r="15" fill="#171a21"/><circle cx="16" cy="16" r="6" fill="#c7d5e0"/>`),
};

/** Dev-only fake backend: `pnpm dev`, then open `/?mock`. Ticks a fake Live view every second. */
export function installMock() {
  // `/?mock&firstrun`: nothing installed yet, so the first-run wizard opens.
  const firstRun = new URLSearchParams(window.location.search).has("firstrun");
  const state: ServiceState = firstRun
    ? { state: "offline", reason: "the service isn't running" }
    : { state: "connected", service: "mock service", capture: { npcap: true, etw: true } };
  let selected: string | null = null;
  let settings: Settings = { theme: "system", graph: "apps", scale: "linear", layers: "stacked", smoothing: 3, palette: "postal", home: null, skippedUpdate: null };
  const status: Status = {
    geoMonth: "2026-11",
    geoChecking: false,
    geoError: null,
    geoProgress: { done: 0, total: 0 },
    historyBytes: 184_000_000,
    npcap: { running: false, progress: { done: 0, total: 0 }, installer: null, error: null },
  };
  const store: Storage = {
    bytes: 184_000_000,
    dayBytes: 121_000_000,
    hourBytes: 38_500_000,
    minuteBytes: 9_200_000,
    namesBytes: 12_800_000,
    days: 412,
    firstDay: 20_018,
    apps: 143,
    hosts: 9_870,
  };
  const setup = mockSetup(state, status);
  // Per-second totals over the window, seeded so the graph starts full.
  let seed = 7;
  const rnd = () => (seed = (seed * 9301 + 49297) % 233280) / 233280;
  let level = 0.4;
  const next = () => {
    level = Math.max(0.08, Math.min(1, level + (rnd() - 0.5) * 0.35));
    const burst = rnd() > 0.8 ? 0.3 + rnd() * 0.6 : 0;
    return { d: Math.min(1, level * 0.6 + burst) * 5_000_000, u: (0.05 + rnd() * 0.12) * 900_000 };
  };
  const series = Array.from({ length: WINDOW }, next);
  // Seconds that left the window, so 5m can be dragged back up to an hour (like the Rust side).
  const past: typeof series = Array.from({ length: 900 }, next);
  let pan: number | null = null;
  const newest = () => Math.floor(Date.now() / 1000) * 1000;
  // Slot ms and count per range, as the Rust side bins them; longer ranges are fixed fakes.
  const BINS: Record<Range, [number, number]> = {
    "5m": [1000, WINDOW],
    "1h": [60_000, 60],
    "24h": [600_000, 144],
    "30d": [14_400_000, 180],
  };
  let range: Range = "5m";
  let long = series;
  let statsTick = 0;

  const view = (): LiveView => {
    const [step, slots] = BINS[range];
    const back = range === "5m" && pan !== null ? Math.min(past.length, Math.round((newest() - pan) / 1000)) : 0;
    const held = [...past, ...long];
    const series = range === "5m" ? held.slice(held.length - back - WINDOW, held.length - back) : long.slice(0, slots);
    const end = pan ?? newest();
    const at = Math.floor(end / step) * step;
    const wobble = (k: number, i: number) => 1 + 0.35 * Math.sin(i / 9 + k * 2);
    const per = APPS.map((a, k) => ({
      down: series.map((s, i) => s.d * a.down * wobble(k, i)),
      up: series.map((s, i) => s.u * a.up * wobble(k, i)),
    }));
    // Bytes over the slots, from per-second rates.
    const sum = (v: number[]) => v.reduce((x, y) => x + y, 0) * (step / 1000);
    const rows = APPS.map((a, k) => ({
      path: a.path,
      name: a.name,
      exe: a.path.split("\\").pop() ?? "",
      color: a.color,
      down: Math.round(sum(per[k].down)),
      up: Math.round(sum(per[k].up)),
    })).sort((x, y) => y.down + y.up - (x.down + x.up));
    const top = rows.slice(0, 4).map((r) => APPS.findIndex((a) => a.path === r.path));
    const rest = APPS.map((_, k) => k).filter((k) => !top.includes(k));
    const fold = (pick: "down" | "up") => series.map((_, i) => rest.reduce((s, k) => s + per[k][pick][i], 0));
    const bands = [
      ...top.map((k) => ({ name: APPS[k].name, color: APPS[k].color, down: per[k].down, up: per[k].up })),
      { name: "other", color: null, down: fold("down"), up: fold("up") },
    ];
    const pick = APPS.find((a) => a.path === selected) ?? APPS.find((a) => a.path === rows[0].path)!;
    const k = APPS.indexOf(pick);
    const hosts = pick.hosts.map(({ share, lat: _lat, lon: _lon, ...h }) => ({
      ...h,
      down: Math.round(sum(per[k].down) * share),
      up: Math.round(sum(per[k].up) * share),
      packets: Math.round((sum(per[k].down) * share) / 1300),
      spark: per[k].down.slice(-60).map((v, i) => Math.round(v * share * wobble(3, i * 3))),
    }));
    const last = series[series.length - 1];
    return {
      range,
      end,
      paused: pan !== null,
      kpis: {
        down: Math.round(last.d),
        up: Math.round(last.u),
        todayDown: 26_200_000_000,
        todayUp: 1_410_000_000,
        packetsPerMin: 30_072,
        appsNow: APPS.length,
        hostsNow: 42,
      },
      graph: {
        start: at - (slots - 1) * step,
        step,
        downMax: Math.max(...series.map((s) => s.d)),
        upMax: Math.max(...series.map((s) => s.u)),
        down: series.map((s) => s.d),
        up: series.map((s) => s.u),
        bands,
      },
      apps: rows,
      selected: pick.path,
      hosts,
    };
  };

  const commands: { [K in keyof Commands]: Commands[K] } = {
    service_state: () => ({ ...state }),
    ...setup,
    history: ({ days, host }) => historyView(days, host),
    usage: ({ from, to, host }) => {
      let down = 0;
      let up = 0;
      for (let d = from; d <= to; d++) {
        down += dayDown(d);
        up += dayUp(d);
      }
      const all = traffic(down, up);
      if (host === null) {
        return all;
      }
      return all
        .map((a) => {
          const hosts = a.hosts.filter((h) => h.host === host);
          const sum = (k: "down" | "up" | "packetsDown" | "packetsUp") => hosts.reduce((s, h) => s + h[k], 0);
          return { ...a, hosts, down: sum("down"), up: sum("up"), packetsDown: sum("packetsDown"), packetsUp: sum("packetsUp") };
        })
        .filter((a) => a.hosts.length > 0);
    },
    host_detail: ({ host, scope }) => mockHostView(host, scope, series),
    breakdown: ({ by, group }) => mockBreakdown(by, group, series),
    select_app: ({ path }) => {
      selected = path;
      void emit("live", view());
    },
    set_range: ({ range: r }) => {
      range = r;
      pan = null;
      long = r === "5m" ? series : Array.from({ length: BINS[r][1] }, next);
      void emit("live", view());
    },
    pan_live: ({ at }) => {
      const now = newest();
      pan = at === null || at > now ? null : Math.max(at, now - (range === "5m" ? past.length * 1000 : 0));
      void emit("live", view());
    },
    map_view: ({ range: r, appFilter }) => mockMapView(r, appFilter, settings.home, series),
    flow_view: ({ range: r, group, dir, pick }) => mockFlowView(r, group, dir, pick),
    home_presets: () => MOCK_HOMES,
    tray_view: () => mockTrayView(series),
    open_main: () => {},
    resize_tray: () => {},
    hide_tray: () => {},
    status: () => ({ ...status }),
    update_geo: () => {
      status.geoChecking = true;
      setTimeout(() => (status.geoChecking = false), 2500);
      return { ...status };
    },
    clear_history: ({ olderThanDays }) => {
      const today = Math.floor((Date.now() - new Date().getTimezoneOffset() * 60_000) / 86_400_000);
      const cut = olderThanDays === null ? today + 1 : today - olderThanDays;
      if (store.firstDay !== null && cut > store.firstDay) {
        const kept = Math.max(0, today - cut + 1);
        const share = store.days ? Math.min(1, kept / store.days) : 0;
        store.dayBytes = Math.round(store.dayBytes * share);
        store.namesBytes = Math.round(store.namesBytes * (0.3 + 0.7 * share));
        store.apps = Math.ceil(store.apps * share);
        store.hosts = Math.ceil(store.hosts * share);
        store.days = Math.min(store.days, kept);
        store.firstDay = kept ? cut : null;
        if (olderThanDays === null) {
          Object.assign(store, { hourBytes: 0, minuteBytes: 0, namesBytes: 0, apps: 0, hosts: 0 });
        }
        store.bytes = store.dayBytes + store.hourBytes + store.minuteBytes + store.namesBytes + 4096;
        status.historyBytes = store.bytes;
      }
      return { ...status };
    },
    storage: () => ({ ...store }),
    get_settings: () => ({ ...settings }),
    set_settings: ({ settings: s }) => {
      settings = s;
      void emit("settings", settings);
    },
    update_check: () =>
      new URLSearchParams(window.location.search).has("update")
        ? {
            version: "0.2.0",
            current: "0.1.0",
            notes: "Mock update notes.\n- Faster capture\n- Smaller installer",
            installed: true,
            page: "https://github.com/HappyRave/Parcel/releases/tag/v0.2.0",
          }
        : null,
    update_install: () =>
      new Promise<void>((resolve) => {
        let downloaded = 0;
        const total = 4_000_000;
        const tick = setInterval(() => {
          downloaded += 1_000_000;
          void emit("update-progress", { downloaded, total });
          if (downloaded >= total) {
            clearInterval(tick);
            resolve();
          }
        }, 300);
      }),
    app_stats: () => {
      statsTick += 1;
      const spike = statsTick % 25 > 18 ? 55 + ((statsTick * 37) % 40) : 0;
      return {
        cpu: Math.min(100, 1 + ((statsTick * 7) % 4) + spike),
        appBytes: 42e6,
        viewBytes: 168e6 + spike * 2e6,
        serviceBytes: state.state === "connected" ? 26e6 : 0,
      };
    },
  };
  mockIPC(
    (cmd, args) => {
      if (cmd === "plugin:app|version") {
        return "0.1.0";
      }
      if (cmd.startsWith("plugin:opener|") || cmd.startsWith("plugin:window|")) {
        return null;
      }
      const handler = commands[cmd as keyof Commands] as ((a: unknown) => unknown) | undefined;
      if (!handler) {
        throw new Error(`mock: no command ${cmd}`);
      }
      return handler(args);
    },
    { shouldMockEvents: true },
  );
  // Icons without the `icon://` protocol: drawn stand-ins, and a failing URL for the rest.
  (window as unknown as { __TAURI_INTERNALS__: { convertFileSrc: (path: string) => string } }).__TAURI_INTERNALS__.convertFileSrc =
    (path) => MOCK_ICONS[path] ?? "mock-missing:";

  setInterval(() => {
    past.push(series.shift()!);
    if (past.length > 3600 - WINDOW) {
      past.shift();
    }
    series.push(next());
    void emit("live", view());
    void emit("tray", mockTrayView(series));
  }, 1000);
}

/**
 * The first-run wizard's commands over a mutable service `state` and `status`: installs take a
 * few seconds, the location download about 15 s. Mirrors `setup::view` on the Rust side.
 */
function mockSetup(state: ServiceState, status: Status) {
  const firstRun = state.state !== "connected";
  let done = !firstRun;
  let serviceJob: Step = { state: "needed", error: null };
  let npcapJob: Step = { state: "needed", error: null };
  const goOnline = (npcap: boolean) => {
    Object.assign(state, { state: "connected", service: "mock service", capture: { npcap, etw: true } });
    delete (state as { reason?: string }).reason;
    void emit("service", { ...state });
  };
  const busy = (phase: Phase, d = 0, t = 0): Step => ({ state: "busy", phase, done: d, total: t });
  if (firstRun) {
    status.geoMonth = null;
    status.geoChecking = true;
  }
  const view = (): SetupView => {
    const connected = state.state === "connected";
    const npcapOn = state.state === "connected" && state.capture.npcap;
    const service: Step = connected ? { state: "ready" } : serviceJob;
    const npcap: Step = !connected ? { state: "unknown" } : npcapOn ? { state: "ready" } : npcapJob;
    const geo: Step = !connected
      ? { state: "unknown" }
      : status.geoMonth
        ? { state: "ready" }
        : status.geoError && !status.geoChecking
          ? { state: "needed", error: status.geoError }
          : busy("download", status.geoProgress.done, status.geoProgress.total);
    const todo = [service, npcap, geo].some((s) => s.state === "needed" || s.state === "busy");
    if (!done && [service, npcap, geo].every((s) => s.state === "ready")) {
      done = true;
    }
    return { wizard: !done && todo, service, npcap, geo, geoMonth: status.geoMonth };
  };
  const startGeo = () => {
    status.geoChecking = true;
    status.geoError = null;
    status.geoProgress = { done: 0, total: 62_000_000 };
    const tick = setInterval(() => {
      status.geoProgress = { ...status.geoProgress, done: status.geoProgress.done + 4_100_000 };
      if (status.geoProgress.done >= status.geoProgress.total) {
        clearInterval(tick);
        status.geoChecking = false;
        status.geoMonth = "2026-11";
      }
    }, 1000);
  };
  return {
    setup_view: view,
    finish_setup: () => {
      done = true;
    },
    install_service: () => {
      serviceJob = busy("permission");
      setTimeout(() => (serviceJob = busy("starting")), 1500);
      setTimeout(() => {
        goOnline(false);
        startGeo();
      }, 2500);
    },
    install_npcap: () => {
      let d = 0;
      npcapJob = busy("download", d, 1_200_000);
      const tick = setInterval(() => {
        d += 300_000;
        npcapJob = busy("download", d, 1_200_000);
        if (d >= 1_200_000) {
          clearInterval(tick);
          npcapJob = busy("installer");
          setTimeout(() => (npcapJob = busy("starting")), 3000);
          setTimeout(() => goOnline(true), 4500);
        }
      }, 400);
    },
  };
}

/** Fake history starts this many days ago. */
const RECORDED = 500;
const localToday = () => Math.floor((Date.now() / 1000 - new Date().getTimezoneOffset() * 60) / 86_400);
const noise = (day: number, salt: number) => (Math.sin(day * 12.9898 + salt * 78.233) * 43758.5453) % 1;
const recorded = (day: number) => day > localToday() - RECORDED && day <= localToday();
/** A day's bytes: busier on weekends (1970-01-01 was a Thursday). */
const dayDown = (day: number) => {
  const weekend = [2, 3].includes(day % 7);
  return recorded(day) ? (weekend ? 30e9 : 14e9) * (0.6 + 0.4 * Math.abs(noise(day, 1))) : 0;
};
const dayUp = (day: number) => (recorded(day) ? 1.5e9 * (0.4 + 0.6 * Math.abs(noise(day, 2))) : 0);

/** The host drawer over fake traffic: the host's share of each app that talks to it. */
function mockHostView(name: string, scope: HostScope, series: { d: number; u: number }[]): HostView {
  const talking = APPS.flatMap((a) => a.hosts.filter((h) => h.host === name).map((h) => ({ a, h })));
  if (talking.length === 0) {
    throw new Error(`mock: no host ${name}`);
  }
  const h = talking[0].h;
  const today = localToday();
  const days = scope.kind === "days" ? scope.to - scope.from + 1 : 0;
  const step = scope.kind === "days" ? 86_400_000 : scope.range === "5m" ? 1000 : scope.range === "1h" ? 60_000 : scope.range === "24h" ? 600_000 : 14_400_000;
  const slots = scope.kind === "days" ? days : scope.range === "5m" ? WINDOW : scope.range === "1h" ? 60 : scope.range === "24h" ? 144 : 180;
  const pick = (i: number) => series[(i * 7) % series.length];
  const bands = talking.map(({ a, h: x }) => ({
    name: a.name,
    color: a.color,
    down: Array.from({ length: slots }, (_, i) => pick(i).d * a.down * x.share),
    up: Array.from({ length: slots }, (_, i) => pick(i).u * a.up * x.share),
  }));
  const total = (k: "down" | "up") => Array.from({ length: slots }, (_, i) => bands.reduce((s, b) => s + b[k][i], 0));
  const secs = step / 1000;
  const down = Math.round(total("down").reduce((s, v) => s + v, 0) * secs);
  const up = Math.round(total("up").reduce((s, v) => s + v, 0) * secs);
  const share = talking.reduce((s, t) => s + t.a.down * t.h.share, 0);
  return {
    ...h,
    countryName: h.country ? (MOCK_COUNTRIES[h.country] ?? h.country) : null,
    down,
    up,
    packets: Math.round(down / 1300),
    todayDown: Math.round(dayDown(today) * share * 0.6),
    todayUp: Math.round(dayUp(today) * share * 0.6),
    allDown: Math.round(dayDown(today) * share * 140),
    allUp: Math.round(dayUp(today) * share * 140),
    firstDay: today - 140,
    lastSeen: Date.now(),
    active: true,
    graph: {
      start: Date.now() - (slots - 1) * step,
      step,
      downMax: Math.max(...total("down")),
      upMax: Math.max(...total("up")),
      down: total("down"),
      up: total("up"),
      bands,
    },
    apps: talking.map(({ a, h: x }) => ({
      path: a.path,
      name: a.name,
      exe: a.path.split("\\").pop() ?? "",
      color: a.color,
      down: Math.round(down * ((a.down * x.share) / share)),
      up: Math.round(up * ((a.down * x.share) / share)),
    })),
    days: Array.from({ length: 30 }, (_, i) => {
      const day = today - 29 + i;
      return { day, down: Math.round(dayDown(day) * share * 0.6), up: Math.round(dayUp(day) * share * 0.6) };
    }),
    today,
    addrs: h.addrs.length > 0 ? h.addrs : ["142.250.179.164", "142.250.179.132", "2a00:1450:400e:80f::2004"],
    addrCount: h.addrs.length > 0 ? h.addrs.length : 3,
    ports: h.service === "Local network" ? [{ proto: "udp", port: 53, down: 40_000, up: 18_000 }] : [
      { proto: "udp", port: 443, down: 3_100_000, up: 170_000 },
      { proto: "tcp", port: 443, down: 412_000, up: 28_000 },
    ],
  };
}

/** The History bars as the Rust side builds them: top 4 apps, then "other"; a host's sliver when set. */
function historyView(days: number | null, host: string | null = null): HistoryView {
  const today = localToday();
  const from = days === null ? today - RECORDED + 1 : today - days + 1;
  const step = today - from + 1 > 90 ? 7 : 1;
  const first = step === 7 ? from - ((((from + 3) % 7) + 7) % 7) : from;
  const n = Math.floor((today - first) / step) + 1;
  const bars = Array.from({ length: n }, (_, i) => first + i * step);
  const sum = (pick: (d: number) => number, i: number) => {
    let s = 0;
    for (let d = Math.max(bars[i], from); d < bars[i] + step && d <= today; d++) {
      s += pick(d);
    }
    return s;
  };
  const slice = host === null ? 1 : 0.04;
  const down = bars.map((_, i) => sum(dayDown, i) * slice);
  const up = bars.map((_, i) => sum(dayUp, i) * slice);
  const band = (name: string, color: number | null, dShare: number, uShare: number) => ({
    name,
    color,
    down: down.map((v) => v * dShare),
    up: up.map((v) => v * uShare),
  });
  return {
    step,
    from,
    bars,
    today,
    downMax: Math.max(...down),
    upMax: Math.max(...up),
    down,
    up,
    bands: [
      ...APPS.slice(0, 4).map((a) => band(a.name, a.color, a.down, a.up)),
      band("other", null, 0.05, 0.15),
    ],
  };
}

/** History totals: the mock apps sharing `down` / `up` bytes. */
function traffic(down: number, up: number): AppRate[] {
  return APPS.map((a) => ({
    path: a.path,
    name: a.name,
    down: Math.round(down * a.down),
    up: Math.round(up * a.up),
    packetsDown: Math.round((down * a.down) / 1400),
    packetsUp: Math.round((up * a.up) / 300),
    hosts: a.hosts.map(({ share, color: _color, ...h }) => ({
      ...h,
      down: Math.round(down * a.down * share),
      up: Math.round(up * a.up * share),
      packetsDown: Math.round((down * a.down * share) / 1400),
      packetsUp: Math.round((up * a.up * share) / 300),
    })),
  }));
}

const MOCK_HOMES: HomeLocation[] = [
  { label: "Brussels", country: "BE", lat: 50.85, lon: 4.35 },
  { label: "Antwerp", country: "BE", lat: 51.22, lon: 4.4 },
  { label: "Amsterdam", country: "NL", lat: 52.37, lon: 4.9 },
  { label: "London", country: "GB", lat: 51.51, lon: -0.13 },
  { label: "Paris", country: "FR", lat: 48.86, lon: 2.35 },
  { label: "New York", country: "US", lat: 40.71, lon: -74.01 },
  { label: "San Francisco", country: "US", lat: 37.77, lon: -122.42 },
  { label: "Tokyo", country: "JP", lat: 35.68, lon: 139.77 },
];

const MOCK_COUNTRIES: Record<string, string> = {
  US: "United States",
  BE: "Belgium",
  NL: "Netherlands",
  SE: "Sweden",
  FR: "France",
};

function haversineKm(lat1: number, lon1: number, lat2: number, lon2: number): number {
  const rad = Math.PI / 180;
  const dlat = (lat2 - lat1) * rad;
  const dlon = (lon2 - lon1) * rad;
  const a =
    Math.sin(dlat / 2) ** 2 +
    Math.cos(lat1 * rad) * Math.cos(lat2 * rad) * Math.sin(dlon / 2) ** 2;
  return Math.round(6371 * 2 * Math.asin(Math.min(1, Math.sqrt(a))));
}

function mockMapView(
  range: Range,
  appFilter: string | null,
  savedHome: HomeLocation | null,
  series: { d: number; u: number }[],
): MapView {
  const scale = range === "5m" ? 300 : range === "1h" ? 3600 : range === "24h" ? 86400 : 2_592_000;
  const home = savedHome ?? MOCK_HOMES[0];
  const last = series[series.length - 1];
  const citiesMap = new Map<string, CityNode>();
  const countriesMap = new Map<string, CountryGroup>();
  const localHosts: MapHostRow[] = [];
  let localDown = 0;
  let localUp = 0;
  const remoteSet = new Set<string>();

  for (const a of APPS) {
    if (appFilter && appFilter !== a.path) continue;
    for (const h of a.hosts) {
      const down = Math.round(2_100_000 * scale * a.down * h.share);
      const up = Math.round(96_000 * scale * a.up * h.share);
      const packets = Math.round(down / 1300);
      const row: MapHostRow = {
        host: h.host,
        service: h.service,
        color: h.color,
        country: h.country,
        city: h.city,
        appPath: a.path,
        appName: a.name,
        appColor: a.color,
        asn: h.asn,
        network: h.network,
        packets,
        down,
        up,
      };
      if (h.service === "Local network" || !h.country) {
        localDown += down;
        localUp += up;
        localHosts.push(row);
        continue;
      }
      remoteSet.add(h.host);
      let c = countriesMap.get(h.country);
      if (!c) {
        c = {
          code: h.country,
          name: MOCK_COUNTRIES[h.country] ?? h.country,
          down: 0,
          up: 0,
          packets: 0,
          services: [],
          hosts: [],
        };
        countriesMap.set(h.country, c);
      }
      c.down += down;
      c.up += up;
      c.packets += packets;
      if (h.service && !c.services.includes(h.service)) c.services.push(h.service);
      c.hosts.push(row);

      if (h.lat !== null && h.lon !== null && h.city) {
        const key = `${h.country}:${h.city}`;
        const existing = citiesMap.get(key);
        if (existing) {
          existing.down += down;
          existing.up += up;
          existing.packets += packets;
          existing.hostCount += 1;
        } else {
          citiesMap.set(key, {
            country: h.country,
            city: h.city,
            lat: h.lat,
            lon: h.lon,
            down,
            up,
            packets,
            hostCount: 1,
            distanceKm: haversineKm(home.lat, home.lon, h.lat, h.lon),
            active: range === "5m",
          });
        }
      }
    }
  }

  const cities = [...citiesMap.values()].sort((a, b) => b.down + b.up - (a.down + a.up));
  const countries = [...countriesMap.values()].sort((a, b) => b.down + b.up - (a.down + a.up));
  return {
    range,
    downRate: Math.round(last.d),
    upRate: Math.round(last.u),
    home,
    homeAuto: savedHome === null,
    apps: APPS.map((a) => ({ path: a.path, name: a.name, color: a.color })),
    cities,
    countries,
    local: { down: localDown, up: localUp, hosts: localHosts },
    unlocated: { down: 0, up: 0, hosts: [] },
    maxDistanceKm: cities.length > 0 ? Math.max(...cities.map((c) => c.distanceKm)) : null,
    remoteHosts: remoteSet.size,
    countryCount: countries.length,
  };
}

function mockFlowView(range: Range, group: FlowGroup, dir: FlowDir, pick: FlowPick | null): FlowView {
  const scale = range === "5m" ? 300 : range === "1h" ? 3600 : range === "24h" ? 86400 : 2_592_000;
  const val = (d: number, u: number) => (dir === "both" ? d + u : dir === "down" ? d : u);
  const targetOf = (h: MockHost) => {
    if (group === "services") return { id: h.service ?? h.host, name: h.service ?? h.host, iconKey: h.service, color: h.color };
    if (group === "networks") {
      const name = h.service === "Local network" ? "Local network" : h.network ?? "Unknown network";
      return { id: name, name, iconKey: null, color: h.color };
    }
    const id = h.country ?? "Local network";
    return { id, name: h.country ? (MOCK_COUNTRIES[h.country] ?? h.country) : "Local network", iconKey: h.country, color: h.color };
  };

  let totalDown = 0;
  let totalUp = 0;
  const leftMap = new Map<string, FlowNode>();
  const rightMap = new Map<string, FlowNode>();
  const edgeMap = new Map<string, FlowEdge>();
  const raw: { appPath: string; appName: string; appColor: number; targetId: string; h: MockHost; down: number; up: number; packets: number }[] = [];

  for (const a of APPS) {
    for (const h of a.hosts) {
      const down = Math.round(2_100_000 * scale * a.down * h.share);
      const up = Math.round(96_000 * scale * a.up * h.share);
      const v = val(down, up);
      if (v === 0) continue;
      totalDown += down;
      totalUp += up;
      const t = targetOf(h);
      const ln = leftMap.get(a.path) ?? { id: a.path, name: a.name, iconKey: a.path, color: a.color, value: 0, down: 0, up: 0, isOther: false };
      ln.value += v; ln.down += down; ln.up += up;
      leftMap.set(a.path, ln);

      const rn = rightMap.get(t.id) ?? { id: t.id, name: t.name, iconKey: t.iconKey, color: t.color, value: 0, down: 0, up: 0, isOther: false };
      rn.value += v; rn.down += down; rn.up += up;
      rightMap.set(t.id, rn);

      const ek = `${a.path}->${t.id}`;
      const e = edgeMap.get(ek) ?? { from: a.path, to: t.id, color: a.color, value: 0, down: 0, up: 0 };
      e.value += v; e.down += down; e.up += up;
      edgeMap.set(ek, e);

      raw.push({ appPath: a.path, appName: a.name, appColor: a.color, targetId: t.id, h, down, up, packets: Math.round(down / 1300) });
    }
  }

  const left = [...leftMap.values()].sort((a, b) => b.value - a.value);
  const right = [...rightMap.values()].sort((a, b) => b.value - a.value);
  const edges = [...edgeMap.values()].sort((a, b) => b.value - a.value);
  const activePick: FlowPick | null =
    pick ?? (edges[0] ? { kind: "edge", app: edges[0].from, target: edges[0].to } : null);

  let selected: FlowDetail | null = null;
  if (activePick) {
    const matched = raw.filter((r) =>
      activePick.kind === "edge"
        ? r.appPath === activePick.app && r.targetId === activePick.target
        : activePick.kind === "app"
          ? r.appPath === activePick.app
          : r.targetId === activePick.target,
    );
    const hosts: FlowHostRow[] = matched
      .map((r) => ({
        host: r.h.host,
        service: r.h.service,
        color: r.h.color,
        country: r.h.country,
        city: r.h.city,
        appName: r.appName,
        network: r.h.network,
        device: r.h.device,
        maker: r.h.maker,
        addrs: r.h.addrs,
        packets: r.packets,
        down: r.down,
        up: r.up,
      }))
      .sort((a, b) => val(b.down, b.up) - val(a.down, a.up));
    const ln = activePick.kind !== "target" ? leftMap.get(activePick.app) : undefined;
    const rn = activePick.kind !== "app" ? rightMap.get(activePick.target) : undefined;
    selected = {
      pick: activePick,
      leftLabel: ln ? ln.name : `${new Set(matched.map((m) => m.appPath)).size} apps`,
      leftIcon: ln ? ln.iconKey : null,
      leftColor: ln ? ln.color : null,
      rightLabel: rn ? rn.name : `${new Set(matched.map((m) => m.targetId)).size} ${group}`,
      rightIcon: rn ? rn.iconKey : null,
      rightColor: rn ? rn.color : null,
      down: matched.reduce((s, m) => s + m.down, 0),
      up: matched.reduce((s, m) => s + m.up, 0),
      packets: matched.reduce((s, m) => s + m.packets, 0),
      hosts,
    };
  }

  return {
    range,
    group,
    dir,
    totalDown,
    totalUp,
    appCount: left.length,
    targetCount: right.length,
    left,
    right,
    edges,
    selected,
  };
}

/** The R13 breakdown from the fake apps' shares of the newest second; Discord chatters in small packets. */
function mockBreakdown(by: BreakdownBy, group: BreakdownGroup, series: { d: number; u: number }[]): BreakdownView {
  const last = series[series.length - 1];
  const s60 = series.slice(-60);
  const blank = { name: "", exe: "", service: null, device: null, maker: null, port: null, addrs: [], country: null, children: [] };
  const finish = (r: BreakdownRow): BreakdownRow => {
    const avgPacket = r.packets ? Math.round((r.down + r.up) / r.packets) : null;
    return { ...r, avgPacket, smallPackets: (r.packets ?? 0) >= 400 && avgPacket !== null && avgPacket < 100 };
  };
  const hostRow = (h: MockHost, down: number, up: number, today: number, k: number): BreakdownRow =>
    finish({
      ...blank,
      key: h.host,
      color: h.color,
      service: h.service,
      device: h.device,
      maker: h.maker,
      port: h.port,
      addrs: h.addrs,
      country: h.country,
      down: Math.round(down * h.share),
      up: Math.round(up * h.share),
      packets: Math.round(((down + up) * h.share) / 1300),
      avgPacket: null,
      smallPackets: false,
      count: 1,
      newCount: k === 0 && h.share < 0.05 ? 1 : 0,
      todayDown: Math.round(today * h.share),
      todayUp: Math.round(today * h.share * 0.06),
      spark: s60.map((s) => Math.round((s.d + s.u) * h.share * 0.2)),
    });
  const apps = APPS.map((a, k) => {
    const chatty = a.name === "Discord";
    const down = last.d * a.down;
    const up = last.u * a.up;
    const today = 26_200_000_000 * a.down;
    const children = a.hosts.map((h) => hostRow(h, down, up, today, k));
    return finish({
      ...blank,
      key: a.path,
      name: a.name,
      exe: a.path.split("\\").pop() ?? "",
      color: a.color,
      down: Math.round(down),
      up: Math.round(up),
      packets: chatty ? 1180 : Math.round((down + up) / 1300),
      avgPacket: null,
      smallPackets: false,
      count: a.hosts.length,
      newCount: children.reduce((n, c) => n + c.newCount, 0),
      todayDown: Math.round(today),
      todayUp: Math.round(1_410_000_000 * a.up),
      spark: s60.map((s) => Math.round((s.d * a.down + s.u * a.up) * 0.9)),
      children,
    });
  });
  const key = (r: BreakdownRow): number =>
    ({ down: r.down, up: r.up, todayDown: r.todayDown, todayUp: r.todayUp, packets: r.packets ?? 0, hosts: r.count })[by];
  const sorted = (rows: BreakdownRow[]) => rows.sort((x, y) => key(y) - key(x));
  const rows = group === "apps" ? apps.map((a) => ({ ...a, children: sorted(a.children) })) : apps.flatMap((a) => a.children);
  return { at: Math.floor(Date.now() / 1000) * 1000, by, group, rows: sorted(rows) };
}

function mockTrayView(series: { d: number; u: number }[]): TrayView {
  const s60 = series.slice(-60);
  const at = Math.floor(Date.now() / 1000) * 1000;
  const last = s60[s60.length - 1] ?? { d: 0, u: 0 };
  const wobble = (k: number, i: number) => 1 + 0.35 * Math.sin(i / 9 + k * 2);
  const per = APPS.map((a, k) => ({
    down: s60.map((s, i) => s.d * a.down * wobble(k, i)),
    up: s60.map((s, i) => s.u * a.up * wobble(k, i)),
  }));
  const sum = (v: number[]) => v.reduce((x, y) => x + y, 0);
  const top = [0, 1, 2, 3];
  const rest = [4, 5];
  const fold = (pick: "down" | "up") => s60.map((_, i) => rest.reduce((s, k) => s + per[k][pick][i], 0));
  return {
    downRate: Math.round(last.d),
    upRate: Math.round(last.u),
    todayDown: 26_200_000_000,
    todayUp: 1_410_000_000,
    graph: {
      start: at - 59_000,
      step: 1000,
      downMax: Math.max(1, ...s60.map((s) => s.d)),
      upMax: Math.max(1, ...s60.map((s) => s.u)),
      down: s60.map((s) => s.d),
      up: s60.map((s) => s.u),
      bands: [
        ...top.map((k) => ({ name: APPS[k].name, color: APPS[k].color, down: per[k].down, up: per[k].up })),
        { name: "other", color: null, down: fold("down"), up: fold("up") },
      ],
    },
    apps: APPS.slice(0, 5).map((a, k) => {
      const d = Math.round(sum(per[k].down));
      const u = Math.round(sum(per[k].up));
      return {
        path: a.path,
        name: a.name,
        color: a.color,
        down: d,
        up: u,
        hosts: a.hosts.slice(0, 3).map((h) => ({
          host: h.host,
          service: h.service,
          color: h.color,
          country: h.country,
          device: h.device,
          maker: h.maker,
          addrs: h.addrs,
          down: Math.round(d * h.share),
          up: Math.round(u * h.share),
        })),
      };
    }),
  };
}
