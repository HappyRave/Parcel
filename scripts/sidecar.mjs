// Copies the release parcel-service.exe to where Tauri's `externalBin` expects it
// (src-tauri/binaries/parcel-service-<target triple>.exe); the installer puts it next to Parcel.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";

const host = execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (.+)$/m)?.[1];
if (!host) {
  throw new Error("rustc -vV printed no host triple");
}
mkdirSync("src-tauri/binaries", { recursive: true });
copyFileSync("target/release/parcel-service.exe", `src-tauri/binaries/parcel-service-${host}.exe`);
console.log(`sidecar: parcel-service-${host}.exe`);
