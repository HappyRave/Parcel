export type MapFraming = "active" | "world" | "europe";

export interface Bounds {
  lon0: number;
  lon1: number;
  lat0: number;
  lat1: number;
}

export interface Projector {
  project: (lon: number, lat: number) => [number, number];
  inverse: (x: number, y: number) => [number, number] | null;
  graticule: () => string;
}

const CONTINENTS: [number, number][][] = [
  // North & Central America
  [
    [-168, 66], [-162, 70], [-140, 70], [-125, 71], [-108, 73], [-92, 73],
    [-80, 70], [-74, 62], [-64, 60], [-56, 52], [-60, 46], [-70, 42],
    [-76, 35], [-81, 25], [-83, 29], [-89, 30], [-97, 26], [-96, 19],
    [-87, 21], [-83, 10], [-78, 8], [-85, 11], [-93, 15], [-105, 20],
    [-112, 24], [-117, 32], [-124, 40], [-125, 49], [-136, 58], [-152, 60],
    [-164, 55], [-166, 60],
  ],
  // Greenland
  [[-52, 60], [-42, 60], [-32, 68], [-20, 75], [-26, 82], [-48, 82], [-68, 77], [-56, 70]],
  // South America
  [
    [-78, 9], [-72, 12], [-62, 10], [-50, 1], [-35, -6], [-38, -14],
    [-42, -23], [-52, -33], [-62, -41], [-67, -54], [-74, -52], [-73, -40],
    [-71, -30], [-70, -18], [-77, -12], [-81, -5], [-79, 2],
  ],
  // Eurasia (mainland)
  [
    [-9, 36], [-9, 43], [-2, 43], [-4, 48], [2, 51], [8, 54], [10, 58],
    [5, 61], [12, 67], [22, 71], [32, 69], [42, 67], [58, 69], [72, 72],
    [92, 75], [112, 74], [136, 72], [162, 69], [176, 66], [170, 60],
    [160, 54], [142, 52], [135, 44], [128, 35], [122, 40], [120, 31],
    [114, 22], [108, 16], [104, 2], [98, 8], [95, 16], [88, 22],
    [80, 9], [73, 19], [66, 25], [56, 26], [58, 22], [50, 14],
    [44, 12], [39, 21], [34, 30], [35, 36], [27, 37], [24, 38],
    [20, 40], [14, 45], [16, 40], [10, 44], [5, 43], [0, 39], [-5, 36],
  ],
  // Great Britain & Ireland
  [[-5.5, 50], [1.5, 51.3], [1.6, 52.8], [-1.5, 55.6], [-2, 57.6], [-5.2, 58.6], [-6, 56], [-4.5, 54.4], [-5, 51.5]],
  [[-10.2, 51.6], [-8, 51.9], [-6.1, 52.3], [-6, 54.5], [-7.5, 55.3], [-9.8, 54]],
  // Iceland
  [[-24, 65.5], [-18, 66.2], [-14, 65], [-16, 63.5], [-22, 64]],
  // Africa
  [
    [-17, 15], [-14, 27], [-6, 35], [10, 37], [15, 32], [25, 31.5],
    [32.5, 31], [38, 21], [43, 12], [51, 12], [45, 2], [40, -10],
    [35, -24], [28, -33], [18.4, -34.4], [15, -26], [12, -14], [9, -2],
    [8, 4], [2, 6], [-8, 4], [-15, 10],
  ],
  // Madagascar
  [[44, -25], [47, -25], [50, -15], [49, -12], [44, -17]],
  // Japan
  [[130, 31.5], [136, 34], [140.5, 36], [141.5, 41], [145, 44], [141, 45], [139, 40], [135, 36], [130, 33.5]],
  // Australia & New Zealand
  [[114, -22], [122, -17], [131, -12], [136, -12], [142, -11], [149, -20], [153.5, -28], [150, -37], [140, -38], [131, -32], [116, -34], [114, -27]],
  [[167, -46], [172, -43], [178, -37.5], [174, -35], [173, -41], [166, -45.5]],
  // Indonesia / Borneo
  [[96, 5], [105, -2], [106, -6], [102, -4]],
  [[109, -3], [117, -3], [118, 5], [113, 3]],
];

const RING_BOXES = CONTINENTS.map((ring) => {
  let minLon = Infinity;
  let maxLon = -Infinity;
  let minLat = Infinity;
  let maxLat = -Infinity;
  for (const [lon, lat] of ring) {
    if (lon < minLon) minLon = lon;
    if (lon > maxLon) maxLon = lon;
    if (lat < minLat) minLat = lat;
    if (lat > maxLat) maxLat = lat;
  }
  return { ring, minLon, maxLon, minLat, maxLat };
});

function inRing(lon: number, lat: number, ring: [number, number][]): boolean {
  let inside = false;
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [xi, yi] = ring[i];
    const [xj, yj] = ring[j];
    const hit = yi > lat !== yj > lat && lon < ((xj - xi) * (lat - yi)) / (yj - yi) + xi;
    if (hit) inside = !inside;
  }
  return inside;
}

export function pointInLand(lon: number, lat: number): boolean {
  for (const b of RING_BOXES) {
    if (lon < b.minLon || lon > b.maxLon || lat < b.minLat || lat > b.maxLat) continue;
    if (inRing(lon, lat, b.ring)) return true;
  }
  return false;
}

/** Bounds covering `home` and any plotted points; defaults to North America + Europe when quiet. */
export function activeBounds(points: { lat: number; lon: number }[]): Bounds {
  if (points.length < 2) {
    return { lon0: -130, lon1: 28, lat0: 20, lat1: 65 };
  }
  let minLon = Infinity;
  let maxLon = -Infinity;
  let minLat = Infinity;
  let maxLat = -Infinity;
  for (const p of points) {
    if (p.lon < minLon) minLon = p.lon;
    if (p.lon > maxLon) maxLon = p.lon;
    if (p.lat < minLat) minLat = p.lat;
    if (p.lat > maxLat) maxLat = p.lat;
  }
  const spanLon = Math.max(36, maxLon - minLon);
  const spanLat = Math.max(24, maxLat - minLat);
  const padLon = Math.max(12, spanLon * 0.14);
  const padLat = Math.max(8, spanLat * 0.18);
  return {
    lon0: Math.max(-175, minLon - padLon),
    lon1: Math.min(175, maxLon + padLon),
    lat0: Math.max(-55, minLat - padLat),
    lat1: Math.min(76, maxLat + padLat),
  };
}

export const EUROPE_BOUNDS: Bounds = { lon0: -12, lon1: 24, lat0: 43, lat1: 62 };

/** Builds a screen projector for `framing` with zoom and pan applied around the viewport centre. */
export function makeProjector(
  w: number,
  h: number,
  framing: MapFraming,
  bounds: Bounds,
  zoom: number,
  panX: number,
  panY: number,
): Projector {
  const applyZoom = (x: number, y: number): [number, number] => [
    (x - w / 2) * zoom + w / 2 + panX,
    (y - h / 2) * zoom + h / 2 + panY,
  ];
  const unapplyZoom = (sx: number, sy: number): [number, number] => [
    (sx - panX - w / 2) / zoom + w / 2,
    (sy - panY - h / 2) / zoom + h / 2,
  ];

  if (framing === "world") {
    const kMax = 1.5 * Math.sqrt((Math.PI * Math.PI) / 3);
    const phiMin = (-56 * Math.PI) / 180;
    const phiMax = (76 * Math.PI) / 180;
    const padX = 16;
    const padY = 12;
    const baseProj = (lon: number, lat: number): [number, number] => {
      const lam = (lon * Math.PI) / 180;
      const phi = (lat * Math.PI) / 180;
      const kx = ((3 * lam) / (2 * Math.PI)) * Math.sqrt(Math.max(0.04, (Math.PI * Math.PI) / 3 - phi * phi));
      const x = padX + ((kx + kMax) / (2 * kMax)) * (w - padX * 2);
      const y = padY + ((phiMax - phi) / (phiMax - phiMin)) * (h - padY * 2);
      return [x, y];
    };
    return {
      project: (lon, lat) => applyZoom(...baseProj(lon, lat)),
      inverse: (sx, sy) => {
        const [x, y] = unapplyZoom(sx, sy);
        const phi = phiMax - ((y - padY) / (h - padY * 2)) * (phiMax - phiMin);
        if (phi < phiMin || phi > phiMax) return null;
        const rad = (Math.PI * Math.PI) / 3 - phi * phi;
        if (rad <= 0.04) return null;
        const kx = ((x - padX) / (w - padX * 2)) * 2 * kMax - kMax;
        const lam = (2 * Math.PI * kx) / (3 * Math.sqrt(rad));
        if (lam < -Math.PI || lam > Math.PI) return null;
        return [(lam * 180) / Math.PI, (phi * 180) / Math.PI];
      },
      graticule: () => {
        const parts: string[] = [];
        for (const lat of [-30, 0, 30, 60]) {
          const pts: string[] = [];
          for (let lon = -180; lon <= 180; lon += 10) {
            const [x, y] = applyZoom(...baseProj(lon, lat));
            pts.push(`${pts.length === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`);
          }
          parts.push(pts.join(""));
        }
        for (const lon of [-120, -60, 0, 60, 120]) {
          const pts: string[] = [];
          for (let lat = -56; lat <= 76; lat += 6) {
            const [x, y] = applyZoom(...baseProj(lon, lat));
            pts.push(`${pts.length === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`);
          }
          parts.push(pts.join(""));
        }
        return parts.join(" ");
      },
    };
  }

  const b = framing === "europe" ? EUROPE_BOUNDS : bounds;
  const baseProj = (lon: number, lat: number): [number, number] => [
    ((lon - b.lon0) / (b.lon1 - b.lon0)) * w,
    ((b.lat1 - lat) / (b.lat1 - b.lat0)) * h,
  ];
  return {
    project: (lon, lat) => applyZoom(...baseProj(lon, lat)),
    inverse: (sx, sy) => {
      const [x, y] = unapplyZoom(sx, sy);
      const lon = b.lon0 + (x / w) * (b.lon1 - b.lon0);
      const lat = b.lat1 - (y / h) * (b.lat1 - b.lat0);
      if (lon < -180 || lon > 180 || lat < -85 || lat > 85) return null;
      return [lon, lat];
    },
    graticule: () => {
      const parts: string[] = [];
      const lonStep = framing === "europe" ? 10 : 30;
      const latStep = framing === "europe" ? 5 : 15;
      for (let lat = -60; lat <= 75; lat += latStep) {
        const [x0, y0] = applyZoom(...baseProj(-180, lat));
        const [x1, y1] = applyZoom(...baseProj(180, lat));
        if (y0 >= -20 && y0 <= h + 20) parts.push(`M${x0.toFixed(1)},${y0.toFixed(1)} L${x1.toFixed(1)},${y1.toFixed(1)}`);
      }
      for (let lon = -180; lon <= 180; lon += lonStep) {
        const [x0, y0] = applyZoom(...baseProj(lon, -65));
        const [x1, y1] = applyZoom(...baseProj(lon, 80));
        if (x0 >= -20 && x0 <= w + 20) parts.push(`M${x0.toFixed(1)},${y0.toFixed(1)} L${x1.toFixed(1)},${y1.toFixed(1)}`);
      }
      return parts.join(" ");
    },
  };
}

/** Single SVG path drawing every dot-matrix land sample in one DOM element. */
export function dotMatrixPath(w: number, h: number, proj: Projector, step = 11): string {
  const segs: string[] = [];
  for (let y = step / 2; y < h; y += step) {
    for (let x = step / 2; x < w; x += step) {
      const coord = proj.inverse(x, y);
      if (!coord) continue;
      if (pointInLand(coord[0], coord[1])) {
        segs.push(`M${x.toFixed(1)},${y.toFixed(1)}h0.01`);
      }
    }
  }
  return segs.join("");
}
