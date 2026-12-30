import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const variants = [
  ["firmware.bin", "esp32_p4_wifi6_system_settings_v1", 1, 199],
  ["firmware-v3.bin", "esp32_p4_wifi6_system_settings_v3", 300, 399],
  ["firmware-pico-v1.bin", "esp32_p4_pico_v1", 1, 199],
  ["firmware-pico-v3.bin", "esp32_p4_pico_v3", 300, 399],
];

function readNullTerminatedUtf8(bytes) {
  const end = bytes.indexOf(0);
  return bytes.subarray(0, end < 0 ? bytes.length : end).toString("utf8").trim();
}

function readFirmwareBuildId(firmware, version) {
  const prefix = Buffer.from(`${version}+`, "utf8");
  const offset = firmware.indexOf(prefix);
  if (offset < 0) return "";
  return readNullTerminatedUtf8(firmware.subarray(offset, offset + 128));
}

function validateImage(directory, firmwareName, profile, expectedMin, expectedMax, profiles, development) {
  const bundledP4Firmware = join(directory, firmwareName);
  if (!existsSync(bundledP4Firmware)) {
    throw new Error(`缺少 PC 内置 P4 固件：${bundledP4Firmware}`);
  }
  const firmware = readFileSync(bundledP4Firmware);
  const descriptorOffset = 24 + 8;
  if (firmware.length < descriptorOffset + 256 || firmware[0] !== 0xe9) {
    throw new Error("PC 内置 P4 固件不是有效的 ESP-IDF application image");
  }
  if (firmware.readUInt16LE(12) !== 18 || firmware.readUInt16LE(15) !== expectedMin
    || firmware.readUInt16LE(17) !== expectedMax) {
    throw new Error(`PC 内置固件 ${firmwareName} 的芯片范围不正确`);
  }
  const magic = firmware.readUInt32LE(descriptorOffset);
  if (magic !== 0xabcd5432) {
    throw new Error("PC 内置 P4 固件缺少有效的 ESP-IDF app descriptor");
  }
  const version = readNullTerminatedUtf8(firmware.subarray(descriptorOffset + 16, descriptorOffset + 48));
  const projectName = readNullTerminatedUtf8(firmware.subarray(descriptorOffset + 48, descriptorOffset + 80));
  const profileBody = profiles.split(/^\[env:/m)
    .find((section) => section.startsWith(`${profile}]`));
  const expectedVersion = profileBody?.match(/^custom_p4_project_version\s*=\s*([\w.-]+)[ \t]*$/m)?.[1];
  if (projectName !== "pet_manager_p4_runtime") {
    throw new Error(`PC 内置固件 projectName 异常：${projectName || "(empty)"}`);
  }
  const board = profile.match(/^esp32_p4_(wifi6|pico)_/)?.[1];
  if (!board || !version.endsWith("-" + board)) {
    throw new Error(`PC 内置固件版本与目标板型不一致：${firmwareName} / ${version}`);
  }
  if (!expectedVersion || version !== expectedVersion) {
    throw new Error(`PC 内置固件版本 ${version || "(empty)"} 与源码版本 ${expectedVersion || "(empty)"} 不一致`);
  }
  const buildId = readFirmwareBuildId(firmware, version);
  const cleanBuildPattern = new RegExp(`^${version.replaceAll(".", "\\.")}\\+[0-9a-f]{12}$`);
  // Explicit development packaging only. Keep the truthful -dirty
  // identity; ordinary/public builds must still use clean release firmware.
  const developmentFirmware = development
    && new RegExp(`^${version.replaceAll(".", "\\.")}\\+[0-9a-f]{12}-dirty$`).test(buildId);
  if (!cleanBuildPattern.test(buildId) && !developmentFirmware) {
    throw new Error(
      `PC 内置固件必须来自干净的 12 位 Git 提交，当前 buildId：${buildId || "(missing)"}`,
    );
  }
  return { file: firmwareName, version, buildId, bytes: firmware.length, sha256: createHash("sha256").update(firmware).digest("hex") };
}

// A fresh public checkout carries its index. A managed checkout may be a
// worktree; its published index is resolved by the same entry used to stage it.
export function defaultFirmwareManifest(repositoryRoot) {
  const directory = dirname(repositoryRoot);
  const managed = process.env.HACHIMI_WORKSPACE_ROOT !== undefined || process.env.HACHIMI_LOCAL_CONFIG !== undefined
    || existsSync(join(directory, "toolchains.local.json"))
    || (basename(directory) === "worktrees" && existsSync(join(dirname(directory), "toolchains.local.json")));
  if (!managed) return join(repositoryRoot, "latest-release.json");
  const script = join(repositoryRoot, "pc/scripts/stage-release-firmware.py");
  const result = spawnSync(process.platform === "win32" ? "python" : "python3", ["-B", script, "--print-manifest"], {
    encoding: "utf8", timeout: 10000,
  });
  if (result.error || result.status !== 0) throw new Error("Cannot resolve managed workspace OTA index: " + script);
  return result.stdout.trim();
}

export function firmwareManifestPath(repositoryRoot, override) {
  if (override) return override;
  const receipt = join(repositoryRoot, "pc/src-tauri/firmware/esp32-p4-manifest.json");
  return existsSync(receipt) ? receipt : defaultFirmwareManifest(repositoryRoot);
}

// Check the bytes that will actually ship against both the target profile and
// the digest receipt from the verified staging operation.
export function validateBundledP4Firmware(repositoryRoot, directory, { manifest, development = false } = {}) {
  const profiles = readFileSync(join(repositoryRoot, "firmware/platformio.ini"), "utf8");
  const path = firmwareManifestPath(repositoryRoot, manifest);
  const parsed = JSON.parse(readFileSync(path, "utf8"));
  const records = Array.isArray(parsed) ? parsed : parsed.firmware;
  if (!Array.isArray(records) || records.length !== variants.length) throw new Error("Expected four OTA manifest records");
  const images = variants.map(([name, profile, min, max]) => {
    const image = validateImage(directory, name, profile, min, max, profiles, development);
    const row = records.find(record => record.file === name);
    if (!row || row.version !== image.version || row.bytes !== image.bytes || row.sha256 !== image.sha256) {
      throw new Error("OTA batch digest or version mismatch: " + name + " (" + path + ")");
    }
    return image;
  });
  // All profiles in one batch have the same R number and build identity.
  if (new Set(images.map(image => image.buildId.replace(/-(wifi6|pico)\+/, "+"))).size !== 1) {
    throw new Error("Mixed firmware build identities in desktop resources");
  }
  return images;
}
