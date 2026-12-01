import { describe, expect, it } from "vitest";
import { basis, blur, bucket, fraction, stackScale } from "./curve";

const sum = (a: number[]) => a.reduce((s, v) => s + v, 0);

describe("blur", () => {
  it("leaves values alone without a sigma", () => {
    const v = [1, 5, 2];
    expect(blur(v, 0)).toBe(v);
  });

  it("spreads a burst symmetrically and keeps its total away from the edges", () => {
    const v = new Array(41).fill(0);
    v[20] = 100;
    const b = blur(v, 2.5);
    expect(sum(b)).toBeCloseTo(100);
    expect(b[18]).toBeCloseTo(b[22]);
    expect(Math.max(...b)).toBe(b[20]);
    expect(b[20]).toBeLessThan(20);
  });

  it("keeps a flat line flat, edges included", () => {
    expect(blur([4, 4, 4, 4], 3).every((x) => Math.abs(x - 4) < 1e-9)).toBe(true);
  });
});

describe("bucket", () => {
  it("averages groups, the last one possibly shorter", () => {
    expect(bucket([1, 3, 5, 7, 9], 2)).toEqual([2, 6, 9]);
    const v = [1, 2];
    expect(bucket(v, 1)).toBe(v);
  });
});

describe("fraction", () => {
  it("is linear or log against the max", () => {
    expect(fraction(50, 100, false)).toBe(0.5);
    expect(fraction(100, 100, true)).toBe(1);
    expect(fraction(1000, 1_000_000, true)).toBeCloseTo(0.5, 2);
  });

  it("is 0 for nothing or no max", () => {
    expect(fraction(0, 100, true)).toBe(0);
    expect(fraction(5, 0, false)).toBe(0);
  });
});

describe("stackScale", () => {
  it("is the identity on linear", () => {
    const s = [[1, 2]];
    expect(stackScale(s, 10, false)).toBe(s);
  });

  it("log-scales the total and splits it by share", () => {
    const max = 1_000_000;
    const [a, b] = stackScale([[750], [250]], max, true);
    expect(a[0] + b[0]).toBeCloseTo(fraction(1000, max, true) * max);
    expect(a[0] / b[0]).toBeCloseTo(3);
  });
});

describe("basis", () => {
  const ys = (d: string) => d.match(/-?\d+(\.\d+)?/g)!.map(Number).filter((_, i) => i % 2 === 1);

  it("starts with M, or L when joining, and ends on the last point", () => {
    expect(basis([], [])).toBe("");
    expect(basis([0], [5])).toBe("M0.0,5.0");
    const d = basis([0, 10, 20], [5, 0, 5], true);
    expect(d.startsWith("L0.0,5.0")).toBe(true);
    expect(d.endsWith("L20.0,5.0")).toBe(true);
  });

  it("stays inside the points' range", () => {
    const v = [100, 100, 0, 100, 100, 40, 100];
    const out = ys(basis([0, 10, 20, 30, 40, 50, 60], v));
    expect(Math.min(...out)).toBeGreaterThanOrEqual(0);
    expect(Math.max(...out)).toBeLessThanOrEqual(100);
  });
});
