import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppStats } from "$lib/api";

const mockApi = vi.hoisted(() => ({
  appStats: vi.fn<() => Promise<AppStats>>(),
}));

vi.mock("$lib/api", () => mockApi);

import { HISTORY, INTERVAL_MS, cpuLevel, ramBreakdown, ramTotal, statsFeed, tracePoints } from "./appStats.svelte";

const MB = 1_000_000;

beforeEach(() => {
  vi.clearAllMocks();
  statsFeed.latest = null;
  statsFeed.history = [];
  statsFeed.error = null;
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("cpuLevel", () => {
  it("warms up above 50% and 85%", () => {
    expect([cpuLevel(2), cpuLevel(50), cpuLevel(51), cpuLevel(85), cpuLevel(86)]).toEqual([
      "",
      "",
      "hot",
      "hot",
      "burn",
    ]);
  });
});

describe("tracePoints", () => {
  it("puts the newest sample at the right edge and clamps to the box", () => {
    expect(tracePoints([0, 100], 38, 12)).toBe("36.0,11.0 38.0,1.0");
    const full = tracePoints(Array.from({ length: HISTORY }, () => 150), 38, 12).split(" ");
    expect(full[0]).toBe("0.0,1.0");
    expect(full.at(-1)).toBe("38.0,1.0");
  });
});

describe("ram helpers", () => {
  it("sums working sets and formats the hover split", () => {
    const sample: AppStats = {
      cpu: 12,
      appBytes: 42 * MB,
      viewBytes: 168 * MB,
      serviceBytes: 26 * MB,
    };
    expect(ramTotal(sample)).toBe(236 * MB);
    expect(ramBreakdown(sample)).toBe("app 42.0 MB · view 168 MB · service 26.0 MB");
  });
});

describe("statsFeed", () => {
  it("polls while subscribed, keeps the last 40 s, and stops when nobody watches", async () => {
    vi.useFakeTimers();
    let cpu = 0;
    mockApi.appStats.mockImplementation(async () => ({
      cpu: ++cpu,
      appBytes: 1,
      viewBytes: 2,
      serviceBytes: 3,
    }));

    const stopA = statsFeed.subscribe();
    const stopB = statsFeed.subscribe();
    await vi.advanceTimersByTimeAsync(INTERVAL_MS * (HISTORY + 4));

    expect(statsFeed.history).toHaveLength(HISTORY);
    expect(statsFeed.history.at(-1)).toBe(cpu);
    expect(statsFeed.latest?.serviceBytes).toBe(3);

    stopA();
    await vi.advanceTimersByTimeAsync(INTERVAL_MS);
    const before = mockApi.appStats.mock.calls.length;
    stopB();
    await vi.advanceTimersByTimeAsync(INTERVAL_MS * 5);
    expect(mockApi.appStats.mock.calls.length).toBe(before);
  });

  it("skips samples while the window is hidden and reports a failure", async () => {
    mockApi.appStats.mockRejectedValue("cannot read processes");
    let visibility: DocumentVisibilityState = "hidden";
    vi.stubGlobal("document", {
      get visibilityState() {
        return visibility;
      },
    });

    await statsFeed.tick();
    expect(statsFeed.error).toBeNull();
    expect(mockApi.appStats).not.toHaveBeenCalled();

    visibility = "visible";
    await statsFeed.tick();
    expect(statsFeed.error).toBe("cannot read processes");
    expect([statsFeed.latest, statsFeed.history]).toEqual([null, []]);
  });
});
