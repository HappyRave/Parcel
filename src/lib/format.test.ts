import { describe, expect, it } from "vitest";
import { bytes, count, dayLabel, daySpan, hostLines, localPlace, monthLabel, parts, rate } from "./format";

describe("hostLines", () => {
  const none = { device: null, maker: null, port: null, addrs: [] as string[] };

  it("reads LAN rows as device over port · address", () => {
    const h = { ...none, host: "5c:aa:fd:01:02:03", service: "Local network", device: "Living Room", maker: "Sonos", port: "mDNS", addrs: ["192.168.1.19", "fe80::19"] };
    expect(hostLines(h)).toEqual({ title: "Living Room", detail: "mDNS · 192.168.1.19", tip: "192.168.1.19\nfe80::19" });
  });

  it("falls back to the service for an unnamed LAN row", () => {
    const h = { ...none, host: "224.0.0.251", service: "Local network", port: "mDNS", addrs: ["224.0.0.251"] };
    expect(hostLines(h).title).toBe("Local network");
    expect(hostLines(h).detail).toBe("mDNS · 224.0.0.251");
  });

  it("reads other rows as service over host", () => {
    expect(hostLines({ ...none, host: "www.youtube.com", service: "YouTube" })).toEqual({ title: "YouTube", detail: "www.youtube.com", tip: "www.youtube.com" });
    expect(hostLines({ ...none, host: "1.2.3.4", service: null }).detail).toBeNull();
  });
});

describe("localPlace", () => {
  const lan = { service: "Local network", device: null, maker: null, addrs: [] as string[] };

  it("leaves remote hosts alone", () => {
    expect(localPlace({ ...lan, service: "YouTube", addrs: ["142.250.1.1"] })).toBeNull();
  });

  it("names loopback and the router first", () => {
    expect(localPlace({ ...lan, device: "node.exe", maker: "This PC", addrs: ["127.0.0.1"] })).toBe("This PC");
    expect(localPlace({ ...lan, device: "Router", maker: "TP-Link", addrs: ["192.168.1.1"] })).toBe("Router");
  });

  it("reads the rest from the first address", () => {
    expect(localPlace({ ...lan, addrs: ["224.0.0.251"] })).toBe("Multicast");
    expect(localPlace({ ...lan, addrs: ["239.255.255.250"] })).toBe("Multicast");
    expect(localPlace({ ...lan, addrs: ["255.255.255.255"] })).toBe("Multicast");
    expect(localPlace({ ...lan, addrs: ["ff02::fb"] })).toBe("Multicast");
    expect(localPlace({ ...lan, addrs: ["fe80::1c2:9aff:fe31:7d10"] })).toBe("Link-local");
    expect(localPlace({ ...lan, addrs: ["169.254.10.2"] })).toBe("Link-local");
    expect(localPlace({ ...lan, addrs: ["192.168.1.20", "fe80::20"] })).toBe("LAN");
    expect(localPlace({ ...lan, addrs: [] })).toBe("LAN");
  });
});

// Local days since 1970-01-01.
const NOV_30_2026 = 20_787;

describe("days", () => {
  it("names a local day without the time zone shifting it", () => {
    expect(dayLabel(NOV_30_2026)).toBe("30 Nov");
    expect(dayLabel(NOV_30_2026, true)).toBe("30 Nov 2026");
    expect(monthLabel(NOV_30_2026)).toBe("Nov 2026");
  });

  it("writes a span as short as it can", () => {
    expect(daySpan(NOV_30_2026, NOV_30_2026)).toBe("30 Nov");
    expect(daySpan(NOV_30_2026 - 6, NOV_30_2026 - 1)).toBe("24 – 29 Nov");
    expect(daySpan(NOV_30_2026 - 33, NOV_30_2026 - 27)).toBe("28 Oct – 3 Nov");
    expect(daySpan(NOV_30_2026 - 337, NOV_30_2026)).toBe("28 Dec 2025 – 30 Nov 2026");
  });
});

describe("parts", () => {
  it("splits the number from its unit for KPIs", () => {
    expect(parts(4_100_000)).toEqual(["4.1", "MB"]);
    expect(parts(96)).toEqual(["96", "B"]);
  });
});

describe("count", () => {
  it("groups thousands", () => {
    expect(count(30072)).toBe("30,072");
    expect(count(7)).toBe("7");
  });
});

describe("bytes", () => {
  it("uses the same steps without a per-second suffix", () => {
    expect(bytes(0)).toBe("0 B");
    expect(bytes(1_234_567_890)).toBe("1.2 GB");
    expect(bytes(250_400)).toBe("250 KB");
  });
});

describe("rate", () => {
  it("keeps bytes whole", () => {
    expect(rate(0)).toBe("0 B/s");
    expect(rate(999)).toBe("999 B/s");
  });

  it("shows one decimal below 100", () => {
    expect(rate(4_100_000)).toBe("4.1 MB/s");
    expect(rate(1000)).toBe("1.0 KB/s");
  });

  it("drops the decimal from 100 up", () => {
    expect(rate(96_400)).toBe("96.4 KB/s");
    expect(rate(250_400)).toBe("250 KB/s");
  });

  it("stops at TB", () => {
    expect(rate(5e15)).toBe("5000 TB/s");
  });
});
