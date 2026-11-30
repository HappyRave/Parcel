import { describe, expect, it } from "vitest";
import { resolveTheme } from "./settings.svelte";

describe("resolveTheme", () => {
  it("follows Windows on System", () => {
    expect(resolveTheme("system", true)).toBe("light");
    expect(resolveTheme("system", false)).toBe("dark");
  });

  it("keeps a chosen theme whatever Windows says", () => {
    expect(resolveTheme("dark", true)).toBe("dark");
    expect(resolveTheme("light", false)).toBe("light");
  });
});
