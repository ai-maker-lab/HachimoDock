/**
 * [Input] FirmwareUpdateNavItem.jsx and App.jsx source.
 * [Output] Static coverage for sidebar placement, version-gated Update/Up-to-date
 *          states, bundled OTA command, progress, and no detail-page routing.
 * [Pos] test node in pc/src/shell.
 * [Sync] If this file changes, update `pc/src/shell/.folder.md` and `pc/src/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "FirmwareUpdateNavItem.jsx"), "utf8");
const app = readFileSync(join(here, "..", "App.jsx"), "utf8");
const styles = readFileSync(join(here, "..", "styles.css"), "utf8");
const theme = readFileSync(join(here, "..", "companion-theme.css"), "utf8");

test("firmware module sits directly below API configuration without a page route", () => {
  assert.match(app, /title="其它设置"[\s\S]*?<FirmwareUpdateNavItem usb=\{usb\} wifi=\{wifi\} \/>/);
  assert.doesNotMatch(source, /onOpenWirelessMaintenance|setView\(/);
  assert.doesNotMatch(app, /view === "firmware"|setView\("firmware"\)/);
});

test("firmware module exposes Update only for older devices and Up to date otherwise", () => {
  assert.match(source, /bundledFirmware\?\.firmwareDisposition \|\| "unknown"/);
  assert.doesNotMatch(source, /firmwareUpdateDisposition|parseFirmwareRevision/);
  assert.match(source, /disposition === "update"[\s\S]*"更新"/);
  assert.match(source, /disposition === "latest"[\s\S]*已最新/);
  assert.match(source, /usb_get_bundled_firmware_info/);
  assert.match(source, /updateDeviceFirmware\(target, \{ source: "bundled" \}, confirmedBoardModel\)/);
  assert.match(source, /const progress = useFirmwareProgress\(\)/);
  assert.doesNotMatch(source, /invoke\("(usb|lan)_update_/);
});


test("a validated OTA closes a stale board-choice prompt", () => {
  assert.match(source, /requiresBoardChoice = currentProbe\?\.info === null && !awaitingBoardProbe && !currentCompletion/);
  assert.match(source, /connectionId: result\?\.connectionId/);
});

test("Wi-Fi shares the firmware comparison and suppresses the action when already current", () => {
  assert.match(source, /wifi\.firmwareDisposition \|\| "unknown"/);
  assert.match(source, /wifiUpdate = !usb\.connected && wifi\?\.wirelessOta && !wifiRollback/);
  assert.match(source, /wifiDisposition !== "update" \|\| !wifi\.boardDeviceId/);
  assert.match(source, /wifiDisposition === "latest"[\s\S]*?已最新/);
  assert.match(source, /const target = wifiUpdate \? wifiWriteTarget\(wifi\) : directWriteTarget\(usb\)/);
  assert.match(source, /progress\.label[\s\S]*?progress\.elapsed/);
  assert.doesNotMatch(source, /Wi-Fi 升级/);
});

test("sidebar uses the current native version and handles already-latest as a refresh", () => {
  assert.match(source, /bundledFirmware\?\.currentVersion \|\| firmware/);
  assert.match(source, /if \(firmwareAlreadyLatest\(error\)\) \{[\s\S]*?setProbeRefresh[\s\S]*?tone: "info"[\s\S]*?return;/);
});

test("confirmed rollback hides the OTA action and remains visible after reloading native status", () => {
  assert.match(source, /bundledFirmware\?\.rollbackBlocked/);
  assert.match(source, /!showRollback && \(disposition === "update"/);
  assert.match(source, /!pending && showRollback[\s\S]*?已回退/);
});

test("firmware sidebar item prevents narrow-sidebar overflow and styles font-check status", () => {
  assert.match(source, /<span className="sidebar-firmware-update__latest" role="status">核对字库中<\/span>/);
  assert.doesNotMatch(source, /<span role="status">核对字库中<\/span>/);
  assert.match(styles, /\.sidebar-firmware-update\s*\{[^}]*flex-wrap:\s*wrap;[^}]*min-width:\s*0;[^}]*overflow-x:\s*hidden;/);
  assert.match(styles, /\.sidebar-firmware-update__action\s*\{[^}]*flex:\s*0 1 auto;[^}]*max-width:\s*100%;[^}]*overflow:\s*hidden;[^}]*text-overflow:\s*ellipsis;/);
  assert.match(styles, /\.sidebar-firmware-update__latest\s*\{[^}]*flex:\s*0 1 auto;[^}]*max-width:\s*100%;[^}]*overflow:\s*hidden;[^}]*text-overflow:\s*ellipsis;/);
  assert.match(theme, /\.sidebar-firmware-update \.sidebar-nav-label\s*\{\s*flex:\s*1 0 auto;\s*min-width:\s*0;\s*\}/);
});

test("compact sidebar folds navigation without hiding active firmware progress", () => {
  const tabletRowWrap = styles.lastIndexOf("@media (max-width: 1080px) {\n  .sidebar-nav { display: flex; flex-flow: row wrap;");
  const compact = styles.lastIndexOf("@media (max-width: 700px), (max-width: 850px) and (max-height: 540px)");
  assert.ok(tabletRowWrap >= 0, "expected tablet row-wrap media query in styles.css");
  assert.ok(compact > tabletRowWrap);
  assert.match(styles.slice(compact), /\.sidebar-nav:not\(:has\(\.sidebar-firmware-update \.spin\)\)/);
  assert.match(styles.slice(compact), /\.compact-nav-toggle\s*\{[^}]*display: inline-flex/);
  assert.doesNotMatch(theme, /\.app-sidebar\s*\{[^}]*padding:[^;]*!important/);
  assert.match(theme, /@media \(min-width: 1081px\)\s*\{\s*\.app-sidebar\s*\{\s*padding:\s*23px 13px 14px;/);
});
