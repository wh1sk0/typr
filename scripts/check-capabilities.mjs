import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const capabilityPath = process.argv[2]
  ? resolve(process.argv[2])
  : new URL("../src-tauri/capabilities/default.json", import.meta.url);
const capability = JSON.parse(
  readFileSync(capabilityPath, "utf8"),
);

const requiredWindows = ["main", "hud", "scratchpad", "flowbar", "flownotice"];
const requiredPermissions = [
  "core:default",
  "core:window:allow-hide",
  "core:window:allow-show",
  "core:window:allow-outer-position",
  "core:window:allow-outer-size",
  "core:window:allow-set-position",
  "core:window:allow-current-monitor",
  "core:window:allow-primary-monitor",
  "core:window:allow-monitor-from-point",
  "global-shortcut:allow-register",
  "global-shortcut:allow-unregister",
  "global-shortcut:allow-is-registered",
];

const missingWindows = requiredWindows.filter((windowLabel) => !capability.windows?.includes(windowLabel));
const missingPermissions = requiredPermissions.filter(
  (permission) => !capability.permissions?.includes(permission),
);

if (missingWindows.length || missingPermissions.length) {
  console.error("Typr capability check failed.");
  if (missingWindows.length) {
    console.error(`Missing windows: ${missingWindows.join(", ")}`);
  }
  if (missingPermissions.length) {
    console.error(`Missing permissions: ${missingPermissions.join(", ")}`);
  }
  process.exit(1);
}

console.log("Typr capability check passed.");
