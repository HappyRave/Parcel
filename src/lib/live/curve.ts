/** Gaussian blur with `sigma` in slots (≤ 0 returns `vals`); weights renormalise at the edges. */
export function blur(vals: number[], sigma: number): number[] {
  if (sigma <= 0) {
    return vals;
  }
  const r = Math.ceil(sigma * 3);
  const w = Array.from({ length: 2 * r + 1 }, (_, j) => Math.exp(-((j - r) ** 2) / (2 * sigma * sigma)));
  return vals.map((_, i) => {
    let sum = 0;
    let total = 0;
    for (let j = -r; j <= r; j++) {
      const k = i + j;
      if (k >= 0 && k < vals.length) {
        sum += vals[k] * w[j + r];
        total += w[j + r];
      }
    }
    return sum / total;
  });
}

/** Means of consecutive groups of `n` slots (the last group may be shorter). */
export function bucket(vals: number[], n: number): number[] {
  if (n <= 1) {
    return vals;
  }
  const out: number[] = [];
  for (let i = 0; i < vals.length; i += n) {
    const end = Math.min(i + n, vals.length);
    let sum = 0;
    for (let k = i; k < end; k++) {
      sum += vals[k];
    }
    out.push(sum / (end - i));
  }
  return out;
}

/** Height fraction (0..1) of `v` against `max`, linear or log. */
export function fraction(v: number, max: number, log: boolean): number {
  if (max <= 0 || v <= 0) {
    return 0;
  }
  return log ? Math.log1p(v) / Math.log1p(max) : Math.min(1, v / max);
}

/**
 * Stacked series ready for a linear scale against `max`: on log the slot's total is log-scaled,
 * then split by each series' share, so the bottom series doesn't swallow the height.
 */
export function stackScale(series: number[][], max: number, log: boolean): number[][] {
  if (!log || series.length === 0) {
    return series;
  }
  const totals = series[0].map((_, i) => series.reduce((s, a) => s + a[i], 0));
  return series.map((s) => s.map((v, i) => (totals[i] > 0 ? (v / totals[i]) * fraction(totals[i], max, true) * max : 0)));
}

/**
 * SVG path segments for a uniform cubic B-spline through the points' neighbourhood: round
 * everywhere, no kinks, and linear in the points, so stacked tops never cross. Starts with `M`,
 * or `L` when `join` is set (to continue an open path).
 */
export function basis(xs: number[], ys: number[], join = false): string {
  const n = xs.length;
  if (n === 0) {
    return "";
  }
  const p = (x: number, y: number) => `${x.toFixed(1)},${y.toFixed(1)}`;
  let out = `${join ? "L" : "M"}${p(xs[0], ys[0])}`;
  if (n < 3) {
    for (let i = 1; i < n; i++) {
      out += ` L${p(xs[i], ys[i])}`;
    }
    return out;
  }
  out += ` L${p((5 * xs[0] + xs[1]) / 6, (5 * ys[0] + ys[1]) / 6)}`;
  const seg = (a: number, b: number, c: number) =>
    ` C${p((2 * xs[a] + xs[b]) / 3, (2 * ys[a] + ys[b]) / 3)} ${p((xs[a] + 2 * xs[b]) / 3, (ys[a] + 2 * ys[b]) / 3)} ${p(
      (xs[a] + 4 * xs[b] + xs[c]) / 6,
      (ys[a] + 4 * ys[b] + ys[c]) / 6,
    )}`;
  for (let i = 2; i < n; i++) {
    out += seg(i - 2, i - 1, i);
  }
  out += seg(n - 2, n - 1, n - 1) + ` L${p(xs[n - 1], ys[n - 1])}`;
  return out;
}
