/**
 * [Input] FirmwareUpdateModal.jsx and shared styles source.
 * [Output] Static coverage for native .bin selection, ACK-gated Tauri update,
 *          progress stages, reboot result, and stable modal geometry.
 * [Pos] test node in pc/src/dashboard
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "FirmwareUpdateModal.jsx"), "utf8");
const progress = readFileSync(join(here, "..", "lib", "firmware-progress.js"), "utf8");
const styles = readFileSync(join(here, "..", "styles.css"), "utf8");

test("firmware modal selects only ESP32-P4 .bin images", () => {
  assert.match(source, /openDialog/);
  assert.match(source, /extensions:\s*\["bin"\]/);
  assert.match(source, /ESP32-P4 firmware/);
});

test("firmware modal invokes the ACK-gated backend and listens for progress", () => {
  assert.match(source, /updateDeviceFirmware\(target, \{ source: "file", path: firmwarePath \}/);
  assert.match(source, /wifiWriteTarget\(\{ boardDeviceId: expectedBoardDeviceId, bootId: expectedWifiBootId \}\)[\s\S]*?: directWriteTarget\(usb\)/);
  assert.match(source, /useFirmwareProgress\(Boolean\(pending\)\)/);
  assert.match(source, /progress\.detail[\s\S]*?progress\.elapsed/);
});

test("firmware modal exposes only backend-validated version, partition and image state", () => {
  assert.match(source, /result\.version/);
  assert.match(source, /result\.targetPartition/);
  assert.match(source, /result\.imageState/);
  assert.match(source, /设备已重连/);
  assert.match(source, /确认有效/);
});

test("firmware modal asks for an explicit board choice instead of guessing", () => {
  assert.match(source, /firmware_board_selection_required/);
  assert.match(source, /setBoardChoiceRequired\(true\)/);
  assert.match(source, /updateDeviceFirmware\(target, .*boardModel \|\| undefined\)/);
  assert.match(source, /\["wifi6", "WiFi6"\], \["pico", "Pico"\]/);
  // No default board: the start button stays disabled until the user picks one.
  assert.match(source, /\[confirmedBoardModel, setConfirmedBoardModel\] = useState\(""\)/);
  assert.match(source, /boardChoicePending = !wireless && boardChoiceRequired && !confirmedBoardModel/);
  assert.match(source, /disabled=\{[^}]*boardChoicePending\}/);
});

test("firmware modal shows friendly update errors instead of raw codes", () => {
  assert.match(source, /import \{ firmwareUpdateFailureMessage \} from "..\/lib\/firmware-update-error.js"/);
  assert.match(source, /setError\(firmwareUpdateFailureMessage\(raw, \{ wireless \}\)\)/);
});

test("firmware modal describes integrity validation without claiming a signature", () => {
  assert.match(progress, /镜像完整性/);
  assert.doesNotMatch(source + progress, /签名/);
});

test("firmware modal has bounded responsive dimensions and stable progress geometry", () => {
  assert.match(styles, /\.firmware-update-modal\s*\{[\s\S]*width:\s*min\(540px/);
  assert.match(styles, /\.firmware-update-modal__progress-meta\s*\{[\s\S]*grid-template-columns:/);
  assert.match(styles, /\.firmware-update-modal__progress-track\s*\{[\s\S]*height:\s*6px/);
});
