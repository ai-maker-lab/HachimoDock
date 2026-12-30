import { activeComponentTargetKey } from "../lib/active-component-store.js";
import { wifiDeviceControl } from "../lib/wifi-device-control.js";
import { resolveComponentKind } from "./catalog-state.js";

export const EMPTY_DEVICE_INVENTORY = Object.freeze({
  freshness: "idle",
  runtime: "",
  activeWidgetId: "",
  supportsMultiple: true,
  maxInstalled: null,
  items: [],
  warnings: [],
});
const SESSION_DEVICE_INVENTORY_CACHE = new Map();
const SESSION_DEVICE_INVENTORY_REQUESTS = new Map();

function inventoryWarningMessage(value) {
  const warning = String(value || "").trim();
  if (!warning) return "";
  if (warning === "inventory-limit-reached") {
    return "设备组件仓库已达到容量上限，请先移除不再使用的组件。";
  }
  if (warning === "active-package-missing") {
    return "设备记录的当前组件包已经缺失，请重新启用一个组件。";
  }
  if (warning === "manifest-invalid") {
    return "板端有组件包的清单损坏；可移除后从组件库重新添加。";
  }
  if (/^[a-z0-9_-]+(?::[a-z0-9._-]+)?$/i.test(warning)) {
    return `设备报告组件仓库异常（${warning}），请刷新后重试。`;
  }
  return warning;
}

export function normalizeDeviceInventory(payload) {
  if (payload?.freshness === "live" && !Array.isArray(payload.items))
    throw Error("设备未返回有效的组件清单。");
  const items = Array.isArray(payload?.items)
    ? payload.items
      .filter((item) => item && typeof item.id === "string" && item.id)
      .map((item, index) => ({
        id: item.id,
        name: typeof item.name === "string" ? item.name : "",
        kind: (item.kind || item.gameType)
          ? resolveComponentKind(item.kind, item.gameType)
          : "",
        version: typeof item.version === "string" ? item.version : "",
        active: item.active === true || item.id === payload?.activeWidgetId,
        manifestState: item.manifestState || "missing",
        removable: item.removable !== false,
        slot: index + 1,
      }))
    : [];
  if (payload?.freshness === "live" && (items.length !== payload.items.length ||
      new Set(items.map(item => item.id)).size !== items.length))
    throw Error("设备组件清单不完整，或包含重复组件。");
  return {
    freshness: ["live", "stale", "unsupported"].includes(payload?.freshness)
      ? payload.freshness
      : "error",
    runtime: typeof payload?.runtime === "string" ? payload.runtime : "",
    transport: typeof payload?.transport === "string" ? payload.transport : "",
    activeWidgetId: typeof payload?.activeWidgetId === "string"
      ? payload.activeWidgetId
      : items.find((item) => item.active)?.id || "",
    supportsMultiple: payload?.supportsMultiple !== false,
    maxInstalled: Number.isFinite(payload?.maxInstalled) ? payload.maxInstalled : null,
    items,
    warnings: Array.isArray(payload?.warnings)
      ? payload.warnings.map(inventoryWarningMessage).filter(Boolean)
      : [],
  };
}

export function inventoryFailure(error, target) {
  const detail = typeof error === "string" ? error : String(error || "");
  const unsupported = target?.transport === "usb" && (
    /未声明组件清单能力|unknown topic.*widget\/list|widgetInventory.*unsupported|unsupported.*widgetInventory/i.test(detail)
  );
  const unsupportedReason = detail
    ? `${detail} App 因此不会用本机记录代替板端真实清单。`
    : "当前板端固件未声明组件清单能力 widgetInventory；请升级固件并重新连接。";
  return {
    ...EMPTY_DEVICE_INVENTORY,
    freshness: unsupported ? "unsupported" : "error",
    transport: target?.transport || "",
    supportsMultiple: target?.transport !== "usb",
    maxInstalled: target?.transport === "usb" ? 1 : null,
    warnings: [
      unsupported
        ? unsupportedReason
        : /device response timed out for widget\/list\b/i.test(detail)
          ? "读取设备组件清单超时，请点击「刷新组件库」重新核对。无需重新安装组件。"
          : `读取设备组件失败：${detail || "设备没有响应"}`,
    ],
  };
}

export function inventoryTargetKey(target) {
  const identity = activeComponentTargetKey(target);
  if (target?.transport === "usb" && identity && target.connectionId)
    return `${identity}:${target.connectionId}${target.bootId ? ":" + target.bootId : ""}`;
  return target?.transport === "wifi" && identity ? `wifi:${identity}:${target.bootId}${target.association ? ":" + target.association : ""}` : identity;
}

export function readSessionDeviceInventory(target) {
  const targetKey = inventoryTargetKey(target);
  const cached = targetKey ? SESSION_DEVICE_INVENTORY_CACHE.get(targetKey) : null;
  return cached && Date.now() - cached.checkedAt < 15000 ? {...cached, freshness:"stale"} : null;
}

export function writeSessionDeviceInventory(target, inventory) {
  const targetKey = inventoryTargetKey(target);
  if (targetKey && inventory) {
    for (const [key, entry] of SESSION_DEVICE_INVENTORY_CACHE) {
      if (Date.now() - entry.checkedAt >= 15000) SESSION_DEVICE_INVENTORY_CACHE.delete(key);
    }
    SESSION_DEVICE_INVENTORY_CACHE.set(targetKey, {...inventory,checkedAt:Date.now()});
  }
  return inventory;
}

export function requestSessionDeviceInventory(target, invoke) {
  const targetKey = inventoryTargetKey(target);
  if (!targetKey) return Promise.resolve(EMPTY_DEVICE_INVENTORY);
  const existingRequest = SESSION_DEVICE_INVENTORY_REQUESTS.get(targetKey);
  if (existingRequest) return existingRequest;

  const request = (target.transport === "wifi"
    ? wifiDeviceControl(invoke, target, "readComponents").then((reply) => {
        if (reply.complete !== true || reply.recoveryBlocked) {
          throw new Error("设备组件清单不可用，请等待设备恢复。");
        }
        return { ...reply, transport: "wifi", freshness: "live" };
      })
    : invoke("list_device_widgets", {
    input: {
      transport: target.transport,
      boardDeviceId: target.boardDeviceId || "",
      sshHost: target.sshHost || "",
    },
  })).then((result) => {
    const inventory={...normalizeDeviceInventory(result), scope:targetKey};
    return SESSION_DEVICE_INVENTORY_REQUESTS.get(targetKey) === request
      ? writeSessionDeviceInventory(target, inventory) : EMPTY_DEVICE_INVENTORY;
  }).catch((error) => {
    const inventory={...inventoryFailure(error,target),scope:targetKey};
    return SESSION_DEVICE_INVENTORY_REQUESTS.get(targetKey) === request
      ? writeSessionDeviceInventory(target, inventory) : EMPTY_DEVICE_INVENTORY;
  }).finally(() => {
    if (SESSION_DEVICE_INVENTORY_REQUESTS.get(targetKey) === request) {
      SESSION_DEVICE_INVENTORY_REQUESTS.delete(targetKey);
    }
  });
  SESSION_DEVICE_INVENTORY_REQUESTS.set(targetKey, request);
  return request;
}

export function invalidateSessionDeviceInventory(scope, { evict = false } = {}) {
  if (evict) SESSION_DEVICE_INVENTORY_CACHE.delete(scope);
  SESSION_DEVICE_INVENTORY_REQUESTS.delete(scope);
}
