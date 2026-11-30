import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import type {
  AppRate,
  Commands,
  HistoryView,
  HostRow,
  LiveView,
  Range,
  ServiceState,
  Settings,
  Status,
} from "$lib/api";

const WINDOW = 300;

type MockHost = Omit<HostRow, "down" | "up" | "packets" | "spark"> & { share: number };

const host = (
  name: string,
  service: string | null,
  country: string | null,
  city: string | null,
  asn: number | null,
  network: string | null,
  color: number | null,
  share: number,
): MockHost => ({ host: name, service, domain: null, country, city, asn, network, color, share });

/** Fake apps: a share of the download / upload, a palette colour, hosts. */
const APPS = [
  {
    path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
    name: "Google Chrome",
    color: 0,
    down: 0.62,
    up: 0.45,
    hosts: [
      host("rr3---sn-5hne6nzk.googlevideo.com", "YouTube", "BE", "Brussels", 15169, "Google LLC", 2, 0.7),
      host("www.youtube.com", "YouTube", "BE", "Saint-Ghislain", 15169, "Google LLC", 2, 0.12),
      host("github.githubassets.com", "GitHub", "NL", "Amsterdam", 54113, "Fastly, Inc.", 1, 0.1),
      host("www.google.com", "Google", "BE", "Saint-Ghislain", 15169, "Google LLC", 0, 0.05),
      host("151.101.65.140", "Fastly", "US", "San Francisco", 54113, "Fastly, Inc.", 5, 0.03),
    ],
  },
  {
    path: "C:\\Program Files (x86)\\Steam\\steam.exe",
    name: "Steam",
    color: 1,
    down: 0.18,
    up: 0.05,
    hosts: [host("cache4-ams1.steamcontent.com", "Steam", "NL", "Amsterdam", 32590, "Valve Corporation", 1, 1)],
  },
  {
    path: "C:\\Users\\me\\AppData\\Local\\AnthropicClaude\\claude.exe",
    name: "Claude",
    color: 2,
    down: 0.09,
    up: 0.25,
    hosts: [host("api.anthropic.com", "Anthropic", "US", "Ashburn", 399358, "Anthropic, PBC", 2, 1)],
  },
  {
    path: "C:\\Users\\me\\AppData\\Local\\Discord\\app-1.0\\Discord.exe",
    name: "Discord",
    color: 3,
    down: 0.06,
    up: 0.1,
    hosts: [host("gateway.discord.gg", "Discord", "US", "San Jose", 13335, "Cloudflare, Inc.", 3, 1)],
  },
  {
    path: "C:\\Program Files\\Spotify\\Spotify.exe",
    name: "Spotify",
    color: 4,
    down: 0.03,
    up: 0.07,
    hosts: [host("audio-ak.spotifycdn.com", "Spotify", "SE", "Stockholm", 16625, "Akamai Technologies", 4, 1)],
  },
  {
    path: "C:\\Program Files\\Parcel\\parcel-service.exe",
    name: "Parcel",
    color: 5,
    down: 0.02,
    up: 0.08,
    hosts: [host("www.youtube.com", "YouTube", "BE", "Saint-Ghislain", 15169, "Google LLC", 2, 1)],
  },
];

/** Dev-only fake backend: `pnpm dev`, then open `/?mock`. Ticks a fake Live view every second. */
export function installMock() {
  const state: ServiceState = {
    state: "connected",
    service: "mock service",
    capture: { npcap: true, etw: true },
  };
  let selected: string | null = null;
  let settings: Settings = { theme: "system", graph: "apps", palette: "postal" };
  const status: Status = { geoMonth: "2026-11", geoChecking: false, geoError: null, historyBytes: 184_000_000 };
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
  // Slot ms and count per range, as the Rust side bins them; longer ranges are fixed fakes.
  const BINS: Record<Range, [number, number]> = {
    "5m": [1000, WINDOW],
    "1h": [60_000, 60],
    "24h": [600_000, 144],
    "30d": [14_400_000, 180],
  };
  let range: Range = "5m";
  let long = series;

  const view = (): LiveView => {
    const [step, slots] = BINS[range];
    const series = range === "5m" ? long : long.slice(0, slots);
    const at = Math.floor(Date.now() / step) * step;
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
    const hosts = pick.hosts.map(({ share, ...h }) => ({
      ...h,
      down: Math.round(sum(per[k].down) * share),
      up: Math.round(sum(per[k].up) * share),
      packets: Math.round((sum(per[k].down) * share) / 1300),
      spark: per[k].down.slice(-60).map((v, i) => Math.round(v * share * wobble(3, i * 3))),
    }));
    const last = series[series.length - 1];
    return {
      range,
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
    service_state: () => state,
    history: ({ days }) => historyView(days),
    usage: ({ from, to }) => {
      let down = 0;
      let up = 0;
      for (let d = from; d <= to; d++) {
        down += dayDown(d);
        up += dayUp(d);
      }
      return traffic(down, up);
    },
    select_app: ({ path }) => {
      selected = path;
      void emit("live", view());
    },
    set_range: ({ range: r }) => {
      range = r;
      long = r === "5m" ? series : Array.from({ length: BINS[r][1] }, next);
      void emit("live", view());
    },
    status: () => ({ ...status }),
    update_geo: () => {
      status.geoChecking = true;
      setTimeout(() => (status.geoChecking = false), 2500);
      return { ...status };
    },
    clear_history: () => {
      status.historyBytes = 4096;
      return { ...status };
    },
    get_settings: () => ({ ...settings }),
    set_settings: ({ settings: s }) => {
      settings = s;
      void emit("settings", settings);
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

  setInterval(() => {
    series.shift();
    series.push(next());
    void emit("live", view());
  }, 1000);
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

/** The History bars as the Rust side builds them: top 4 apps, then "other". */
function historyView(days: number | null): HistoryView {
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
  const down = bars.map((_, i) => sum(dayDown, i));
  const up = bars.map((_, i) => sum(dayUp, i));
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
