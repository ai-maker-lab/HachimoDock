// Display-only interpretation of the desktop feature manifest. Keep path decisions
// aligned with the native client (petui_features.rs) and the PetUI contract cases.
// A compatible path never constitutes permission to run a component.
const routes = {
  device: { name: "设备本地", mode: "offline" },
  "device-wifi": { name: "设备 Wi-Fi", mode: "network", wireless: true },
  "pc-usb": { name: "USB 连接", mode: "pc" },
  "paired-pc-wifi": { name: "配对 Wi-Fi", mode: "pc", wireless: true },
  pc: { name: "电脑", mode: "pc" },
  unknown: { name: "数据来源", mode: "unknown" },
};
const statusText = {
  unknown: "待确认",
  unsupported: "当前设备不支持",
  unconfirmed: "需确认设备能力",
  offline: "设备尚未联网",
  "network-unconfirmed": "需确认网络状态",
  "pc-required": "需要电脑",
  "capabilities-match": "设备能力匹配",
};
const modeText = {offline: "离线运行", network: "设备联网", pc: "需要电脑", unknown: "来源待确认"};

function readTarget(diagnostic, runtime) {
  const connected = diagnostic?.connected !== false && diagnostic?.ok !== false ? diagnostic : null;
  const caps = connected?.capabilities ?? connected?.usbCapabilities ?? connected ?? {};
  const update = caps.firmwareUpdate;
  const board = [update?.hardwareBoardModel, update?.boardModel].find(m => m === "pico" || m === "wifi6");
  const available = Array.isArray(caps.widgetRuntimes) ? caps.widgetRuntimes : null;
  const known = typeof caps.widgetRuntime === "string" || available !== null;
  const compatible = runtime.length > 0 && known
    ? caps.widgetRuntime === runtime || Boolean(available?.includes(runtime)) : undefined;
  return {caps, board, compatible, wifi: connected?.wifiConnected};
}

function pathStatus(route, row, target) {
  if (route.mode === "unknown") return "unknown";
  const onDevice = route.mode !== "pc";
  const needs = onDevice ? row.requires : row.pcRequires;
  const needsRuntime = onDevice || isRecord(needs);
  const {board, caps, wifi, compatible} = target;
  if (route.wireless && board === "pico") return "unsupported";
  if (onDevice && board && Array.isArray(row.deviceBoards) && !row.deviceBoards.includes(board)) return "unsupported";
  if (needsRuntime && compatible === false) return "unsupported";

  let pending = needsRuntime && compatible == null;
  for (const [key, value] of Object.entries(isRecord(needs) ? needs : {})) {
    if (key === "widgetProgram" && Array.isArray(caps.widgetPrograms) && caps.widgetPrograms.includes(value)) continue;
    if (!Object.hasOwn(caps, key)) pending = true;
    else if (caps[key] !== value) return "unsupported";
  }
  if (route.wireless && wifi === false) return "offline";
  if (pending) return "unconfirmed";
  if (!onDevice) return "pc-required";
  if (route.wireless && wifi !== true) return "network-unconfirmed";
  return "capabilities-match";
}

function isRecord(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function evidence(row, runtime) {
  const parts = [];
  if (runtime) parts.push("运行环境 " + runtime);
  if (Array.isArray(row.deviceBoards) && row.deviceBoards.every(value => typeof value === "string")) {
    parts.push("板型 " + row.deviceBoards.join(" / "));
  }
  for (const [name, needs] of [["设备", row.requires], ["电脑", row.pcRequires]]) {
    if (!isRecord(needs)) continue;
    for (const [key, value] of Object.entries(needs)) {
      if (["boolean", "string", "number"].includes(typeof value)) parts.push(name + " " + key + "=" + value);
    }
  }
  return parts.join(" · ");
}

export function featureView(manifest, diagnostic) {
  const runtime = typeof manifest?.runtime === "string" ? manifest.runtime : "";
  const features = manifest?.schemaVersion === 1 && Array.isArray(manifest.features) ? manifest.features : [];
  const target = readTarget(diagnostic, runtime);
  const rows = [];
  const modes = new Set();
  const optional = [];
  for (const row of features) {
    if (typeof row?.id !== "string" || typeof row.label !== "string" || !Array.isArray(row.paths)) continue;
    const paths = {};
    const detail = [];
    for (const key of new Set(row.paths)) {
      const path = typeof key === "string" && Object.hasOwn(routes, key) ? key : "unknown";
      if (Object.hasOwn(paths, path)) continue;
      const route = routes[path];
      const status = pathStatus(route, row, target);
      paths[path] = status;
      detail.push(route.name + "（" + statusText[status] + "）");
      if (row.optional !== true && status !== "unsupported") modes.add(route.mode);
    }
    if (!detail.length) continue;
    if (typeof row.grant === "string" && row.grant) detail.push("授权要求 " + row.grant);
    if (row.optional === true) optional.push(row.label.split("（")[0]);
    rows.push({id: row.id, label: row.label, paths, detail: detail.join(" · "), evidence: evidence(row, runtime)});
  }
  const labels = [...modes].map(mode => modeText[mode]);
  if (!rows.length) labels.push("功能待确认");
  else if (!labels.length && !optional.length) labels.push("当前设备不支持");
  return {rows, modes: modes.size ? [...modes] : ["unknown"], summary: [...labels, ...optional].join(" · ")};
}
