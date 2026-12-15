

import React, { useCallback, useEffect, useMemo, useRef, useState, lazy, Suspense } from "react";
import {
  Clipboard,
  Gamepad2,
  LayoutGrid,
  Plus,
  RefreshCw,
  Sparkles,
  Trash2,
  Unplug,
  Wrench,
  X,
} from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { open as openPackageFile } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { watch } from "@tauri-apps/plugin-fs";
import { centerTitleForSync } from "./lib/component-center-text.js";
import { useExitProtection } from "./lib/exit-protection.js";
import {canRepairThumbnail,syncAudioPreflight,deviceDeletePolicy,componentTransferError,componentCommitOutcomeUnknown,verifyWifiInstall} from './component-center/component-transfer-policy.js';
import { componentFeatures, featureTarget } from "./component-center/component-features.js";
import { BUILTIN_COMPONENT_CENTER } from "./fixtures";
import {
  activeComponentTargetKey,
  readConfiguredComponentSshHost,
  removeActiveComponentForTarget,
  writeActiveComponentForTarget,
} from "./lib/active-component-store.js";
import { wifiDeviceControl, wifiDeviceControlReady } from "./lib/wifi-device-control.js";
import PageShell from "./shell/PageShell.jsx";
import DisclosurePanel from "./shell/DisclosurePanel.jsx";
import PageOnboardingModal, {
  usePageOnboarding,
} from "./shell/PageOnboardingModal.jsx";
import { useToast } from "./shell/ToastStack.jsx";
import { useDeviceContext } from "./shell/DeviceContext.jsx";
import { ONBOARDING_PAGE_IDS } from "./lib/onboarding-state.js";
import CandidateCard, { resolveComponentKind } from "./component-center/CandidateCard.jsx";
import {ProgramBackgroundProvider} from './component-center/ProgramBackground.jsx';
import CommunityCenter from "./component-center/CommunityCenter.jsx";
import RemovedComponents from './component-center/RemovedComponents.jsx';
import WorkflowConfirm from './component-center/WorkflowConfirm.jsx';
import {useDialogFocus} from './component-center/use-dialog-focus.js';
import './component-center/center-workflow.css';
import {devicePackageState, readCenterPreference, saveCenterPreference} from './component-center/catalog-state.js';
import { isRoutedWidgetBinding } from "./component-center/binding-labels.js";
import { componentInstallBlockedReason, isComponentVisible, legacyAudioInstallBlockedReason, mergeComponentCatalog, sortComponentsByCreatedAt } from "./component-center/library-order.js";
import {
  COMPONENT_CONTROL_OPTIONS,
  componentInputEventSlots,
  componentControlOptionAllowed,
  defaultControlLabelForBinding,
  globalExitControlLabel,
  optionForControlLabel,
  resolveGlobalExitEvents,
  resolveGlobalButtonEvents,
} from "./component-center/button-config.js";

const ComponentPreviewModal = lazy(() => import("./component-center/ComponentPreviewModal.jsx"));

const COMPONENT_BUTTON_OVERRIDES_STORAGE_KEY = "pet-manager:component-button-overrides:v1";
// Formal-library source revisions that have been promoted into the builtin
// catalog. Hide only the exact promoted revision; later user revisions keep
// their normal newest-first position ahead of builtins.
const PROMOTED_BUILTIN_SOURCE_HASHES = new Set([
  "75b1737728db27be",
  "b7cd756fc47c42b3",
  "e445d1af162d2470",
  "e725dd72d4a5bea1",
  "b8d4bb1230e6f3d7",
  "a5a7f34add2ee500", // hope-train
  "d8d67f1550a87bd4", // answer-book
  "16c242ad4c1f982d", // decision-capsule
  "0daae397c998dc36", // hope-train
  "6ce3b73405401ebf", // answer-book
  "6df79041411d8a9f", // decision-capsule
]);
// View remounts reuse the last successful snapshot; refresh never clears cards.
let lastLibrarySnapshot = null;
const EMPTY_DEVICE_INVENTORY = Object.freeze({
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

const CONTROL_HELP = Object.fromEntries(
  COMPONENT_CONTROL_OPTIONS.map((option) => [option.label, option.help]),
);

function localInstallBlockedReason(component) {
  if (component?.valid !== false) return legacyAudioInstallBlockedReason(component);
  const errors = Array.isArray(component.validationErrors)
    ? component.validationErrors.filter(Boolean)
    : [];
  return `正式本地组件校验失败：${errors.join("；") || "组件包结构或运行时声明无效"}`;
}


function loadComponentButtonOverrides() {
  if (typeof window === "undefined" || !window.localStorage) return {};
  try {
    const parsed = JSON.parse(
      window.localStorage.getItem(COMPONENT_BUTTON_OVERRIDES_STORAGE_KEY) || "{}",
    );
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    return Object.fromEntries(
      Object.entries(parsed).filter(
        ([key, value]) => (
          typeof key === "string"
          && typeof value === "string"
          && Boolean(optionForControlLabel(value))
        ),
      ),
    );
  } catch {
    return {};
  }
}

function buildLibraryGoal(component) {
  const description = typeof component.description === "string" ? component.description.trim() : "";
  return description || "自定义组件 · 可预览后添加到负一屏。";
}

function normalizeLocalPath(value) {
  return String(value || "").replaceAll("\\", "/");
}

function componentSourceKey(component) {
  const libraryPath = component?.libraryPath || (component?.isLocal ? component?.path : "");
  if (component?.isLocal || libraryPath) {
    return `library:${normalizeLocalPath(libraryPath)}`;
  }
  if (component?.isDraft || component?.draftPath) {
    return `draft:${normalizeLocalPath(component.draftPath || component.path)}`;
  }
  return component?.id ? `builtin:${component.id}` : "";
}

function activeRecordSourceKey(record) {
  if (record?.source?.type === "library" && record.source.path) {
    return `library:${normalizeLocalPath(record.source.path)}`;
  }
  if (record?.source?.type === "draft" && record.source.path) {
    return `draft:${normalizeLocalPath(record.source.path)}`;
  }
  return record?.id ? `builtin:${record.id}` : "";
}

function bindingKey(component, action) {
  return `${componentSourceKey(component)}:${action}`;
}

function componentTargetLabel(target) {
  if (target?.transport === "usb") {
    return `USB · ${target.boardDeviceId || "未识别设备"}`;
  }
  if (target?.transport === "wifi") return `Wi-Fi · ${target.boardDeviceId}`;
  if (target?.transport === "ssh") {
    return `SSH · ${target.sshHost || "未设置主机"}`;
  }
  return "未确认设备";
}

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

function normalizeDeviceInventory(payload) {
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

function inventoryFailure(error, target) {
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
        : `读取设备组件失败：${detail || "设备没有响应"}`,
    ],
  };
}

const USB_HANDSHAKE_PENDING_ERROR = "USB 设备尚未完成身份握手，无法安全记录组件目标。";

function inventoryTargetKey(target) {
  const identity = activeComponentTargetKey(target);
  if (target?.transport === "usb" && identity && target.connectionId)
    return `${identity}:${target.connectionId}`;
  return target?.transport === "wifi" && identity ? `wifi:${identity}:${target.bootId}${target.association ? ":" + target.association : ""}` : identity;
}

function readSessionDeviceInventory(target) {
  const targetKey = inventoryTargetKey(target);
  const cached = targetKey ? SESSION_DEVICE_INVENTORY_CACHE.get(targetKey) : null;
  return cached && Date.now() - cached.checkedAt < 15000 ? cached : null;
}

function writeSessionDeviceInventory(target, inventory) {
  const targetKey = inventoryTargetKey(target);
  if (targetKey && inventory) {
    for (const [key, entry] of SESSION_DEVICE_INVENTORY_CACHE) {
      if (Date.now() - entry.checkedAt >= 15000) SESSION_DEVICE_INVENTORY_CACHE.delete(key);
    }
    SESSION_DEVICE_INVENTORY_CACHE.set(targetKey, {...inventory,checkedAt:Date.now()});
  }
  return inventory;
}

function requestSessionDeviceInventory(target) {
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
    return SESSION_DEVICE_INVENTORY_REQUESTS.get(targetKey)===request?writeSessionDeviceInventory(target,inventory):inventory;
  }).catch((error) => {
    console.warn("[ComponentCenter] list_device_widgets failed", error);
    const inventory={...inventoryFailure(error,target),scope:targetKey};
    return SESSION_DEVICE_INVENTORY_REQUESTS.get(targetKey)===request?writeSessionDeviceInventory(target,inventory):inventory;
  }).finally(() => {
    if (SESSION_DEVICE_INVENTORY_REQUESTS.get(targetKey) === request) {
      SESSION_DEVICE_INVENTORY_REQUESTS.delete(targetKey);
    }
  });
  SESSION_DEVICE_INVENTORY_REQUESTS.set(targetKey, request);
  return request;
}

function buildUnknownInventoryComponent(item) {
  const name = item?.name || item?.id || "未知组件";
  return {
    id: item?.id || "unknown-widget",
    name,
    isDeviceOnly: true,
    kind: item?.kind || "tool",
    goal: "这个组件来自设备，当前本机组件库没有对应安装源。",
    defaultBindings: [],
    dashboard: {
      title: name,
      eyebrow: "BOARD PACKAGE",
      headline: item?.active ? "运行中" : "已安装",
      metricLabel: "版本",
      metricValue: item?.version || "READY",
      note: "DEVICE ONLY",
      footer: "可从设备安全移除",
      visualStyle: "pixel",
      visualPalette: item?.active ? "mint" : "arcade",
      visualLayout: "scoreboard",
      visualSprite: item?.active ? "star" : "bolt",
    },
  };
}

function componentActionErrorMessage(error) {
  const detail = typeof error === "string" ? error : String(error || "");
  if (/phase=unknown|widgetDelete|unsupported|固件/i.test(detail)) {
    return "当前设备固件不支持可靠的组件删除。请升级固件、重启 Pet Manager 并重新连接；本机状态尚未清除。";
  }
  if (/未收到板端组件 OTA 确认|widget.*ack.*timed out|timed out|timeout/i.test(detail)) {
    return "设备未确认删除。本机组件未清除。请关闭弹窗，刷新组件库核对设备状态。";
  }
  return detail || "设备操作失败";
}

function pathContainsComponentId(value, componentId) {
  const id = String(componentId || "").trim();
  if (!id) return false;
  return normalizeLocalPath(value)
    .split("/")
    .some((segment) => segment === id || segment === `${id}.clawpkg` || segment === `${id}.zip`);
}

function matchesLibraryPath(component, clawpkgPath) {
  if (!component || !clawpkgPath) return false;
  return normalizeLocalPath(component.path) === normalizeLocalPath(clawpkgPath)
    || pathContainsComponentId(clawpkgPath, component.id);
}

export default function ComponentCenter({ active = true, onOpenWirelessMaintenance }) {
  const { push } = useToast();
  const onboarding = usePageOnboarding(ONBOARDING_PAGE_IDS.COMPONENT_CENTER);
  const {
    usb,
    wifi,
    currentComponent: deviceCurrentComponent,
  } = useDeviceContext();
  const capabilityTarget = useMemo(()=>featureTarget(usb,wifi),[usb,wifi]);
  const configuredSshHost = readConfiguredComponentSshHost();
  const wifiUsbActive = !usb.connected && wifi?.usbActive === true;
  const wirelessInventoryReady = wifiDeviceControlReady(wifi) && wifi?.wifiConnected === true && wifi?.componentDelivery === true;
  const wifiBoardDeviceId = wifi?.boardDeviceId;
  const wifiBootId = wifi?.bootId;
  const association = wifi?.componentTarget?.association;
  const liveInventoryTarget = useMemo(() => {
    const boardDeviceId = String(usb.boardDeviceId || "").trim();
    if (usb.connected && boardDeviceId) {
      return { transport: "usb", boardDeviceId, connectionId: usb.connectionId };
    }
    if (wifiUsbActive) return null;
    if (!usb.connected && wirelessInventoryReady && wifiBoardDeviceId && wifiBootId) {
      return { transport: "wifi", boardDeviceId: wifiBoardDeviceId, bootId: wifiBootId, association,
        controlTrusted: true, panelControl: true };
    }
    return configuredSshHost
      ? { transport: "ssh", sshHost: configuredSshHost }
      : null;
  }, [configuredSshHost, usb.boardDeviceId, usb.connectionId, usb.connected, wifiUsbActive, wirelessInventoryReady, wifiBoardDeviceId, wifiBootId, association]);
  const deviceConnected = Boolean(liveInventoryTarget);
  const readsGlobalButtons = liveInventoryTarget?.transport === "wifi"
    || (liveInventoryTarget?.transport === "usb" && usb.runtime === "esp-p4");

  const [createDrawerOpen, setCreateDrawerOpen] = useState(false);
  const [trashOpen,setTrashOpen]=useState(false);
  const [downgradeComponent,setDowngradeComponent]=useState(null);
  const [previewComponent, setPreviewComponent] = useState(null);
  const [activeComponentRecord, setActiveComponentRecord] = useState(deviceCurrentComponent);
  const [bindingOverrides, setBindingOverrides] = useState(loadComponentButtonOverrides);
  const [savedBindingOverrides, setSavedBindingOverrides] = useState(loadComponentButtonOverrides);
  const syncInFlight = useRef(false);
  const transferInFlight = useRef(false);
  const installEpoch=useRef(0);
  useEffect(()=>()=>{installEpoch.current++;},[]);
  const targetRef = useRef(liveInventoryTarget);
  targetRef.current = liveInventoryTarget;
  const [reviewingInstall, setReviewingInstall] = useState(false);
  useEffect(() => {
    if (downgradeComponent && downgradeComponent.scope !== inventoryTargetKey(liveInventoryTarget)) {
      setDowngradeComponent(null);
      push({tone:"warning",title:"目标设备或连接已变化，请重新确认同步。"});
    }
  }, [downgradeComponent, liveInventoryTarget, push]);
  const [authoring, setAuthoring] = useState({ phase: "preparing" });
  const [projectBuilding, setProjectBuilding] = useState(false);
  useEffect(() => {
    if (!active) return undefined;
    let cancelled = false;
    setAuthoring({ phase: "preparing" });
    invoke("prepare_petui_authoring").then((result) => {
      if (!cancelled) setAuthoring({ ...result, phase: "ready" });
    }).catch((error) => {
      if (!cancelled) setAuthoring({ phase: "error", error: String(error) });
    });
    return () => { cancelled = true; };
  }, [active, createDrawerOpen]);
  const [localComponents, setLocalComponents] = useState(()=>lastLibrarySnapshot?.components||[]);
  const [componentLibraryPath, setComponentLibraryPath] = useState(()=>lastLibrarySnapshot?.libraryPath||"");
  const [libraryReady,setLibraryReady] = useState(()=>lastLibrarySnapshot!==null);
  const [componentLibraryLoading, setComponentLibraryLoading] = useState(false);
  const [componentLibraryError, setComponentLibraryError] = useState("");
  const [pendingComponentAction, setPendingComponentAction] = useState(null);
  const [componentActionPending, setComponentActionPending] = useState(false);
  const [componentActionError, setComponentActionError] = useState("");
  const [clearDeviceSave,setClearDeviceSave]=useState(false);
  const [clearSaveConfirmationMode,setClearSaveConfirmationMode]=useState(null);
  const [audioSyncPending,setAudioSyncPending]=useState(null);
  useEffect(()=>{setClearDeviceSave(false);},[pendingComponentAction]);
  const [deviceInventory, setDeviceInventory] = useState(
    () => readSessionDeviceInventory(liveInventoryTarget) || EMPTY_DEVICE_INVENTORY,
  );
  const [inventoryLoading, setInventoryLoading] = useState(false);
  const [libraryKind, setLibraryKind] = useState(()=>readCenterPreference('kind','all'));
  const [libraryQuery,setLibraryQuery] = useState(()=>readCenterPreference('query',''));
  const [libraryStatus,setLibraryStatus] = useState(()=>readCenterPreference('status','all'));
  const [centerTab,setCenterTab] = useState('local');
  useEffect(()=>{saveCenterPreference('kind',libraryKind);saveCenterPreference('query',libraryQuery);saveCenterPreference('status',libraryStatus);},[libraryKind,libraryQuery,libraryStatus]);
  function openComponent(component) {
    if (!isComponentVisible(component)) return;
    const unavailable = legacyAudioInstallBlockedReason(component);
    if (unavailable) {
      push({ tone: "warning", title: component.name, message: unavailable });
      return;
    }
    setBindingOverrides(savedBindingOverrides);
    setPreviewComponent(component);
  }
  function closeComponent() {setBindingOverrides(savedBindingOverrides);setPreviewComponent(null);}
  const [globalExitBinding, setGlobalExitBinding] = useState({
    boardDeviceId: "",
    events: [],
    status: "idle",
  });
  const globalExitEvents = globalExitBinding.events;
  const globalRealtimeEvents = globalExitBinding.realtimeEvents ?? [];
  const reservedEvents = [...globalExitEvents, ...globalRealtimeEvents];
  const previewComponentId = previewComponent?.id;
  const libraryRefreshRequestRef = useRef(0);
  const libraryReadsPending = useRef(0);
  const inventoryRefreshRequestRef = useRef(0);
  const componentActionDialogRef = useRef(null);
  const componentActionCancelRef = useRef(null);
  const componentActionReturnFocusRef = useRef(null);
  /* USB OTA install flow modal: idle | checking-usb | waiting-usb | installing | success | error */
  const [repairingThumb, setRepairingThumb] = useState(false);
  const [otaPhase, setOtaPhase] = useState("idle");
  useExitProtection(otaPhase === "installing" || projectBuilding || componentActionPending ? "组件安装或更新尚未完成" : "");
  const [otaProgress, setOtaProgress] = useState(null);
  const [communityRefreshKey, setCommunityRefreshKey] = useState(0);
  useEffect(() => {
    let unlisten, disposed=false;
    listen("component-install-progress",({payload})=>setOtaProgress(payload)).then((off)=>{if(disposed)off();else unlisten=off;}).catch(()=>{});
    return ()=>{disposed=true;unlisten?.();};
  },[]);
  const [otaPendingPath, setOtaPendingPath] = useState(null);
  const [otaPendingOptions, setOtaPendingOptions] = useState({});
  const otaPendingOptionsRef = useRef(otaPendingOptions);
  const localComponentsRef = useRef([]);
  const performOtaInstallRef = useRef(null);
  const [otaTargetName, setOtaTargetName] = useState("");
  const [otaError, setOtaError] = useState(null);
  const [otaResult, setOtaResult] = useState(null);

  useEffect(() => {
    setActiveComponentRecord(deviceCurrentComponent);
  }, [deviceCurrentComponent]);

  useEffect(() => {
    if (!readsGlobalButtons || !active) {
      setGlobalExitBinding({ boardDeviceId: "", events: [], status: "idle" });
      return undefined;
    }
    const target = liveInventoryTarget;
    const { boardDeviceId } = target;
    const scope = inventoryTargetKey(target);
    let cancelled = false;
    setGlobalExitBinding({ boardDeviceId, scope, events: [], status: "loading" });
    const pending = target.transport === "wifi"
      ? wifiDeviceControl(invoke, target, "readInput")
      : invoke("usb_get_button_config", { expectedBoardDeviceId: boardDeviceId });
    pending
      .then((response) => {
        if (!cancelled) {
          setGlobalExitBinding({
            boardDeviceId,
            scope,
            events: resolveGlobalExitEvents(response),
            realtimeEvents: resolveGlobalButtonEvents(response, "realtime_chat"),
            status: "ready",
          });
        }
      })
      .catch((error) => {
        console.warn("[ComponentCenter] global exit binding query failed", error);
        if (!cancelled) setGlobalExitBinding({ boardDeviceId, scope, events: [], status: "error" });
      });
    return () => {
      cancelled = true;
    };
  }, [active, liveInventoryTarget, readsGlobalButtons, previewComponentId]);

  const refreshComponentLibrary = useCallback(async () => {
    const requestId = libraryRefreshRequestRef.current + 1;
    libraryRefreshRequestRef.current = requestId;
    setComponentLibraryLoading(true);
    libraryReadsPending.current++;
    try {
      const snapshot = await invoke("list_component_library");
      if (requestId === libraryRefreshRequestRef.current) {
        lastLibrarySnapshot={components:Array.isArray(snapshot?.components)?snapshot.components:[],libraryPath:String(snapshot?.libraryPath||"")};
        setLocalComponents(Array.isArray(snapshot?.components) ? snapshot.components : []);
        setComponentLibraryPath(String(snapshot?.libraryPath || ""));
        setComponentLibraryError((snapshot?.warnings || []).join("；"));
      }
    } catch (err) {
      console.warn("[ComponentCenter] list_component_library failed", err);
      if(requestId===libraryRefreshRequestRef.current)setComponentLibraryError(String(err));
    } finally {
      libraryReadsPending.current--;
      if (requestId === libraryRefreshRequestRef.current) {setComponentLibraryLoading(false);setLibraryReady(true);}
    }
  }, []);

  /* Load immediately and keep a low-frequency fallback for platforms where
     native file notifications are unavailable or temporarily interrupted. */
  useEffect(() => {
    if (!active) return;
    refreshComponentLibrary();
    const interval = setInterval(()=>{if(!libraryReadsPending.current && document.visibilityState!=='hidden')refreshComponentLibrary();}, 30000);
    return () => clearInterval(interval);
  }, [active, refreshComponentLibrary]);

  useEffect(() => {
    if (!active || !componentLibraryPath) return undefined;
    let disposed = false;
    let stopWatching = null;
    let refreshTimer = null;
    watch(
      componentLibraryPath,
      () => {
        if (disposed) return;
        window.clearTimeout(refreshTimer);
        refreshTimer = window.setTimeout(refreshComponentLibrary, 250);
      },
      { recursive: true },
    ).then((unwatch) => {
      if (disposed) unwatch();
      else stopWatching = unwatch;
    }).catch((error) => {
      console.warn("[ComponentCenter] component library watch unavailable", error);
    });
    return () => {
      disposed = true;
      window.clearTimeout(refreshTimer);
      stopWatching?.();
    };
  }, [active, componentLibraryPath, refreshComponentLibrary]);

  const refreshDeviceInventory = useCallback(async ({
    silent = false,
    announce = false,
  } = {}) => {
    const requestId = inventoryRefreshRequestRef.current + 1;
    inventoryRefreshRequestRef.current = requestId;
    const target = liveInventoryTarget;
    if (!target) {
      setDeviceInventory(EMPTY_DEVICE_INVENTORY);
      setInventoryLoading(false);
      if (announce) {
        push({
          tone: "warning",
          title: "尚未连接目标设备",
          message: "请连接 USB 或已授权的在线 Wi-Fi 设备，再同步组件。",
        });
      }
      return EMPTY_DEVICE_INVENTORY;
    }
    if (!silent) setInventoryLoading(true);
    try {
      const nextInventory = await requestSessionDeviceInventory(target);
      if (requestId !== inventoryRefreshRequestRef.current) return null;
      setDeviceInventory(nextInventory);
      if (announce) {
        push({
          tone: nextInventory.freshness === "live"
            ? "success"
            : nextInventory.freshness === "unsupported"
              ? "warning"
              : "error",
          title: nextInventory.freshness === "live"
            ? `已同步 ${nextInventory.items.length} 个板端组件`
            : nextInventory.freshness === "unsupported"
              ? "板端固件缺少清单能力"
              : "同步板端组件失败",
          message: nextInventory.freshness === "live"
            ? nextInventory.activeWidgetId
              ? `当前启用：${nextInventory.activeWidgetId}`
              : "板端当前没有启用组件。"
            : nextInventory.warnings[0],
        });
      }
      return nextInventory;
    } finally {
      if (requestId === inventoryRefreshRequestRef.current) setInventoryLoading(false);
    }
  }, [liveInventoryTarget, push]);

  useEffect(() => {
    if (!active) return;
    const cachedInventory = readSessionDeviceInventory(liveInventoryTarget);
    if (cachedInventory) {
      inventoryRefreshRequestRef.current += 1;
      setDeviceInventory({...cachedInventory,freshness:'stale'});
    } else {
      setDeviceInventory(EMPTY_DEVICE_INVENTORY);
    }
    refreshDeviceInventory();
    return ()=>{
      inventoryRefreshRequestRef.current+=1;
      SESSION_DEVICE_INVENTORY_REQUESTS.delete(inventoryTargetKey(liveInventoryTarget));
    };
  }, [active, liveInventoryTarget, refreshDeviceInventory]);

  useEffect(()=>{
    if(!active || !liveInventoryTarget)return;
    const timer=setInterval(()=>{if(!syncInFlight.current&&document.visibilityState!=='hidden')refreshDeviceInventory({silent:true});},15000);
    return()=>clearInterval(timer);
  },[active,liveInventoryTarget,refreshDeviceInventory]);

  useEffect(() => {
    if (typeof window === "undefined" || !window.localStorage) return;
    try {
      window.localStorage.setItem(
        COMPONENT_BUTTON_OVERRIDES_STORAGE_KEY,
        JSON.stringify(savedBindingOverrides),
      );
    } catch (err) {
      console.warn("[ComponentCenter] failed to persist component button overrides", err);
    }
  }, [savedBindingOverrides]);

  /** Build the shared preview/install shape from a formally published entry. */
  function buildLibraryComponent(entry) {
    return {
      id: entry.id,
      version: entry.version || "",
      name: entry.name || entry.id,
      goal: buildLibraryGoal(entry),
      dashboard: entry.dashboard || {},
      coverDataUrl: entry.coverDataUrl || null,
      wasmPreview: entry.wasmPreview || null,
      gameType: entry.gameType || "",
      runtimeEngine: entry.runtimeEngine || "",
      featureManifest: entry.featureManifest,
      dataSource: entry.dataSource || "",
      mediaSource: entry.mediaSource || "",
      syncRequirements: entry.syncRequirements || null,
      pcExtension: entry.pcExtension || null,
      mediaSurface: entry.mediaSurface || null,
      appRuntime: entry.appRuntime || null,
      inputPolicy: entry.inputPolicy || null,
      pcApplication: entry.pcApplication || null,
      wasmConfig: entry.wasmConfig || null,
      author: entry.author || "",
      instrumentSource: entry.instrumentSource || "",
      sceneEngine: entry.sceneEngine || "",
      gamePreset: entry.gamePreset || "",
      scene: entry.scene || null,
      sceneSprites: Array.isArray(entry.sceneSprites) ? entry.sceneSprites : [],
      kind: resolveComponentKind(entry.kind, entry.gameType),
      defaultBindings: Array.isArray(entry.buttons) ? entry.buttons.filter(isRoutedWidgetBinding) : [],
      screens: [{ name: "负一屏", purpose: "正式本地组件自带独立按钮功能绑定", regions: [] }],
      status: "library",
      path: entry.path,
      libraryPath: entry.path,
      versionHash: entry.versionHash || "",
      isBundledCopy: entry.isBundledCopy===true,
      isLocal: true,
      createdAtMs: entry.createdAtMs || entry.mtimeMs || 0,
      valid: entry.valid !== false,
      validationErrors: Array.isArray(entry.validationErrors)
        ? entry.validationErrors
        : [],
    };
  }

  /** Resolve the exact installed source. A generated local component may intentionally
   *  share its manifest id with a builtin, so id alone is not enough. */
  const currentFullComponent = useMemo(() => {
    const record = isComponentVisible(activeComponentRecord) ? activeComponentRecord : null;
    const id = record?.id;
    if (!id) return null;
    if (record?.source?.type === "library" && record.source.path) {
      const exactComponent = localComponents.find(
        (component) => normalizeLocalPath(component.path) === normalizeLocalPath(record.source.path),
      );
      if (exactComponent) return buildLibraryComponent(exactComponent);
      // Keep the installed component's exact source identity even if its local
      // files were removed outside Component Center. Falling through to a
      // builtin with the same id would mislabel the hero and block a safe,
      // target-bound device removal.
      return {
        ...record,
        path: record.source.path,
        libraryPath: record.source.path,
        isLocal: true,
      };
    }
    if (record?.source?.type === "draft") {
      const migrated = localComponents.find((component) => component.id === id);
      if (migrated) return buildLibraryComponent(migrated);
    }
    const builtin = BUILTIN_COMPONENT_CENTER.components.find((c) => c.id === id);
    if (builtin) return builtin;
    const local = localComponents.find((component) => component.id === id);
    if (local) return buildLibraryComponent(local);
    // External / unknown: return minimal shape so hero can still render name
    return record;
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeComponentRecord, localComponents]);
  const activeTargetVerified = activeComponentRecord?.targetVerified === true;
  const enabledComponentSourceKey = activeTargetVerified
    ? activeRecordSourceKey(activeComponentRecord)
    : "";

  /** Recently installed user packages stay first; remaining builtins use the
   *  curated default order, without losing custom revisions or source choices. */
  const catalogItems = useMemo(() => {
    const builtins = BUILTIN_COMPONENT_CENTER.components.map((item) => ({
      ...item,
      kind: resolveComponentKind(item.kind, item.gameType),
      isLocal: false,
    }));
    const publishedItems = sortComponentsByCreatedAt(
      localComponents
        .filter((entry) => !PROMOTED_BUILTIN_SOURCE_HASHES.has(entry.versionHash))
        .map((entry) => buildLibraryComponent(entry)),
    );
    return mergeComponentCatalog(publishedItems, builtins);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [localComponents]);

  /** Packages reported by the board but absent from this PC are folded into the
   *  same grid. They remain removable, but cannot be installed or edited locally. */
  const libraryItems = useMemo(() => {
    if (deviceInventory.freshness !== "live") return catalogItems;
    const catalogIds = new Set(catalogItems.map((item) => item.id));
    const deviceOnlyItems = deviceInventory.items
      .filter((item) => isComponentVisible(item) && !catalogIds.has(item.id))
      .map((item) => buildUnknownInventoryComponent(item));
    return [...catalogItems, ...deviceOnlyItems];
  }, [catalogItems, deviceInventory.freshness, deviceInventory.items]);

  /* A successful live inventory is the device truth. Reconcile the small
     target-scoped local record so the library marker follows
     what the board actually reports, while preserving an exact local source
     when the active id has not changed. */
  useEffect(() => {
    if (deviceInventory.freshness !== "live" || !liveInventoryTarget) return;
    const targetKey = activeComponentTargetKey(liveInventoryTarget);
    const recordTargetKey = activeComponentTargetKey(activeComponentRecord?.target);
    const activeId = deviceInventory.activeWidgetId;
    if (!activeId) {
      if (activeComponentRecord?.targetVerified && recordTargetKey === targetKey) {
        clearActiveComponentState(liveInventoryTarget);
      }
      return;
    }
    if (
      activeComponentRecord?.targetVerified
      && recordTargetKey === targetKey
      && activeComponentRecord.id === activeId
    ) {
      return;
    }
    const inventoryItem = deviceInventory.items.find((item) => item.id === activeId);
    const component = libraryItems.find((item) => item.id === activeId)
      || buildUnknownInventoryComponent(inventoryItem || { id: activeId, active: true });
    try {
      const record = writeActiveComponentForTarget(component, liveInventoryTarget);
      setActiveComponentRecord(record);
      window.dispatchEvent(new Event("storage"));
    } catch (error) {
      console.warn("[ComponentCenter] failed to reconcile live component inventory", error);
    }
  // clearActiveComponentState is a function declaration and remains stable for this render.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    activeComponentRecord,
    deviceInventory.activeWidgetId,
    deviceInventory.freshness,
    deviceInventory.items,
    libraryItems,
    liveInventoryTarget,
  ]);

  const installedIds = useMemo(
    () => new Set(deviceInventory.items.map((item) => item.id)),
    [deviceInventory.items],
  );
  const filteredLibraryItems = useMemo(
    () => libraryItems.filter((item) => {
      const kind = resolveComponentKind(item.kind, item.gameType);
      const state=devicePackageState(item,deviceInventory);
      const query=String(libraryQuery).trim().toLowerCase();
      const modes=componentFeatures(item,capabilityTarget).modes;
      const matchesStatus=libraryStatus==='all'||(libraryStatus==='installed'&&installedIds.has(item.id)&&deviceInventory.freshness==='live')||(libraryStatus==='update'&&state.key==='update')||modes.includes(libraryStatus)||(libraryStatus==='mixed'&&modes.length>1);
      return (libraryKind === "all" || kind === libraryKind)&&matchesStatus&&(!query||`${item.name} ${item.id} ${item.author||''}`.toLowerCase().includes(query));
    }),
    [libraryItems, libraryKind,libraryQuery,libraryStatus,deviceInventory,installedIds,capabilityTarget],
  );

  const librarySectionRef = useRef(null);
  const previewIsInstalled = Boolean(
    previewComponent
    && deviceInventory.freshness === "live"
    && installedIds.has(previewComponent.id),
  );
  const previewIsCurrent = Boolean(
    previewComponent
    && activeTargetVerified
    && componentSourceKey(previewComponent) === enabledComponentSourceKey,
  );
  const previewReplacesSingleSlot = Boolean(
    previewComponent
    && !previewComponent.isDeviceOnly
    && deviceInventory.supportsMultiple === false
    && currentFullComponent
    && !previewIsCurrent,
  );

  function focusComponentLibrary() {
    setCenterTab('local');
    window.setTimeout(
      () => {
        const section=librarySectionRef.current;
        if(!section)return;
        const reducedMotion=window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
        section.scrollIntoView({behavior:reducedMotion?'auto':'smooth',block:'start'});
        section.querySelector('.component-library-filters button[aria-pressed="true"]')?.focus({preventScroll:true});
      },
      0,
    );
  }

  async function handleCommunityImport(entry, installTargetKey, {preserveView=false}={}) {
    if (!entry?.id) {
      await refreshComponentLibrary();
      return;
    }
    const component = buildLibraryComponent(entry);
    libraryRefreshRequestRef.current++;
    const recent = {...entry, createdAtMs: Date.now()};
    setLocalComponents(items => [recent, ...items.filter(item => item.id !== entry.id)]);
    const refresh = refreshComponentLibrary();
    if (!preserveView) {
      setLibraryKind("all");
      setLibraryStatus("all");
      setLibraryQuery("");
      focusComponentLibrary();
    }
    if (!installTargetKey) {
      push({tone:"success",title:`已下载「${component.name}」`,message:"已加入我的组件。"});
    } else if (!active || previewComponent || projectBuilding || transferInFlight.current || syncInFlight.current) {
      push({tone:"warning",title:`已下载「${component.name}」`,message:"当前正在处理其他操作，请从我的组件确认安装。"});
    } else if (installTargetKey !== inventoryTargetKey(targetRef.current)) {
      push({tone:"warning",title:`已下载「${component.name}」`,message:"设备连接已变化，请从我的组件确认安装目标。"});
    } else {
      await syncSelectedComponent(component, false, {freshImport:true});
    }
    await refresh;
  }

  async function repairThumbnail(component) {
    const target = liveInventoryTarget;
    if (transferInFlight.current || syncInFlight.current || !target || !component.libraryPath) return;
    transferInFlight.current = true;
    setRepairingThumb(true);
    try {
      await invoke("repair_component_thumbnail", {
        path: component.libraryPath, id: component.id, expectedVersionHash: component.versionHash,
        expectedBoardDeviceId: target.boardDeviceId,
        expectedBootId: target.transport === "wifi" ? target.bootId : null,
      });
      push({tone:"success",title:"设备封面已补齐",message:component.name});
    } catch (error) {
      push({tone:"error",title:"补封面未确认",message:componentTransferError(error)});
    } finally {
      transferInFlight.current = false;
      setRepairingThumb(false);
    }
  }

  async function syncSelectedComponent(component, approval=null, {freshImport=false}={}) {
    if (!component?.id || component.isDeviceOnly || syncInFlight.current || transferInFlight.current) return;
    if (!usb.connected && wifi?.usbActive === true) {
      push({tone:"warning", title:"设备暂未就绪", message:"请稍后再通过 Wi-Fi 同步。"});
      return;
    }
    const conflict=bindingConflictForComponent(component);
    if(conflict){push({tone:'warning',title:'请先调整按钮设置',message:conflict});return;}
    const validationError = localInstallBlockedReason(component);
    if (validationError) {
      push({
        tone: "error",
        title: "正式本地组件暂时不能同步",
        message: validationError,
      });
      return;
    }
    const firmwareError = componentInstallBlockedReason(component, usb, wifi, liveInventoryTarget);
    if (firmwareError) {
      push({
        tone: "error",
        title: `暂时无法同步 · ${component.name || component.id}`,
        message: firmwareError,
      });
      return;
    }
    if (!liveInventoryTarget) {
      push({
        tone: "warning",
        title: "尚未连接目标设备",
        message: "请连接 USB 或已授权的在线 Wi-Fi 设备，再同步组件。",
      });
      return;
    }
    const scope = inventoryTargetKey(liveInventoryTarget);
    const legacy = deviceInventory.freshness === "unsupported" && liveInventoryTarget.transport === "usb"
      && usb.capabilities?.widgetInventory !== true && usb.capabilities?.features?.widgetInventory !== true;
    if (scope !== deviceInventory.scope || (!legacy && deviceInventory.freshness !== "live")) {
      push({tone:"warning", title:"设备组件版本待核对", message:"请刷新设备组件清单后再同步。"});
      return;
    }
    const installed = deviceInventory.items.find(item => item.id === component.id);
    if (liveInventoryTarget.transport === "wifi" && installed && !installed.version) {
      push({tone:"warning",title:"无线同步需要已安装版本",message:"请刷新清单，或改用 USB 核对后同步。"});
      return;
    }
    const state = devicePackageState(component,deviceInventory);
    const uncertain = legacy || (installed && state.key === "unknown");
    if (!approval && (uncertain || state.key === "newer")) {
      setDowngradeComponent({component,scope,version:installed?.version,legacy,uncertain,target:liveInventoryTarget});
      return;
    }
    if (approval && (approval.scope !== scope || approval.component !== component ||
        approval.version !== installed?.version || approval.legacy !== legacy)) {
      push({tone:"warning",title:"设备或组件版本已变化，请重新确认同步。"});
      return;
    }
    const maxInstalled = Number(deviceInventory.maxInstalled);
    if (
      deviceInventory.freshness === "live"
      && deviceInventory.supportsMultiple !== false
      && !installedIds.has(component.id)
      && Number.isFinite(maxInstalled)
      && maxInstalled > 0
      && deviceInventory.items.length >= maxInstalled
    ) {
      push({
        tone: "warning",
        title: `设备组件已满：${deviceInventory.items.length}/${maxInstalled}，无法再同步「${component.name}」`,
        message: `设备最多同时保留 ${maxInstalled} 个组件。请先在组件中心找到你不再使用的已同步组件，点击卡片右下角的「移除」把它从设备删掉，腾出空位后再回来同步「${component.name}」。`,
      });
      return;
    }
    syncInFlight.current=true;
    try {
      if (approval) {
        setReviewingInstall(true);
        SESSION_DEVICE_INVENTORY_REQUESTS.delete(scope);
        const current = await refreshDeviceInventory({silent:true});
        if (!current || current.scope !== scope || scope !== inventoryTargetKey(targetRef.current)
          || current.freshness !== deviceInventory.freshness
          || current.items.find(item => item.id === component.id)?.version !== approval.version) {
          throw Error("设备或组件版本已变化，请重新确认同步。");
        }
      }
      await installSelectedComponent(component, {freshImport});
    } catch(error){push({tone:'error',title:'同步未开始',message:String(error)});} finally {syncInFlight.current=false;setReviewingInstall(false);}
  }

  async function installSelectedComponent(component = previewComponent, {freshImport=false}={}) {
    if (!component || !isComponentVisible(component) || localInstallBlockedReason(component)) return false;
    if (component.libraryPath && component.versionHash) {
      const latest = localComponents.find((entry) => entry.id === component.id);
      if (!freshImport && latest?.versionHash && latest.versionHash !== component.versionHash) {
        openComponent(buildLibraryComponent(latest));
        push({ tone: "warning", title: "组件已更新", message: "已打开新版详情，请确认试玩后同步。" });
        return false;
      }
    }
    setPreviewComponent(null);

    /* Formal local components ship their own buttons.json + dashboard. Builtins
       resolve through the Tauri backend so packaged apps use bundled resources
       instead of assuming ~/.openclaw exists on every user's machine. */
    const localPath = component.libraryPath || component.draftPath;
    const options={
      component,bindingSnapshot:{...bindingOverrides},bindingMap:buildBindingOverridesForInstall(component),
      target:liveInventoryTarget,
      reviewed:{scope:deviceInventory.scope,freshness:deviceInventory.freshness,
        version:deviceInventory.items.find(item => item.id === component.id)?.version},
    };
    if (localPath) {
      return installClawpkgFromPath(localPath, {
        targetName: component.name,
        skipFooterOverride: true,
        component,
        ...options,
      });
    }
    return installBuiltinToDevice(component,options);
  }

  function markComponentInstalled(component, target) {
    if (!component || !target) return;
    const record = writeActiveComponentForTarget(component, target);
    setActiveComponentRecord(record);
    window.dispatchEvent(new Event("storage"));
  }

  function requestComponentDelete(component, installedOnDevice = false) {
    if (!component?.id) return;
    if (installedOnDevice && (deviceInventory.freshness !== "live" || !liveInventoryTarget)) {
      push({
        tone: "warning",
        title: "请先连接并读取设备清单",
        message: "需要先确认当前设备，才能选择“仅从设备删除”或执行双端删除。",
      });
      return;
    }
    const inventoryItem = installedOnDevice
      ? deviceInventory.items.find((item) => item.id === component.id)
      : null;
    componentActionReturnFocusRef.current = document.activeElement;
    setClearDeviceSave(false);
    setClearSaveConfirmationMode(null);
    setPendingComponentAction({
      type: "delete-options",
      component,
      isLocal: component.isLocal === true,
      installedOnDevice,
      target: installedOnDevice ? liveInventoryTarget : null,
      wasActive: inventoryItem?.active === true,
    });
    setComponentActionError("");
  }

  function restoreComponentActionFocus() {
    window.setTimeout(() => {
      const previous = componentActionReturnFocusRef.current;
      if (previous?.isConnected && typeof previous.focus === "function") {
        previous.focus();
      } else {
        librarySectionRef.current?.querySelector("button")?.focus();
      }
    }, 0);
  }

  function cancelComponentAction() {
    if (componentActionPending) return;
    setClearSaveConfirmationMode(null);
    setPendingComponentAction(null);
    setComponentActionError("");
    restoreComponentActionFocus();
  }

  useEffect(() => {
    if (!pendingComponentAction || clearSaveConfirmationMode) return undefined;
    componentActionCancelRef.current?.focus();
    const handleKeyDown = (event) => {
      if (event.key === "Escape" && !componentActionPending) {
        event.preventDefault();
        cancelComponentAction();
        return;
      }
      if (event.key !== "Tab") return;
      const focusable = Array.from(
        componentActionDialogRef.current?.querySelectorAll(
          'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
        ) || [],
      );
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [componentActionPending, pendingComponentAction, clearSaveConfirmationMode]);

  function clearActiveComponentState(target) {
    if (activeComponentTargetKey(targetRef.current) === activeComponentTargetKey(target)) {
      setActiveComponentRecord(null);
    }
    try {
      removeActiveComponentForTarget(target);
      window.dispatchEvent(new Event("storage"));
    } catch (err) {
      console.warn("[ComponentCenter] failed to clear active component", err);
    }
  }

  function clearComponentBindingOverrides(component) {
    const keyPrefix = `${componentSourceKey(component)}:`;
    if (!component?.id || !keyPrefix) return;
    setBindingOverrides((current) => Object.fromEntries(
      Object.entries(current).filter(([key]) => !key.startsWith(keyPrefix)),
    ));
    setSavedBindingOverrides(current=>Object.fromEntries(Object.entries(current).filter(([key])=>!key.startsWith(keyPrefix))));
  }

  async function confirmComponentAction(mode, clearSaveConfirmed = false) {
    if (!pendingComponentAction?.component || componentActionPending) return;
    const {
      component,
      target,
      wasActive = false,
      installedOnDevice = false,
      isLocal = false,
    } = pendingComponentAction;
    const deleteLibrary = mode === "delete-library";
    const removesDevice = mode === "device-only" || (deleteLibrary && installedOnDevice);
    if (!removesDevice && !deleteLibrary) return;
    if (deleteLibrary && !isLocal) return;
    if (removesDevice && clearDeviceSave && !clearSaveConfirmed) {
      setClearSaveConfirmationMode(mode);
      return;
    }
    setComponentActionPending(true);
    setComponentActionError("");
    let deviceRemoved=false;
    try {
      let deviceResult = null;
      if (removesDevice) {
        if (!target) throw new Error("无法确认要删除组件的目标设备");
        const savePolicy=deviceDeletePolicy({clearSave:clearDeviceSave,transport:target.transport,capabilities:usb.capabilities});
        if (inventoryTargetKey(target) !== inventoryTargetKey(targetRef.current)) {
          throw new Error("设备或连接已变化，请重新确认移除。");
        }
        deviceResult = target.transport === "wifi"
          ? await wifiDeviceControl(invoke, target, "removeComponent", {
              removal: { ...savePolicy, componentId: component.id },
            })
          : await invoke("remove_widget_from_device", {
          input: {
            ...savePolicy,
            componentId: component.id,
            transport: target.transport,
            boardDeviceId: target.boardDeviceId || "",
            sshHost: target.sshHost || "",
          },
        });
        if (deviceResult && typeof deviceResult === "object" && deviceResult.ok === false) {
          throw new Error(deviceResult.error || deviceResult.message || "设备拒绝移除组件");
        }
        if (wasActive) clearActiveComponentState(target);
        deviceRemoved=true;
        setDeviceInventory((current) => current.scope === inventoryTargetKey(target)
          ? writeSessionDeviceInventory(target, {
              ...current,
              activeWidgetId: wasActive ? "" : current.activeWidgetId,
              items: current.items.filter((item) => item.id !== component.id),
            })
          : current);
      }

      if (deleteLibrary) {
        // Device removal must be confirmed before archiving the local source.
        const targetPath = component.libraryPath || component.path;
        if (!targetPath) throw new Error("找不到要删除的正式本地组件路径");
        await invoke("delete_component_from_library", { input: { path: targetPath } });
        setLocalComponents((current) => current.filter(
          (entry) => normalizeLocalPath(entry.path) !== normalizeLocalPath(targetPath),
        ));
        // Keep mappings with the recoverable source; restore reuses its original path.
        if (
          previewComponent?.id === component.id
          && normalizeLocalPath(previewComponent.libraryPath) === normalizeLocalPath(targetPath)
        ) {
          setPreviewComponent(null);
        }
        await refreshComponentLibrary();
        push({
          tone: deviceResult?.warning ? "warning" : "success",
          title: installedOnDevice
            ? `设备已移除，本机源已放入回收站 · ${component.name || component.id}`
            : `已放入组件回收站 · ${component.name || component.id}`,
          message: deviceResult?.warning || '可在“我的组件 → 回收站”恢复；本机用户记录保留。',
        });
      } else {
        setPreviewComponent(null);
        push({
          tone: deviceResult?.warning ? "warning" : "success",
          title: `已从设备删除 · ${component.name || component.id}`,
          message: deviceResult?.warning || undefined,
        });
      }
      if (removesDevice) await refreshDeviceInventory({ silent: true });
      setPendingComponentAction(null);
      restoreComponentActionFocus();
    } catch (err) {
      if(deviceRemoved){setPendingComponentAction(old=>old?{...old,installedOnDevice:false,wasActive:false}:old);await refreshDeviceInventory({silent:true});}
      setComponentActionError(`${deviceRemoved?'设备已移除；本机源未移入回收站，可重试本机操作。 ':''}${componentActionErrorMessage(err)}`);
    } finally {
      setComponentActionPending(false);
    }
  }

  function resolveControlOption(binding, component) {
    const key = bindingKey(component, binding.action);
    const legacyKey = `${component?.id || ""}:${binding.action}`;
    const label = bindingOverrides[key]
      || bindingOverrides[legacyKey]
      || defaultControlLabelForBinding(binding);
    return optionForControlLabel(label) || {
      label,
      shortLabel: label,
      control: binding.control || label,
      event: binding.event || "",
      help: CONTROL_HELP[label] || "安装时会把这个组件动作写入 buttons.json。",
    };
  }

  function resolveComponentBindings(component) {
    if (!component || !Array.isArray(component.defaultBindings)) return [];
    return component.defaultBindings
      .filter(isRoutedWidgetBinding)
      .map((binding) => {
        const option = resolveControlOption(binding, component);
        return {
          ...binding,
          control: option.control,
          event: option.event,
          controlLabel: option.label,
          controlHelp: option.help,
        };
      });
  }

  function bindingConflictForComponent(component) {
    if (readsGlobalButtons) {
      if (globalExitBinding.scope !== inventoryTargetKey(liveInventoryTarget) || globalExitBinding.status === "loading") {
        return "正在读取设备的全局按键配置，请稍候";
      }
      if (globalExitBinding.status === "error") {
        return "读取设备的全局按键配置失败，请重新连接设备后再试";
      }
    }
    const seen = new Map();
    for (const binding of resolveComponentBindings(component)) {
      for (const eventSlot of componentInputEventSlots(binding.event)) {
        if (globalExitEvents.includes(eventSlot)) {
          return `${binding.label} 占用了当前全局退出键，请改用其他按键`;
        }
        if (globalRealtimeEvents.includes(eventSlot)) {
          return `${binding.label} 占用了当前实时对话键，请改用其他按键`;
        }
        if (seen.has(eventSlot)) {
          return `${seen.get(eventSlot)} 和 ${binding.label} 都绑定到了 ${binding.controlLabel}`;
        }
        seen.set(eventSlot, binding.label);
      }
    }
    return "";
  }

  function buildBindingOverridesForInstall(component) {
    if (!component || !Array.isArray(component.defaultBindings)) return {};
    return component.defaultBindings.filter(isRoutedWidgetBinding).reduce((overrides, binding) => {
      const selectedLabel = bindingOverrides[bindingKey(component, binding.action)]
        || bindingOverrides[`${component.id}:${binding.action}`];
      if (selectedLabel && selectedLabel !== defaultControlLabelForBinding(binding)) {
        overrides[binding.action] = selectedLabel;
      }
      return overrides;
    }, {});
  }

  function updateBinding(binding, nextControl, component) {
    setBindingOverrides((current) => ({
      ...current,
      [bindingKey(component, binding.action)]: nextControl,
    }));
  }

  function controlOptionsForBinding(binding, component) {
    const currentEvent = resolveControlOption(binding, component).event;
    const usedEvents = new Set(
      resolveComponentBindings(component)
        .filter((candidate) => candidate.action !== binding.action)
        .flatMap((candidate) => componentInputEventSlots(candidate.event)),
    );
    return COMPONENT_CONTROL_OPTIONS
      .filter((option) => componentControlOptionAllowed(option, binding, component))
      .map((option) => ({
        ...option,
        disabled: (
          componentInputEventSlots(option.event).some((event) => reservedEvents.includes(event))
          || (
            option.event !== currentEvent
            && componentInputEventSlots(option.event).some((event) => usedEvents.has(event))
          )
        ),
        disabledReason: componentInputEventSlots(option.event).some((event) => globalExitEvents.includes(event))
          ? "全局退出"
          : componentInputEventSlots(option.event).some((event) => globalRealtimeEvents.includes(event))
            ? "实时对话"
            : "已占用",
      }));
  }

  function resetBindings(component) {
    setBindingOverrides((current) => {
      const next = { ...current };
      (component?.defaultBindings || []).forEach((binding) => {
        delete next[bindingKey(component, binding.action)];
        delete next[`${component.id}:${binding.action}`];
      });
      return next;
    });
  }

  function buildBindingsFooter(component) {
    if (!component || !Array.isArray(component.defaultBindings)) return "";
    return component.defaultBindings
      .filter(isRoutedWidgetBinding)
      .map((binding) => {
        const option = resolveControlOption(binding, component);
        return `${option.shortLabel || option.label} ${binding.label}`;
      })
      .slice(0, 3)
      .join(" · ");
  }

  async function startOtaInstall(componentId, clawpkgPath, options = {}) {
    options={...options,target:options.target || liveInventoryTarget,epoch:++installEpoch.current};
    const component = BUILTIN_COMPONENT_CENTER.components.find((c) => c.id === componentId);
    const targetName = options.targetName || component?.name || componentId;
    setOtaTargetName(targetName);
    setOtaPendingPath(clawpkgPath);
    setOtaPendingOptions(options);
    setOtaError(null);
    setOtaResult(null);
    const sshHost = readConfiguredComponentSshHost();
    if (options.target?.transport === "wifi" || (sshHost && !usb.connected && !options.forceUsb)) {
      return performOtaInstall(componentId, clawpkgPath, options);
    }
    setOtaPhase("checking-usb");
    let status;
    try {
      status = await invoke("usb_get_status");
    } catch (err) {
      // USB state is owned by useDeviceContext
    }
    if(options.epoch!==installEpoch.current)return false;
    if (!status?.connected && !deviceConnected) {
      setOtaPhase("waiting-usb");
      return false;
    }
    return performOtaInstall(componentId, clawpkgPath, options);
  }

  async function performOtaInstall(componentId, clawpkgPath, options = {}) {
    if(options.epoch!==undefined&&options.epoch!==installEpoch.current)return false;
    if(transferInFlight.current)return false;
    const component = options.component
      || BUILTIN_COMPONENT_CENTER.components.find((c) => c.id === componentId)
      || (() => {
        const local = localComponents.find(
          (item) => item.id === componentId || matchesLibraryPath(item, clawpkgPath),
        );
        return local ? buildLibraryComponent(local) : null;
      })();
    setOtaProgress(null);
    setOtaPhase("installing");

    /* Bind installation to one explicit target. A live USB board wins over a
       remembered SSH host, preventing stale LAN settings from silently writing
       another device. SSH remains the offline-board transport. */
    const sshHost = readConfiguredComponentSshHost();
    let wifiCheck;
    let componentPackageInstalled = false;
    let attemptedSsh = false;
    const useWifi = options.target?.transport === "wifi";
    transferInFlight.current=true;
    try {
      // A waiting-usb retry may run before DeviceContext's poll refreshes
      // targetRef; USB targets are then checked against the live board below.
      const reconcileUsbTarget = options.reconcileUsbTarget && options.target?.transport === "usb";
      if(options.target&&!reconcileUsbTarget&&inventoryTargetKey(options.target)!==inventoryTargetKey(targetRef.current))throw new Error('目标设备已变化，请关闭后重新确认同步目标。');
      if (options.retry && options.reviewed) {
        // A retry or a delayed audio preflight may outlive the approved install.
        // Re-read the device without reusing an older background poll.
        const reviewed=options.reviewed;
        SESSION_DEVICE_INVENTORY_REQUESTS.delete(reviewed.scope);
        const current=await refreshDeviceInventory({silent:true});
        if (options.epoch !== installEpoch.current) return false;
        if (!current || current.scope !== reviewed.scope || current.freshness !== reviewed.freshness
          || inventoryTargetKey(targetRef.current) !== reviewed.scope
          || current.items.find(item => item.id === component?.id)?.version !== reviewed.version) {
          throw Error("设备或已安装版本已变化，请关闭后重新核对再同步。");
        }
      }
      let result;
      let installTarget;
      let liveStatus = null;
      try {
        liveStatus = await invoke("usb_get_status");
      } catch (err) {
        // The install path below reports the actionable transport error.
      }
      const liveUsbConnected = Boolean(liveStatus?.connected);
      if(options.epoch!==undefined&&options.epoch!==installEpoch.current)return false;
      const useSsh = !useWifi && !options.forceUsb && !liveUsbConnected && sshHost.length > 0;
      attemptedSsh = useSsh;
      if (useWifi) {
        if (liveUsbConnected) throw new Error("连接已切换到 USB，请重新确认同步。");
        installTarget = options.target;
        if (deviceInventory.freshness !== "live" || deviceInventory.scope !== inventoryTargetKey(installTarget)) {
          throw new Error("请先刷新设备组件清单，再同步组件。");
        }
        const preview = await invoke("lan_component_preview", { path: clawpkgPath });
        if (component?.id && component.id !== preview.id) throw new Error("组件与所选文件不匹配。");
        const installed = deviceInventory.items.find((entry) => entry.id === preview.id);
        if (installed && !installed.version) throw new Error("请先确认设备上已安装组件的版本。");
        const inspected = await invoke("inspect_clawpkg", { path: clawpkgPath }).catch(() => null);
        const centerTitle = centerTitleForSync(inspected?.deviceCenterTitle);
        if (options.epoch !== undefined && options.epoch !== installEpoch.current) return false;
        if (inventoryTargetKey(targetRef.current) !== inventoryTargetKey(installTarget))
          throw Error("无线目标已变化，请重新确认同步。");
        wifiCheck = { scope: inventoryTargetKey(installTarget), id: preview.id, version: preview.version, previousVersion: installed?.version };
        result = await invoke("lan_component_install", {
          path: clawpkgPath, id: preview.id, digest: preview.digest,
          expectedBoardDeviceId: installTarget.boardDeviceId,
          expectedBootId: installTarget.bootId,
          expectedAssociation: installTarget.association,
          expectedInstalledVersion: installed?.version,
          centerTitle,
          expectedVersionHash: component?.versionHash || undefined,
          bindingOverrides: options.bindingMap || buildBindingOverridesForInstall(component),
        });
      } else if (useSsh) {
        installTarget = { transport: "ssh", sshHost };
        if (options.target?.transport !== "ssh" || inventoryTargetKey(options.target) !== inventoryTargetKey(targetRef.current)
          || activeComponentTargetKey(options.target) !== activeComponentTargetKey(installTarget)) {
          throw new Error("连接方式或目标已变化，请重新确认同步目标。");
        }
        result = await invoke("install_clawpkg_over_ssh", {
          input: {
            clawpkgPath,
            sshHost,
            expectedVersionHash: component?.versionHash || undefined,
            bindingOverrides: options.bindingMap || buildBindingOverridesForInstall(component),
          },
        });
      } else {
        const boardDeviceId = String(
          liveStatus?.boardDeviceId || usb.boardDeviceId || "",
        ).trim();
        if (!liveStatus?.connected || !boardDeviceId) {
          throw new Error(USB_HANDSHAKE_PENDING_ERROR);
        }
        if (options.target?.connectionId && options.target.connectionId !== liveStatus.connectionId)
          throw new Error("USB 连接已更换，请关闭后重新确认同步目标。");
        installTarget = { transport: "usb", boardDeviceId, connectionId:liveStatus.connectionId };
        if(options.target&&activeComponentTargetKey(options.target)!==activeComponentTargetKey(installTarget))throw new Error('目标设备已变化，请重新确认同步目标。');
        const audio=await syncAudioPreflight(invoke,boardDeviceId);
        if(options.epoch!==undefined&&options.epoch!==installEpoch.current)return false;
        if(audio.blocked){
          setAudioSyncPending({componentId,clawpkgPath,options,message:audio.message});
          setOtaPhase("audio-blocked");
          return false;
        }
        setAudioSyncPending(null);
        setOtaProgress(null);
        const footerOverride = options.skipFooterOverride ? "" : buildBindingsFooter(component);
        let centerTitle = null;
        if (liveStatus.capabilities?.widgetCenterTitle === "rle4-v1") {
          const inspected = await invoke("inspect_clawpkg", { path: clawpkgPath }).catch(() => null);
          centerTitle = centerTitleForSync(inspected?.deviceCenterTitle);
          if (options.epoch !== undefined && options.epoch !== installEpoch.current) return false;
        }
        result = await invoke("install_clawpkg_over_usb", {
          input: {
            clawpkgPath,
            expectedBoardDeviceId: boardDeviceId,
            expectedConnectionId: liveStatus.connectionId || undefined,
            expectedVersionHash: component?.versionHash || undefined,
            footerOverride,
            centerTitle,
            bindingOverrides: options.bindingMap || buildBindingOverridesForInstall(component),
          },
        });
      }
      if (!result.ok) {
        const validationError = `校验失败: ${result.errors.join("; ")}`;
        setOtaError(validationError);
        setOtaPhase("error");
        push({ tone: "error", title: "安装失败", message: result.errors.join("; ") });
        return false;
      }
      componentPackageInstalled = true;
      setOtaPendingOptions(current => current.epoch === options.epoch ? { ...current, target: installTarget } : current);
      if(options.bindingSnapshot)setSavedBindingOverrides(options.bindingSnapshot);
      markComponentInstalled(component, installTarget);
      await refreshDeviceInventory({ silent: true });
      setOtaResult(result);
      setOtaPhase("success");
      push({
        tone: "success",
        title: `已同步到设备 · ${result.manifest?.name || otaTargetName}`,
      });
      return true;
    } catch (err) {
      const msg = componentTransferError(err);
      const commitUnconfirmed = !componentPackageInstalled && (!useWifi || wifiCheck) && componentCommitOutcomeUnknown(err);
      if (commitUnconfirmed && wifiCheck) setOtaPendingOptions(current => ({ ...current, wifiCheck }));
      if (
        !componentPackageInstalled
        && !attemptedSsh
        && !useWifi
        && (msg.includes("USB 未连接") || msg.includes("USB not connected") || msg.includes(USB_HANDSHAKE_PENDING_ERROR))
      ) {
        setOtaPhase("waiting-usb");
      } else {
        setOtaError(msg);
        setOtaPhase(commitUnconfirmed ? "unconfirmed" : "error");
        push({
          tone: "error",
          title: componentPackageInstalled ? "组件已安装，本地状态更新失败" : commitUnconfirmed ? "安装结果待核对" : "同步失败",
          message: msg,
        });
      }
      return false;
    } finally {
      transferInFlight.current=false;
    }
  }

  async function installBuiltinToDevice(component,options={}) {
    const id = component?.id || component;
    const clawpkgPath = await invoke("resolve_builtin_clawpkg_path", { id });
    return startOtaInstall(id, clawpkgPath, { component,...options });
  }

  /* poll USB status every 2s while modal is waiting; auto-retry once the board
     has connected and finished its identity handshake. Read the latest pending
     options, local library and install function through refs so a long wait
     never retries with stale closures. */
  otaPendingOptionsRef.current = otaPendingOptions;
  localComponentsRef.current = localComponents;
  performOtaInstallRef.current = performOtaInstall;
  useEffect(() => {
    if (otaPhase !== "waiting-usb" || !otaPendingPath) return undefined;
    let cancelled = false;
    let triggered = false;
    const tick = async () => {
      try {
        const status = await invoke("usb_get_status");
        const liveBoardDeviceId = String(status?.boardDeviceId || "").trim();
        const ok = Boolean(status?.connected && liveBoardDeviceId);
        if (cancelled) return;
        if (ok && !triggered) {
          triggered = true;
          clearInterval(interval);
          const localId = localComponentsRef.current.find(
            (component) => matchesLibraryPath(component, otaPendingPath),
          )?.id;
          const builtinId = BUILTIN_COMPONENT_CENTER.components.find(
            (c) => pathContainsComponentId(otaPendingPath,c.id),
          )?.id;
          const pendingOptions = otaPendingOptionsRef.current;
          const retryOptions = pendingOptions.target?.transport === "usb"
            ? { ...pendingOptions, reconcileUsbTarget: true, retry: true }
            : pendingOptions;
          await performOtaInstallRef.current(localId || builtinId || "", otaPendingPath, retryOptions);
          if (cancelled) return;
        }
      } catch (err) {
        // USB state is owned by useDeviceContext
      }
    };
    const interval = setInterval(tick, 2000);
    tick();
    return () => { cancelled = true; clearInterval(interval); };
  }, [otaPhase, otaPendingPath]);

  async function checkUnconfirmedInstall() {
    const { wifiCheck, epoch } = otaPendingOptions;
    if (!wifiCheck) {
      dismissOtaModal();
      await refreshDeviceInventory({ announce: true });
      return;
    }
    try {
      await verifyWifiInstall(wifiCheck, () => inventoryTargetKey(targetRef.current), () => {
        // An in-flight poll may have started before commit.
        SESSION_DEVICE_INVENTORY_REQUESTS.delete(wifiCheck.scope);
        return refreshDeviceInventory();
      });
      if (epoch !== installEpoch.current) return;
      // The inventory confirms a changed version, not a read-back of its bindings.
      // Keep the choices locally so the next edit can verify or re-apply them.
      if (otaPendingOptions.bindingSnapshot) setSavedBindingOverrides(otaPendingOptions.bindingSnapshot);
      setOtaResult({ verifiedVersion: wifiCheck.version });
      setOtaPhase("success");
    } catch (error) {
      if (epoch === installEpoch.current) setOtaError(error.message);
    }
  }

  function dismissOtaModal() {
    installEpoch.current++;
    setOtaPhase("idle");
    setOtaProgress(null);
    setOtaPendingPath(null);
    setOtaError(null);
    setOtaResult(null);
  }

  async function handleBuildProject() {
    if (projectBuilding) return;
    setProjectBuilding(true);
    try {
      const project = await openPackageFile({ directory: true, multiple: false });
      if (typeof project !== "string") return;
      const { entry, delivery } = await invoke("build_petui_project", { project });
      await refreshComponentLibrary();
      setCreateDrawerOpen(false);
      openComponent(buildLibraryComponent(entry));
      if (delivery?.state === "blocked") {
        push({ tone: "warning", title: "组件可试玩，当前设备未通过同步检查", message: delivery.message });
      } else if (delivery?.state === "ready") {
        push({ tone: "success", title: "已构建并通过当前设备的发送前检查" });
      }
    } catch (error) {
      push({ tone: "error", title: "组件构建失败", message: String(error) });
    } finally {
      setProjectBuilding(false);
    }
  }

  async function installClawpkgFromPath(clawpkgPath, options = {}) {
    try {
      const localMatch = localComponents.find((component) =>
        normalizeLocalPath(component.path) === normalizeLocalPath(clawpkgPath));
      const builtinMatch = BUILTIN_COMPONENT_CENTER.components.find((c) => pathContainsComponentId(clawpkgPath,c.id));
      const guessedId = options.component?.id || localMatch?.id || builtinMatch?.id || currentFullComponent?.id || "";
      const resolvedOptions = localMatch
        ? {
            targetName: localMatch.name,
            skipFooterOverride: true,
            component: buildLibraryComponent(localMatch),
            ...options,
          }
        : options;
      return await startOtaInstall(guessedId, clawpkgPath, resolvedOptions);
    } catch (err) {
      const msg = typeof err === "string" ? err : String(err);
      push({ tone: "error", title: "安装 .clawpkg 失败", message: msg });
      return false;
    }
  }

  const isWifiInstall = otaPendingOptions?.target?.transport === "wifi";

  return (
    <ProgramBackgroundProvider usb={usb} wifi={wifi} active={active}>
    <PageShell
      title="组件中心"
      subtitle="预览和管理设备组件，也可以从社区发现新玩法。"
      help={onboarding.show}
      actions={[
        <button
          key="refresh-component-library"
          type="button"
          className="btn-ghost btn-sm"
          onClick={() => {
            setCommunityRefreshKey((key) => key + 1);
            refreshComponentLibrary();
            refreshDeviceInventory({ silent: true });
          }}
          disabled={componentLibraryLoading || inventoryLoading}
        >
          <RefreshCw size={14} />
          {componentLibraryLoading || inventoryLoading ? "刷新中…" : "刷新组件库"}
        </button>,
        !wifiUsbActive && wifi?.componentDelivery && !wirelessInventoryReady && onOpenWirelessMaintenance && <button key="wireless-component-install"
          type="button" className="btn-ghost btn-sm" onClick={onOpenWirelessMaintenance}>
          Wi-Fi 安装组件包
        </button>,
        <button
          key="import-hachiapp"
          type="button"
          className="btn-ghost btn-sm"
          onClick={async () => {
            try {
              const path = await openPackageFile({ multiple: false, filters: [{ name: "组件包", extensions: ["hachiapp", "clawpkg"] }] });
              if (typeof path !== "string") return;
              const entry = await invoke("import_hachiapp", { path });
              await refreshComponentLibrary();
              const unavailable = legacyAudioInstallBlockedReason(entry) || componentInstallBlockedReason(entry, usb, wifi, liveInventoryTarget);
              if (unavailable) {
                push({ tone: "warning", title: `已导入「${entry.name}」，暂不可同步`, message: unavailable });
              } else {
                push({ tone: "success", title: `已导入「${entry.name}」`, message: "可在下方组件库中预览或同步到设备。" });
              }
            } catch (error) {
              push({ tone: "error", title: "导入组件失败", message: String(error) });
            }
          }}
        >
          导入组件
        </button>,
        <button
          key="create-component"
          type="button"
          className="btn-primary btn-sm"
          onClick={() => setCreateDrawerOpen(true)}
        >
          <Sparkles size={14} />
          创建组件
        </button>,
      ]}
    >
      <PageOnboardingModal
        id="component-center"
        open={onboarding.open}
        onClose={onboarding.dismiss}
        title="添加或创建小组件，只要三步"
        description="组件卡片会显示安装状态。选中组件即可预览、配置或同步到设备。"
        steps={[
          {
            title: "浏览或创建",
            description: "从组件库选择，或在当前 Agent 对话中调用 petui 生成新组件。",
          },
          {
            title: "预览与配置",
            description: "打开组件查看画面并确认按键设置。",
          },
          {
            title: "直接同步",
            description: "未同步组件可直接下发；已同步组件可继续同步更新，删除入口可选择仅从设备删除。",
          },
        ]}
        actions={[
          {
            label: "浏览组件库",
            onClick: () => {
              focusComponentLibrary();
            },
          },
          {
            label: "创建组件",
            variant: "primary",
            icon: <Sparkles size={14} />,
            onClick: () => {
              setCreateDrawerOpen(true);
            },
          },
        ]}
      />

      <div className="component-center-workspace">
      <CommunityCenter
        active={active}
        tab={centerTab}
        onTabChange={setCenterTab}
        refreshKey={communityRefreshKey}
        capabilityTarget={capabilityTarget}
        localItems={libraryItems}
        inventory={deviceInventory}
        onOpenLocal={openComponent}
        onCreate={() => setCreateDrawerOpen(true)}
        deviceInstallTargetKey={(liveInventoryTarget?.transport === "usb" || liveInventoryTarget?.transport === "wifi")
          && deviceInventory.freshness === "live" && !transferInFlight.current && !syncInFlight.current
          ? inventoryTargetKey(liveInventoryTarget) : ""}
        onImported={handleCommunityImport}
      >
      {componentLibraryError&&<div role="alert" className="community-error">本机组件库暂未刷新。<button onClick={refreshComponentLibrary}>重新读取</button><DisclosurePanel summary="查看详情">{componentLibraryError}</DisclosurePanel></div>}
      {deviceInventory.freshness !== 'live' && <p role="status">{deviceConnected
        ? '设备清单待核对；安装状态暂不确定。'
        : wifiUsbActive ? '设备清单待核对；安装状态暂不确定。'
        : wifi ? '此固件暂未提供 Wi-Fi 组件清单。'
          : '设备未连接；仍可管理本机组件。'}</p>}
      {deviceInventory.warnings?.map(w=><p role="alert" className="community-error" key={w}>{w}</p>)}
      {/* ── one library: local availability and live board state ─────────── */}
      <section
        ref={librarySectionRef}
        id="component-library"
        className="component-library-section region-card"
      >
        <div className="component-library-toolbar">
          <button className="btn-secondary btn-sm" onClick={()=>setTrashOpen(true)}><Trash2 size={14}/>回收站</button>
          <input aria-label="搜索我的组件" placeholder="搜索名称、作者" value={libraryQuery} onChange={e=>setLibraryQuery(e.target.value)}/>
          <select aria-label="组件状态筛选" value={libraryStatus} onChange={e=>setLibraryStatus(e.target.value)}>
            <option value="all">所有状态</option><option value="installed">已安装</option><option value="update">可更新</option><option value="pc">含 PC 功能</option><option value="offline">含离线功能</option><option value="network">含设备联网功能</option><option value="mixed">混合来源</option>
          </select>
          <div className="component-library-filters" aria-label="按组件类型筛选">
            {[
              { id: "all", label: "全部", icon: LayoutGrid },
              { id: "game", label: "小游戏", icon: Gamepad2 },
              { id: "tool", label: "工具", icon: Wrench },
            ].map((filter) => {
              const Icon = filter.icon;
              return (
                <button
                  type="button"
                  className={libraryKind === filter.id ? "is-active" : ""}
                  aria-pressed={libraryKind === filter.id}
                  onClick={() => setLibraryKind(filter.id)}
                  key={filter.id}
                >
                  <Icon size={13} aria-hidden="true" />
                  {filter.label}
                </button>
              );
            })}
          </div>
        </div>
        {!libraryReady&&<p role="status">正在读取我的组件…</p>}
        <div className="component-library-grid" hidden={!libraryReady} style={!libraryReady?{display:"none"}:undefined}>
          {filteredLibraryItems.map((item) => {
            const isEnabled = Boolean(
              deviceInventory.freshness === "live"
              && deviceInventory.activeWidgetId === item.id
              && enabledComponentSourceKey
              && componentSourceKey(item) === enabledComponentSourceKey,
            );
            const isInstalled = deviceInventory.freshness === "live" && installedIds.has(item.id);
            return (
              <CandidateCard
                key={item.id}
                component={item}
                kind={resolveComponentKind(item.kind, item.gameType)}
                isLocal={item.isLocal}
                isInstalled={isInstalled}
                isEnabled={isEnabled}
                featureTarget={capabilityTarget}
                deviceState={devicePackageState(item,deviceInventory)}
                unavailableReason={legacyAudioInstallBlockedReason(item)}
                onClick={() => openComponent(item)}
                onDeviceAction={() => {
                  openComponent(item);
                }}
                onDelete={
                  item.isLocal || isInstalled
                    ? () => requestComponentDelete(item, isInstalled)
                    : undefined
                }
              />
            );
          })}
          <CreateNewCard onClick={() => setCreateDrawerOpen(true)} />
        </div>
        {libraryReady&&filteredLibraryItems.length === 0 && (
          <div className="component-library-empty" role="status">
            <LayoutGrid size={22} aria-hidden="true" />
            <strong>该分类暂无组件</strong>
            <span>更换搜索词，或清除分类与状态筛选。</span>
            <button onClick={()=>{setLibraryKind('all');setLibraryStatus('all');setLibraryQuery('');}}>清除筛选</button>
          </div>
        )}
      </section>
      </CommunityCenter>

      {/* ── modals ──────────────────────────────────────────────────────── */}
      {trashOpen&&<RemovedComponents onClose={()=>setTrashOpen(false)} onRestored={refreshComponentLibrary}/>}

      {previewComponent && isComponentVisible(previewComponent) && (
        <Suspense fallback={<ComponentPreviewLoading onClose={closeComponent} />}>
          <ComponentPreviewModal
            capabilityTarget={capabilityTarget}
            active={active}
            component={previewComponent}
            onSourceChange={openComponent}
            onEditionImported={refreshComponentLibrary}
            usb={usb}
            kind={resolveComponentKind(previewComponent.kind, previewComponent.gameType)}
            isLocal={previewComponent.isLocal}
            isInstalled={previewIsInstalled}
            currentComponent={currentFullComponent}
            isCurrent={previewIsCurrent}
            singleSlotReplacement={previewReplacesSingleSlot}
            deviceConnected={deviceConnected}
            installing={otaPhase === "installing" || repairingThumb || reviewingInstall}
            onRepairThumbnail={canRepairThumbnail(previewComponent,deviceInventory,inventoryTargetKey(liveInventoryTarget),liveInventoryTarget,usb,wifi)
              ? () => repairThumbnail(previewComponent) : undefined}
            bindings={resolveComponentBindings(previewComponent)}
            bindingConflict={bindingConflictForComponent(previewComponent)}
            reservedEvents={reservedEvents}
            globalExitControl={
              globalExitEvents
                .map(globalExitControlLabel)
                .filter(Boolean)
                .join("、") || "未设置"
            }
            getControlOptions={(binding) => controlOptionsForBinding(binding, previewComponent)}
            onBindingChange={(binding, nextControl) => updateBinding(binding, nextControl, previewComponent)}
            onResetBindings={() => resetBindings(previewComponent)}
            componentButtonsWillApply={
              Array.isArray(previewComponent.defaultBindings)
              && previewComponent.defaultBindings.filter(isRoutedWidgetBinding).length > 0
            }
            installBlockedReason={
              previewComponent.isDeviceOnly
                ? "本机没有这个组件的安装源；可以继续保留，或从当前卡片移除。"
                : localInstallBlockedReason(previewComponent)
                  || componentInstallBlockedReason(previewComponent, usb, wifi, liveInventoryTarget)
            }
            onInstall={
              previewComponent.isDeviceOnly
                ? undefined
                : () => syncSelectedComponent(previewComponent)
            }
            onDelete={
              previewComponent.isLocal || previewIsInstalled
                ? () => {
                    const component = previewComponent;
                    setPreviewComponent(null);
                    requestComponentDelete(component, previewIsInstalled);
                  }
                : undefined
            }
            onClose={closeComponent}
          />
        </Suspense>
      )}

      {otaPhase && otaPhase !== "idle" && otaPhase !== "audio-blocked" && (
        <InstallDialog busy={otaPhase==='installing'} onClose={dismissOtaModal}>
          <section className="ota-modal">
            <span className="ota-modal__eyebrow">
              {otaPhase === "success"
                ? "✓ 安装完成"
                : otaPhase === "unconfirmed"
                  ? "安装结果待核对"
                  : otaPhase === "error"
                    ? "× 安装失败"
                    : isWifiInstall
                      ? "Wi-Fi 组件安装"
                      : "USB OTA 安装"}
            </span>
            <h2>{otaTargetName}</h2>
            {otaPhase === "checking-usb" && <p>正在检测 USB 连接…</p>}
            {otaPhase === "waiting-usb" && (
              <>
                <p className="ota-modal__hint">
                  请用 <strong>数据线</strong> 把桌搭子连到电脑(注意要数据线,不能只供电)。
                  连上后会自动开始推送。
                </p>
                <div className="ota-modal__usb-status">
                  <span className={`ota-modal__dot ${usb.connected ? "is-on" : "is-off"}`} />
                  {usb.connected ? (usb.transport === "ble" ? "蓝牙已连接，准备推送…" : "USB 已连接,准备推送…") : "等待 USB 连接…"}
                </div>
              </>
            )}
            {otaPhase === "installing" && (
              <>
                <p>
                  {otaProgress
                    ? `设备已接收 ${otaProgress.current}/${otaProgress.total} 个文件，等待完整校验与提交回执…`
                    : isWifiInstall
                      ? "正在校验资源包并连接设备，请保持 Wi-Fi 连接…"
                      : "正在校验资源包并连接设备，请保持 USB 连接…"}
                </p>
                <progress aria-label="组件同步进度" max={otaProgress?.total || 1} value={otaProgress?.current} />
                <p>只有设备确认提交成功后才会显示安装完成。</p>
              </>
            )}
            {otaPhase === "success" && otaResult?.verifiedVersion && <p>已从原设备的最新清单确认安装版本 {otaResult.verifiedVersion}。按键选择已留在本机，请在设备上核对按键效果。</p>}
            {otaPhase === "success" && otaResult && !otaResult.verifiedVersion && (
              <p>
                {otaResult.transferredBytes != null ? (
                  <>已推送 <strong>{otaResult.transferredBytes}</strong> bytes 到设备负一屏。</>
                ) : (
                  "组件已推送到设备负一屏。"
                )}
                {otaResult.manifest?.name && ` 屏幕应已切到 "${otaResult.manifest.name}"。`}
              </p>
            )}
            {(otaPhase === "error" || otaPhase === "unconfirmed") && (
              <p className="ota-modal__error">{otaError || "未知错误"}</p>
            )}
            <div className="ota-modal__actions">
              {(otaPhase === "waiting-usb" || otaPhase === "checking-usb") && (
                <button className="btn-secondary" type="button" onClick={dismissOtaModal}>
                  取消
                </button>
              )}
              {otaPhase === "unconfirmed" && (
                <button
                  className="btn-primary"
                  type="button"
                  disabled={inventoryLoading}
                  onClick={checkUnconfirmedInstall}
                >
                  刷新设备组件清单
                </button>
              )}
              {otaPhase === "error" && otaPendingPath && (
                <button
                  className="btn-primary"
                  type="button"
                  onClick={() => {
                    const localId = localComponents.find(
                      (component) => matchesLibraryPath(component, otaPendingPath),
                    )?.id;
                    const builtinId = BUILTIN_COMPONENT_CENTER.components.find(
                      (c) => pathContainsComponentId(otaPendingPath,c.id),
                    )?.id;
                    const retry={...otaPendingOptions,retry:true,epoch:++installEpoch.current};setOtaPendingOptions(retry);
                    performOtaInstall(localId || builtinId || "", otaPendingPath, retry);
                  }}
                >
                  重试
                </button>
              )}
              {otaPhase === "success" && otaPendingOptions.target?.transport !== "ssh" && (
                <button
                  className="btn-secondary"
                  type="button"
                  title="切回设备宠物主屏"
                  onClick={async () => {
                    try {
                      const target = otaPendingOptions.target;
                      if (!target || inventoryTargetKey(target) !== inventoryTargetKey(targetRef.current)) {
                        throw new Error("设备或连接已变化，请在设备菜单重新操作。");
                      }
                      if (target.transport === "wifi") await wifiDeviceControl(invoke, target, "returnHome");
                      else await invoke("usb_set_screen_page", { page: "main", expectedBoardDeviceId: target.boardDeviceId });
                      push({ tone: "success", title: "已请求设备切回主屏" });
                      dismissOtaModal();
                    } catch (err) {
                      const msg = typeof err === "string" ? err : String(err);
                      push({ tone: "error", title: "切回主屏失败", message: msg });
                    }
                  }}
                >
                  ⤴ 返回主屏
                </button>
              )}
              {(otaPhase === "success" || otaPhase === "error" || otaPhase === "unconfirmed") && (
                <button
                  className={otaPhase === "success" ? "btn-primary" : "btn-secondary"}
                  type="button"
                  onClick={dismissOtaModal}
                >
                  关闭
                </button>
              )}
            </div>
          </section>
        </InstallDialog>
      )}

      {downgradeComponent && <WorkflowConfirm title={downgradeComponent.uncertain ? "无法比较设备版本" : "设备版本更高"}
        description={`${componentTargetLabel(downgradeComponent.target)} · ${downgradeComponent.uncertain ? "当前版本未知，继续可能覆盖更新的资源" : "设备版本 " + downgradeComponent.version}。即将同步「${downgradeComponent.component.name}」${downgradeComponent.component.version || ""}，请核对目标。`}
        confirmLabel={downgradeComponent.uncertain ? "仍然同步" : "确认降级并同步"}
        onCancel={()=>setDowngradeComponent(null)}
        onConfirm={()=>{
          setDowngradeComponent(null);
          syncSelectedComponent(downgradeComponent.component,downgradeComponent);
        }}/>}
      {audioSyncPending && (
        <AudioSyncPendingModal
          pending={audioSyncPending}
          onCancel={() => {
            setAudioSyncPending(null);
            setOtaPhase("idle");
          }}
          onRetry={() => {
            const pending = audioSyncPending;
            setAudioSyncPending(null);
            startOtaInstall(pending.componentId, pending.clawpkgPath, {...pending.options,retry:true});
          }}
        />
      )}
      {pendingComponentAction && clearSaveConfirmationMode && <WorkflowConfirm
        title="清除设备端应用存档"
        description="确认清除此组件的设备端应用存档？此操作不可撤销。PC 记录不受影响；独立后台 program 快照不保证被清除。"
        confirmLabel="确认删除并清除存档"
        cancelLabel="返回删除选项"
        onCancel={()=>setClearSaveConfirmationMode(null)}
        onConfirm={()=>{const mode=clearSaveConfirmationMode;setClearSaveConfirmationMode(null);confirmComponentAction(mode,true);}}
      />}
      {pendingComponentAction && !clearSaveConfirmationMode && (
        <div
          ref={componentActionDialogRef}
          className="component-replace-modal"
          role="alertdialog"
          aria-modal="true"
          aria-labelledby="component-action-confirm-title"
          aria-describedby="component-action-confirm-description"
        >
          <section className="component-action-confirm">
            <span>
              {pendingComponentAction.installedOnDevice && pendingComponentAction.isLocal
                ? "选择删除范围"
                : pendingComponentAction.installedOnDevice
                  ? "设备组件"
                  : "电脑组件库"}
            </span>
            <h2 id="component-action-confirm-title">
              {`删除“${pendingComponentAction.component.name || pendingComponentAction.component.id}”？`}
            </h2>
            <p id="component-action-confirm-description">
              {pendingComponentAction.isLocal&&'本机移除会将该组件全部历史资源版本放入可恢复的回收站；用户记录和按键设置保留，内置副本仍可使用。'}
              {pendingComponentAction.installedOnDevice && pendingComponentAction.isLocal
                ? "可以只移除设备副本，也可以等待设备确认后，再将本机源移入回收站。"
                : pendingComponentAction.installedOnDevice
                  ? pendingComponentAction.wasActive
                    ? "这会删除设备上正在运行的组件并返回主屏；PC 内置组件库不受影响。"
                    : "这只会删除设备保存的组件副本；PC 组件库不受影响。"
                  : "本次仅移除本机资源，不操作设备；设备是否安装请以最近核对结果为准。"}
              {pendingComponentAction.component.isDeviceOnly&&' 本机没有安装源；移除这个设备副本后，不能通过本机回收站恢复，请确认已另存资源包。'}
            </p>
            {pendingComponentAction.installedOnDevice&&<div className="component-save-policy">
              <p>默认仅卸载设备组件，保留设备端应用存档；PC 本机记录另行保留。设备必须明确支持保留存档卸载。</p>
              <label><input type="checkbox" checked={clearDeviceSave} disabled={componentActionPending} onChange={e=>setClearDeviceSave(e.target.checked)}/>同时清除此组件的设备端应用存档（不可撤销）</label>
              <p>此选项不代表完全清除独立后台 program 快照，也不会删除 PC 的笔记、收藏或历史记录。</p>
            </div>}
            {pendingComponentAction.target && (
              <p className="component-action-confirm__target">
                <span>删除目标</span>
                <strong>{componentTargetLabel(pendingComponentAction.target)}</strong>
              </p>
            )}
            {componentActionError && (
              <p className="component-action-confirm__error" role="alert">
                {componentActionError}
              </p>
            )}
            <div>
              <button
                ref={componentActionCancelRef}
                className="btn-secondary"
                type="button"
                onClick={cancelComponentAction}
                disabled={componentActionPending}
              >
                取消
              </button>
              {pendingComponentAction.installedOnDevice && (
                <button
                  className="btn-secondary danger"
                  type="button"
                  onClick={() => confirmComponentAction("device-only")}
                  disabled={componentActionPending}
                >
                  <Unplug size={15} />
                  {componentActionPending ? "处理中…" : "仅从设备删除"}
                </button>
              )}
              {pendingComponentAction.isLocal && (
                <button
                  className="btn-ghost danger"
                  type="button"
                  onClick={() => confirmComponentAction("delete-library")}
                  disabled={componentActionPending}
                >
                  <Trash2 size={15} />
                  {componentActionPending
                    ? "处理中…"
                    : pendingComponentAction.installedOnDevice
                      ? "移除设备并回收本机源"
                      : "移入本机回收站"}
                </button>
              )}
            </div>
          </section>
        </div>
      )}

      {createDrawerOpen && (
        <CreateComponentDrawer
          onClose={() => setCreateDrawerOpen(false)}
          authoring={authoring}
          handleBuildProject={handleBuildProject}
          projectBuilding={projectBuilding}
          componentLibraryLoading={componentLibraryLoading}
          refreshComponentLibrary={refreshComponentLibrary}
        />
      )}
      </div>
    </PageShell>
    </ProgramBackgroundProvider>
  );
}

function CreateNewCard({ onClick }) {
  return (
    <button
      type="button"
      data-card-surface="" className="candidate-card candidate-card--create"
      onClick={onClick}
    >
      <div className="candidate-card__preview candidate-card__preview--create">
        <Plus size={28} aria-hidden="true" />
      </div>
      <div className="candidate-card__body">
        <header className="candidate-card__head">
          <strong className="candidate-card__name">新建组件</strong>
        </header>
        <p className="candidate-card__goal">在当前 Agent 对话调用 petui，发布完成后会自动出现。</p>
      </div>
    </button>
  );
}

function InstallDialog({busy,onClose,children}){
  const ref=useDialogFocus(onClose,busy);
  return <div ref={ref} tabIndex={-1} className="component-replace-modal" role="dialog" aria-modal="true" aria-label="同步到设备">{children}</div>;
}

function AudioSyncPendingModal({ pending, onCancel, onRetry }) {
  const ref = useDialogFocus(onCancel, false, Boolean(pending));
  return (
    <div className="modal-backdrop" onClick={onCancel}>
      <section
        ref={ref}
        tabIndex={-1}
        className="modal-card component-action-confirm"
        role="dialog"
        aria-modal="true"
        aria-label="停止播放后同步"
        onClick={(event) => event.stopPropagation()}
      >
        <h2>停止播放后同步</h2>
        <p role="status">{pending.message}</p>
        <p>请在电台/播放器中停止播放；若正在录音或实时语音，请先结束。这里不会自动停止语音，也尚未发送组件安装事务。</p>
        <div className="modal-actions">
          <button className="btn-secondary" type="button" onClick={onCancel}>取消</button>
          <button className="btn-primary" type="button" onClick={onRetry}>已停止，重新检查并同步</button>
        </div>
      </section>
    </div>
  );
}

function CreateComponentDrawer({
  onClose,
  authoring,
  handleBuildProject,
  projectBuilding,
  componentLibraryLoading,
  refreshComponentLibrary,
}) {
  const [invocationCopied, setInvocationCopied] = useState(false);
  const [copyError,setCopyError]=useState('');
  const drawerRef=useDialogFocus(onClose,projectBuilding);
  const invocationExample = [
    "请使用 PetUI（支持技能指令时用 $petui）制作一个桌搭子组件：<用一句话描述用途或玩法>。",
    "先给我看 640×480 UI，确认后再实现。简单组件展示首屏和主操作，复杂组件按需补关键状态。构建后试玩主操作，按需检查实际键位、动效和依赖真机的功能。",
    "控件写动作名，键位提示跟随实际绑定。用真实运行画面做最终封面，交付 .hachiapp，用 petui publish 发布到本地组件库，并说明怎么用。",
    "发布前检查是否需要配套音效：需要时先让我用一句话说明风格和触发场景，再生成并配上音效；内置配套音效合计不超过30KB。适合联网播放的音频也可使用URL。",
    `PetUI Skill：${authoring.skillPath || "用户目录下的 .agents/skills/petui"}`,
    `使用 Pet Manager 提供的命令构建，工具入口：${authoring.command || "用户目录下的 .claw-pet/authoring/petui（Windows 使用 petui.cmd）"}`,
  ].join("\n");

  async function copyInvocationExample() {
    try {
      await navigator.clipboard.writeText(invocationExample);
      setCopyError('');
      setInvocationCopied(true);
      window.setTimeout(() => setInvocationCopied(false), 1800);
    } catch (error) {
      console.warn("[ComponentCenter] copy petui invocation failed", error);
      setCopyError('复制失败，请手动选择下方示例文字复制。');
    }
  }

  return (
    <div
      className="component-center-drawer-backdrop"
      role="presentation"
      onClick={()=>{if(!projectBuilding)onClose();}}
    >
      <aside
        ref={drawerRef}
        className="component-center-drawer"
        role="dialog"
        aria-modal="true"
        aria-label="创建组件"
        onClick={(event) => event.stopPropagation()}
      >
        <header className="component-center-drawer__head">
          <div>
            <h2>创建组件</h2>
            <p>用任意 Agent 描述需求，也可以直接构建已有源码。构建通过后可在组件详情里试玩。</p>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={onClose}
            disabled={projectBuilding}
            aria-label="关闭抽屉"
          >
            <X size={16} />
          </button>
        </header>

        <p className="component-tool-result__title" role={authoring.phase === "error" ? "alert" : "status"}>
          {authoring.phase === "ready" ? "PetUI 命令已就绪"
            : authoring.phase === "error" ? `创作环境暂不可用：${authoring.error}`
            : "正在同步 PetUI 创作技能…"}
        </p>
        {authoring.skillWarnings?.length > 0 && (
          <ul aria-label="Agent 技能同步问题">
            {authoring.skillWarnings.map((warning) => <li key={warning}>{warning}</li>)}
          </ul>
        )}

        <article className="component-tool-card component-tool-card--generate">
          <header>
            <span className="component-tool-eyebrow">在 Agent 中创作</span>
            <h3>打开你正在使用的 Agent</h3>
            <p>用一句话告诉你的 Agent 想做什么。也可以补充喜欢的画风、参考图或操作方式。</p>
          </header>
          <code className="component-petui-invocation">{invocationExample}</code>
          {copyError&&<p role="alert">{copyError}</p>}
          <button className="btn-secondary" type="button" onClick={copyInvocationExample}>
            <Clipboard size={15} />
            {invocationCopied ? "已复制" : "复制调用示例"}
          </button>
        </article>

        <article className="component-tool-card component-tool-card--refresh">
          <header>
            <h3>已有项目源码</h3>
            <p>选择含有 package 文件夹的项目。WASM 项目在同一层提供 app.c。</p>
          </header>
          <button className="btn-secondary" type="button" onClick={handleBuildProject}
            disabled={projectBuilding}>
            {projectBuilding ? "正在构建…" : "构建并试玩"}
          </button>
          <button className="btn-secondary" type="button" onClick={refreshComponentLibrary}
            disabled={componentLibraryLoading}>
            <RefreshCw size={15} />
            {componentLibraryLoading ? "刷新中…" : "刷新组件库"}
          </button>
        </article>
      </aside>
    </div>
  );
}

function ComponentPreviewLoading({ onClose }) {
  const ref = useDialogFocus(onClose, false);
  return <div ref={ref} tabIndex={-1} className="component-replace-modal" role="dialog" aria-modal="true" aria-label="组件预览">
    <p role="status">正在加载组件预览…</p>
    <button type="button" className="btn btn-secondary" onClick={onClose}>关闭</button>
  </div>;
}
