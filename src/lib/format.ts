const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** An amount split for a KPI's big number and small unit: `[4.1, "MB"]` shown as `4.1 MB`. */
export function parts(n: number): [string, string] {
  let value = n;
  let unit = 0;
  while (value >= 1000 && unit < UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const shown = unit === 0 || value >= 100 ? Math.round(value).toString() : value.toFixed(1);
  return [shown, UNITS[unit]];
}

/** An amount of data as the lab mocks write it: `4.1 MB`, `96 KB`, `0 B`. */
export function bytes(n: number): string {
  return parts(n).join(" ");
}

/** Bytes per second: `4.1 MB/s`, `96 KB/s`, `0 B/s`. */
export function rate(bytesPerSec: number): string {
  return `${bytes(bytesPerSec)}/s`;
}

/** A count with thousands separators: `30,072`. */
export function count(n: number): string {
  return Math.round(n).toLocaleString("en-US");
}

type HostLines = {
  host: string;
  service: string | null;
  device: string | null;
  maker: string | null;
  port: string | null;
  addrs: string[];
};

/**
 * A host row's two lines and tooltip. LAN and loopback rows (they carry addresses) read
 * `Living Room` over `mDNS · 192.168.1.19`; others the service over the host.
 */
export function hostLines(h: HostLines): { title: string; detail: string | null; tip: string } {
  if (h.addrs.length) {
    const detail = [h.port, h.addrs[0]].filter(Boolean).join(" · ");
    return { title: h.device ?? h.service ?? h.addrs[0], detail, tip: h.addrs.join("\n") };
  }
  const title = h.service ?? h.host;
  return { title, detail: title !== h.host ? h.host : null, tip: h.host };
}

type LocalHost = { service: string | null; device: string | null; maker: string | null; addrs: string[] };

/** R11 A: where a local row sits (This PC, Router, Multicast, Link-local, LAN); null for remote hosts. */
export function localPlace(h: LocalHost): string | null {
  if (h.service !== "Local network") {
    return null;
  }
  if (h.maker === "This PC") {
    return "This PC";
  }
  if (h.device === "Router") {
    return "Router";
  }
  const addr = h.addrs[0] ?? "";
  if (/^(22[4-9]|23\d)\.|^255\.255\.255\.255$|^ff/i.test(addr)) {
    return "Multicast";
  }
  if (/^169\.254\.|^fe[89ab]/i.test(addr)) {
    return "Link-local";
  }
  return "LAN";
}

/** The network column: `AS15169 Google LLC`, or a local row's maker. */
export function hostNetwork(h: LocalHost & { asn: number | null; network: string | null }): string {
  if (localPlace(h)) {
    return h.maker ?? "—";
  }
  return h.asn ? `AS${h.asn} ${h.network ?? ""}` : "";
}

const MONTHS =["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** A local day (days since 1970-01-01) as `[day of month, month index, year]`. */
function civil(day: number): [number, number, number] {
  const d = new Date(day * 86_400_000);
  return [d.getUTCDate(), d.getUTCMonth(), d.getUTCFullYear()];
}

/** A local day: `24 Nov`, or `24 Nov 2025` with the year. */
export function dayLabel(day: number, year = false): string {
  const [d, m, y] = civil(day);
  return year ? `${d} ${MONTHS[m]} ${y}` : `${d} ${MONTHS[m]}`;
}

/** A local day's month: `Nov 2026`. */
export function monthLabel(day: number): string {
  const [, m, y] = civil(day);
  return `${MONTHS[m]} ${y}`;
}

/** Local days `from` to `to`: `18 Nov`, `12 – 18 Nov`, `28 Oct – 3 Nov`, `28 Dec 2025 – 3 Jan 2026`. */
export function daySpan(from: number, to: number): string {
  const [d0, m0, y0] = civil(from);
  const [, m1, y1] = civil(to);
  if (from === to) {
    return dayLabel(from);
  }
  if (y0 !== y1) {
    return `${dayLabel(from, true)} – ${dayLabel(to, true)}`;
  }
  return m0 === m1 ? `${d0} – ${dayLabel(to)}` : `${dayLabel(from)} – ${dayLabel(to)}`;
}

/** Local wall-clock time of `ms`: `14:32:08`. */
export function clock(ms: number): string {
  return new Date(ms).toLocaleTimeString("en-GB", { hour12: false });
}
