// Refreshes crates/parcel-core/oui.tsv from IEEE's MA-L registry: one `AABBCC<TAB>Maker` line
// per 24-bit MAC prefix, sorted, with legal and filler words dropped ("TP-LINK TECHNOLOGIES
// CO.,LTD." → "TP-LINK"). Run: node scripts/oui.mjs
import { writeFileSync } from "node:fs";

const URL = "https://standards-oui.ieee.org/oui/oui.csv";
const DROP = new Set(
  [
    "inc", "incorporated", "llc", "ltd", "limited", "corp", "corporation", "co", "company", "gmbh",
    "ag", "bv", "sa", "sas", "srl", "spa", "plc", "pte", "pty", "kg", "ab", "oy", "as", "nv",
    "technologies", "technology", "tech", "electronics", "electronic", "international",
    "communications", "communication", "group", "holdings", "industrial", "industries",
    "manufacturing", "systems", "products", "devices", "enterprise", "enterprises", "trading",
    "intelligent", "digital", "foundation", "telecom", "network", "networks", "intl", "the", "of", "and", "&",
  ],
);

function short(name) {
  let words = name
    .replace(/\(.*?\)/g, " ")
    .replace(/\b(?:[A-Za-z]\.){2,}/g, (m) => m.replaceAll(".", "")) // "B.V." → "BV"
    .replace(/[.,]/g, " ")
    .split(/\s+/)
    .filter(Boolean);
  const keep = words.findIndex((w) => DROP.has(w.toLowerCase()));
  if (keep > 0) {
    words = words.slice(0, keep);
  }
  return words.join(" ").trim() || name.trim();
}

/** Splits one CSV line, honouring quoted fields. */
function fields(line) {
  const out = [];
  let cur = "";
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quoted && c === '"' && line[i + 1] === '"') {
      cur += '"';
      i++;
    } else if (c === '"') {
      quoted = !quoted;
    } else if (c === "," && !quoted) {
      out.push(cur);
      cur = "";
    } else {
      cur += c;
    }
  }
  out.push(cur);
  return out;
}

const res = await fetch(URL, { headers: { "User-Agent": "parcel-oui-refresh" } });
if (!res.ok) {
  throw new Error(`${URL}: ${res.status}`);
}
const rows = new Map();
for (const line of (await res.text()).split(/\r?\n/).slice(1)) {
  const [, prefix, org] = fields(line);
  if (/^[0-9A-F]{6}$/.test(prefix ?? "") && org) {
    rows.set(prefix, short(org));
  }
}
// One spelling per maker: "TP-LINK" and "TP-Link" both become the mixed-case one.
const cased = new Map();
for (const name of rows.values()) {
  const key = name.toLowerCase();
  if (!cased.has(key) || /[a-z]/.test(name)) {
    cased.set(key, name);
  }
}
const lines = [...rows]
  .sort(([a], [b]) => a.localeCompare(b))
  .map(([p, n]) => `${p}\t${cased.get(n.toLowerCase())}`);
writeFileSync("crates/parcel-core/oui.tsv", lines.join("\n") + "\n");
console.log(`oui.tsv: ${lines.length} prefixes`);
