import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings, UpdateInfo } from "$lib/api";

const mockApi = vi.hoisted(() => ({
  updateCheck: vi.fn<() => Promise<UpdateInfo | null>>(),
}));

const mockSettings = vi.hoisted(() => ({
  settings: {
    theme: "system",
    graph: "apps",
    scale: "linear",
    layers: "stacked",
    smoothing: 3,
    palette: "postal",
    home: null,
    skippedUpdate: null as string | null,
  } satisfies Settings,
  change: vi.fn<(patch: Partial<Settings>) => void>(),
}));

vi.mock("$lib/api", () => mockApi);
vi.mock("$lib/settings.svelte", () => ({
  settings: mockSettings.settings,
  change: (patch: Partial<Settings>) => {
    Object.assign(mockSettings.settings, patch);
    mockSettings.change(patch);
  },
}));

import { checkForUpdates, dismissOffer, skipOffer, updates } from "./updates.svelte";

const OFFER: UpdateInfo = {
  version: "0.2.0",
  current: "0.1.0",
  notes: "Bug fixes.",
  installed: true,
  page: "https://github.com/HappyRave/Parcel/releases/tag/v0.2.0",
};

beforeEach(() => {
  vi.clearAllMocks();
  mockSettings.settings.skippedUpdate = null;
  updates.offer = null;
  updates.checking = false;
  updates.result = null;
});

describe("update checks", () => {
  it("offers a newer release at startup", async () => {
    mockApi.updateCheck.mockResolvedValueOnce(OFFER);
    await checkForUpdates(false);
    expect(updates.offer).toEqual(OFFER);
    expect(mockApi.updateCheck).toHaveBeenCalledWith(false);
  });

  it("stays quiet at startup about a skipped version, while a manual check still offers it", async () => {
    mockApi.updateCheck.mockResolvedValue(OFFER);
    await checkForUpdates(false);
    skipOffer();
    expect(updates.offer).toBeNull();
    expect(mockSettings.change).toHaveBeenCalledWith({ skippedUpdate: "0.2.0" });

    await checkForUpdates(false);
    expect(updates.offer).toBeNull();

    await checkForUpdates(true);
    expect(updates.offer).toEqual(OFFER);
  });

  it("offers a release newer than the skipped one", async () => {
    mockSettings.settings.skippedUpdate = "0.1.9";
    mockApi.updateCheck.mockResolvedValueOnce(OFFER);
    await checkForUpdates(false);
    expect(updates.offer).toEqual(OFFER);
  });

  it("Later closes the popup without skipping", async () => {
    mockApi.updateCheck.mockResolvedValueOnce(OFFER);
    await checkForUpdates(false);
    dismissOffer();
    expect(updates.offer).toBeNull();
    expect(mockSettings.change).not.toHaveBeenCalled();

    mockApi.updateCheck.mockResolvedValueOnce(OFFER);
    await checkForUpdates(false);
    expect(updates.offer).toEqual(OFFER);
  });

  it("reports up to date or an error on manual checks", async () => {
    mockApi.updateCheck.mockResolvedValueOnce(null);
    await checkForUpdates(true);
    expect(updates.result).toBe("Parcel is up to date.");

    mockApi.updateCheck.mockRejectedValueOnce("cannot check for updates: offline");
    await checkForUpdates(true);
    expect(updates.result).toBe("cannot check for updates: offline");
    expect(updates.checking).toBe(false);
  });

  it("only logs startup check errors", async () => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    mockApi.updateCheck.mockRejectedValueOnce("offline");
    await checkForUpdates(false);
    expect(updates.result).toBeNull();
    expect(log).toHaveBeenCalled();
    log.mockRestore();
  });
});
