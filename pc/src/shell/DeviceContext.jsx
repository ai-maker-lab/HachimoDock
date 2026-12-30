/**
 * [Input] children tree consuming useDeviceContext; Tauri invoke/listen for verified P4 USB status, appearance sync progress, manual serial rescan, bindings, and agents; lib helpers for appearance/agent storage.
 * [Output] Shared device state with verified USB priority and authenticated Wi-Fi reachability, current Agent selection and appearance, and explicit Agent follow over the active transport. Appearance transfers use the active supported transport.
 *          Verified USB hot-plug reconciles existing bindings without creating new ones.
 *          Device appearance reads are scoped to a live connection and rechecked before deletion.
 *          Saved-persona events refresh the current target immediately; every conversation start reads fresh disk settings.
 *          Current-key usage help is published by the dashboard and consumed across setup surfaces.
 *          Agent changes check the live device route and share Bridge restarts with voice recovery.
 *          USB and Wi-Fi deletion recheck the observed pack, board, connection and boot before any reset or local removal.
 * [Pos] component node in pc/src/shell
 * [Sync] If this file changes, update `pc/src/.folder.md`.
 */

import { reserveAppearance } from "../lib/appearance-jobs.js";
import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { ensureBridgeRuntime } from "../lib/bridge-runtime.js";
import { isFirmwareUpdating, useFirmwareUpdating } from "../lib/firmware-progress.js";
import { boundedLanRead, LAN_AGENT_PAIRING_UPDATED, readRealtimeWifiBoard } from "../dashboard/lanAgentPairing.js";
import { buildUsageHelp } from "../lib/usage-help.js";
import { realtimeStartFailure } from "../lib/realtime-press.js";
import { useOptionalToast } from "./ToastStack.jsx";
import { listen } from "@tauri-apps/api/event";
import {
  pickFirstDetectedAgentId,
  FIXED_AGENT_OPTIONS,
  channelLabelForId,
  loadAgentAppearanceMap,
  loadEnabledAgents,
  normalizeDetectedAgents,
  saveEnabledAgents,
} from "../lib/agent-appearance-config.js";
import {
  ACTIVE_APPEARANCE_KEY,
  readActiveAppearanceId,
  applyDesktopPetAssignment,
  appearanceConfirmationRequired,
  createDesktopPetIntentId,
  APPEARANCE_SYNC_CANCELLED_MESSAGE,
  FOLLOW_ASSIGNMENT_BUSY_MESSAGE,
} from "../lib/desktop-pet-assignment.js";
import { APPEARANCE_RETRY_STALE_MESSAGE, appearanceRetryMatches } from "../lib/appearance-switch-retry.js";
import { fetchAgentBusStatus, fetchAgentSessions } from "../lib/agent-bus-client.js";
import { agentFollowSnapshot, dispatchFollowSwitch, ensureFollowQueueRuntime, followRouteKey, freshNavigation, listenUsbNavigation, updateFollowQueue, workbuddyFollowSnapshot } from "../lib/follow-queue.js";
import { wifiAppearanceProgress } from "../lib/appearance-delivery.js";
import { listAppearances } from "../lib/appearance-store.js";
import { BUILTIN_TERRIER_APPEARANCE_ID } from "../lib/builtin-appearances.js";
import { PERSONA_VOICE_UPDATED_EVENT, withAppearancePersona } from "../lib/persona-voice.js";
import { componentPetVoice, createComponentVoiceSync } from "../lib/component-pet-voice.js";
import {
  readActiveComponentForTarget,
  readConfiguredComponentSshHost,
} from "../lib/active-component-store.js";
import {
  deriveCurrentDisplay,
  deriveDeviceReachability,
  normalizeUsbStatusPayload,
  pairedWifiTarget,
  pairedWifiTargetsEqual,
  createDeviceSnapshotSink,
  routedWifi,
  appearanceObservation, readAppearanceWhenReady,
} from "./DeviceContext.pure.js";

export { deriveCurrentDisplay };
import { createStatusReconciler, mergeStatus, mergeStopResult } from "../lib/status-reconciler.js";

const EMPTY_APPEARANCE_SYNC = {
  pending: false,
  cancelling: false,
  progress: null,
  agentId: "",
  appearanceId: "",
  appearanceName: "",
};

const AGENT_SCAN_FOCUS_STALE_MS = 5 * 60_000;
const WIFI_STATUS_POLL_MS = 5_000;
const WIFI_STATUS_HIDDEN_POLL_TICKS = 3;
const WIFI_STATUS_HIDDEN_POLL_MS = WIFI_STATUS_HIDDEN_POLL_TICKS * WIFI_STATUS_POLL_MS;
const WIFI_STATUS_STALE_MS = 3 * WIFI_STATUS_POLL_MS;
const USB_STATUS_POLL_MS = 3_000;
const USB_STATUS_SLOW_WARNING_MS = 10_000;

export const DeviceContext = createContext(null);
const EMPTY_USAGE_HELP = buildUsageHelp();

function bridgeEnabledAgents(profile) {
  const enabled = Array.isArray(profile?.enabledAgents)
    ? profile.enabledAgents.map((id) => String(id || "").trim()).filter(Boolean)
    : [];
  if (enabled.length > 0) return new Set(enabled);
  const selectedAgentId = String(profile?.selectedAgentId || "").trim();
  return selectedAgentId ? new Set([selectedAgentId]) : null;
}

export function DeviceContextProvider({ binding: bindingProp, onBindingChange, children }) {
  const [usageHelp, setUsageHelp] = useState(EMPTY_USAGE_HELP);
  const [binding, setBindingState] = useState(bindingProp || null);
  useEffect(() => setBindingState(bindingProp || null), [bindingProp]);
  useEffect(() => { if (!binding) setUsageHelp(EMPTY_USAGE_HELP); }, [binding]);

  const [direct, setUsb] = useState({ connected: false, portName: "", boardDeviceId: "" });
  const [deviceRoute, setDeviceRoute] = useState(null);
  const acceptSnapshot = useMemo(() => createDeviceSnapshotSink(setUsb, setDeviceRoute), []);
  const [wifiStatus, setWifiStatus] = useState(null);
  const [wifiPairing, setWifiPairing] = useState(undefined);
  const [wifiSettingsOpen, setWifiSettingsOpen] = useState(false);
  const [snapshotError, setWifiReadError] = useState("");
  const wifiRefresh = useRef(null);
  const wired = direct.connected && direct.transport !== "ble";
  const wifiRoute = wired ? JSON.stringify([direct.boardDeviceId, direct.connectionId, direct.bootId]) : "lan";
  const watchWifi = !wired || wifiSettingsOpen;
  const [observedRoute, setObservedRoute] = useState(null);
  const readWifiStatus = useCallback(async (fresh = false) => {
    const status = await wifiRefresh.current?.(fresh);
    if (!status) throw new Error("无法读取 Wi-Fi 设备状态，请确认设备在线。");
    return status;
  }, []);
  const pairedStatus = observedRoute === wifiRoute ? wifiStatus : null;
  const wifiReadError = observedRoute === wifiRoute ? snapshotError : "";
  const usb = direct;
  const wifi = direct.connected ? null : routedWifi(deviceRoute, pairedStatus);
  const { deviceOnline, onlineBoardDeviceId } = useMemo(
    () => deriveDeviceReachability({ usb, wifi }),
    [usb, wifi],
  );
  const activeBoardDeviceId = onlineBoardDeviceId || binding?.boardDeviceId || "";
  const realtimeWifiReady = Boolean(wifi && !wifi.usbActive && wifiStatus?.wirelessRealtime && wifiStatus?.controlTrusted);
  const [observedAppearance, setObservedAppearance] = useState(null);
  const [appearances, setAppearances] = useState([]);
  const [appearanceId, setAppearanceId] = useState(readActiveAppearanceId);
  const confirmAppearance = useCallback((id) => {
    setAppearanceId(id);
    try { localStorage.setItem(ACTIVE_APPEARANCE_KEY, id); } catch {}
  }, []);
  const [enabledAgents, setEnabledAgents] = useState(() => new Set());
  const [activeAgentId, setActiveAgentId] = useState("");
  const [pendingFollow, setPendingFollow] = useState(null);
  const profileWrites = useRef(Promise.resolve());
  const currentSources = useRef({ enabledAgents, activeAgentId });
  const [agentOptions, setAgentOptions] = useState(() =>
    FIXED_AGENT_OPTIONS.map((agent) => ({ ...agent, detected: false })),
  );
  const [agentScan, setAgentScan] = useState({
    pending: false,
    scannedAt: 0,
    detectedCount: 0,
    error: "",
  });
  const agentScanRequestRef = useRef(null);
  const lastAgentScanAttemptAtRef = useRef(0);
  const [activeComponentRevision, setActiveComponentRevision] = useState(0);
  const currentComponentTarget = useMemo(() => {
    const usbBoardDeviceId = String(usb.boardDeviceId || "").trim();
    if (usb.connected && usbBoardDeviceId) {
      return { transport: "usb", boardDeviceId: usbBoardDeviceId };
    }
    if (wifi) return { transport: "usb", boardDeviceId: wifi.boardDeviceId };
    const sshHost = readConfiguredComponentSshHost();
    if (sshHost) return { transport: "ssh", sshHost };
    const rememberedBoardDeviceId = String(binding?.boardDeviceId || "").trim();
    return rememberedBoardDeviceId
      ? { transport: "usb", boardDeviceId: rememberedBoardDeviceId }
      : null;
  }, [
    binding?.boardDeviceId,
    usb.boardDeviceId,
    usb.connected,
    wifi,
  ]);
  const currentComponent = useMemo(
    () => readActiveComponentForTarget(currentComponentTarget),
    [activeComponentRevision, currentComponentTarget],
  );
  const [appearanceSync, setAppearanceSync] = useState(EMPTY_APPEARANCE_SYNC);
  // One settled-switch result, published even when the switch outlives the dashboard
  // that started it. It only carries device-confirmed success or an explicit failure;
  // cancellations and superseded clicks stay inline. Session-scoped: it restarts with
  // the provider, so a new session never toasts the previous one's outcome.
  const [appearanceSettled, setAppearanceSettled] = useState(null);
  const appearanceSettledSeqRef = useRef(0);
  const publishAppearanceSettled = useCallback((result) => {
    const owner = appearanceAssignmentOwnerRef.current;
    if (!owner || owner.published) return;
    owner.published = true;
    setAppearanceSettled({ ...result, seq: ++appearanceSettledSeqRef.current,
      boardDeviceId: owner.boardDeviceId, connectionId: owner.connectionId || "", bootId: owner.bootId,
      requestId: owner.requestId, handledInline: Boolean(owner.inline?.()) });
  }, []);
  const acknowledgeAppearanceSettled = useCallback((seq) => {
    setAppearanceSettled((current) => {
      if (!current) return null;
      if (seq === undefined || current.seq === seq) return null;
      return current;
    });
  }, []);
  const [appearanceRecovery, setAppearanceRecovery] = useState(null);
  const appearanceSyncTokenRef = useRef(0);
  const appearanceAssignmentOwnerRef = useRef(null);
  // The most recent explicit switch intent. It lets a failed switch's retry entry
  // run only while that exact device, connection and boot are still the ones the
  // user was switching on; a stale retry is refused instead of mutating a new session.
  const appearanceRetryIntentRef = useRef(null);
  const appearanceUsbRef = useRef(usb);
  appearanceUsbRef.current = usb;
  useEffect(() => () => { appearanceAssignmentOwnerRef.current = null; }, []);
  // 「当前形象」以设备实际 active pack 为权威（2026-12-02）：任何会改动设备形象
  // 的同步（包括非本窗口发起的批量同步）都会让本地记录过期，因此在连接落定、
  // 任意同步静默后做只读观察并跟随设备。只读、不重放、同步进行中不执行。
  const appearanceReconcileTimerRef = useRef(null);
  const route = usb.connected ? usb : wifi;
  const firmwareUpdating = useFirmwareUpdating();
  const appearanceScope = !firmwareUpdating && route?.boardDeviceId && (usb.connected || wifi?.controlTrusted && wifi?.appearanceCapacity && !wifi.usbActive)
    ? JSON.stringify([usb.connected ? "usb" : "wifi", route.boardDeviceId, route.bootId, route.connectionId])
    : "";
  const observationScopeRef = useRef("");
  observationScopeRef.current = appearanceScope;
  const pendingObservationRef = useRef(null);
  const reconcileAppearanceFromDevice = useCallback(async ({ fresh = false } = {}) => {
    const scope = observationScopeRef.current;
    if (isFirmwareUpdating() || !scope || appearanceAssignmentOwnerRef.current) return;
    if (pendingObservationRef.current?.scope === scope) {
      if (!fresh) return pendingObservationRef.current.promise;
      await pendingObservationRef.current.promise;
      if (isFirmwareUpdating() || scope !== observationScopeRef.current || pendingObservationRef.current || appearanceAssignmentOwnerRef.current) return;
    }
    clearTimeout(appearanceReconcileTimerRef.current);
    const [transport, boardDeviceId, bootId] = JSON.parse(scope);
    const generation = appearanceSyncTokenRef.current;
    const observationRequest = { scope };
    pendingObservationRef.current = observationRequest;
    const current = () => pendingObservationRef.current === observationRequest &&
      scope === observationScopeRef.current && generation === appearanceSyncTokenRef.current &&
      !isFirmwareUpdating() && !appearanceAssignmentOwnerRef.current;
    const read = () => transport === "usb"
      ? invoke("usb_query_active_appearance", { expectedBoardDeviceId: boardDeviceId })
      : invoke("lan_query_active_appearance", { boardDeviceId, bootId });
    observationRequest.promise = readAppearanceWhenReady(read, current).then(observation => {
      if (!current()) return;
      const target = appearanceObservation(scope, observation);
      setObservedAppearance(target);
      if (target.appearanceId && target.appearanceId !== readActiveAppearanceId()) confirmAppearance(target.appearanceId);
      return target;
    }).catch(error => {
      if (!current()) return;
      const reason = String(error?.code || error?.message || error);
      const status = reason === "appearance_recovery_requires_firmware_update" ? "unsupported"
        : /^(appearance_recovery_(busy|waiting_quiescence)|usb_busy)$/.test(reason) ? "busy" : "failed";
      setObservedAppearance({ scope, status });
    });
    try {
      return await observationRequest.promise;
    } finally {
      if (pendingObservationRef.current === observationRequest) pendingObservationRef.current = null;
    }
  }, [confirmAppearance]);
  // A cached pack may belong to a previous boot. Refresh the display as a
  // side effect, but never reinterpret the destructive choice on that basis.
  const verifyAppearanceForDeletion = useCallback(async (expectedId, expectedProof) => {
    const generation = appearanceSyncTokenRef.current;
    const unchanged = () => !isFirmwareUpdating() && appearanceScope === observationScopeRef.current &&
      generation === appearanceSyncTokenRef.current && !appearanceAssignmentOwnerRef.current;
    if (!unchanged()) throw new Error("设备正在切换，请稍后重新确认删除。");
    if (!usb.connected && !wifi?.appearanceCapacity && expectedProof === "offline") {
      const live = await invoke("usb_get_status");
      if (live?.connected !== false || !unchanged()) throw new Error("设备连接已变化，请重新确认删除。");
      return;
    }
    if (!appearanceScope || (!usb.connected && (!wifi?.controlTrusted || wifi.usbActive))) {
      throw new Error("无法核对设备当前形象，请通过 USB 连接或授权 Wi-Fi 控制后重试。");
    }
    const observed = await reconcileAppearanceFromDevice({ fresh: true });
    if (!observed?.proof || !unchanged()) {
      throw new Error("未能确认设备当前形象与本地素材包完全匹配，已保留本地素材。请检查连接或重新同步后重试。");
    }
    if (observed.appearanceId !== expectedId || observed.proof !== expectedProof) {
      throw new Error("设备连接或当前形象已变化，请核对后重新确认删除。");
    }
    const { transport, boardDeviceId, bootId, connectionId } = observed;
    return { transport, boardDeviceId, bootId, connectionId };
  }, [usb.connected, wifi, appearanceScope, reconcileAppearanceFromDevice]);

  const scheduleAppearanceReconcile = useCallback((delayMs = 1500) => {
    if (appearanceReconcileTimerRef.current) clearTimeout(appearanceReconcileTimerRef.current);
    appearanceReconcileTimerRef.current = setTimeout(() => {
      appearanceReconcileTimerRef.current = null;
      void reconcileAppearanceFromDevice();
    }, delayMs);
  }, [reconcileAppearanceFromDevice]);
  useEffect(() => () => {
    if (appearanceReconcileTimerRef.current) clearTimeout(appearanceReconcileTimerRef.current);
  }, []);
  // 连接代次（板卡+boot+连接 ID）落定后对账一次。
  useEffect(() => {
    observationScopeRef.current = appearanceScope;
    setObservedAppearance(null);
    if (appearanceScope) scheduleAppearanceReconcile(2500);
    return () => {
      clearTimeout(appearanceReconcileTimerRef.current);
      observationScopeRef.current = "";
      pendingObservationRef.current = null;
    };
  }, [appearanceScope, scheduleAppearanceReconcile]);
  // 任意 USB 形象同步（含批量、非本窗口发起）进入静默期后对账一次。
  useEffect(() => {
    let unlisten = null;
    let disposed = false;
    listen("usb-sync-progress", () => {
      pendingObservationRef.current = null;
      setObservedAppearance(null);
      scheduleAppearanceReconcile(10000);
    })
      .then((stop) => {
        if (disposed) { try { stop(); } catch { /* already gone */ } } else { unlisten = stop; }
      })
      .catch(() => {});
    return () => {
      disposed = true;
      try { unlisten?.(); } catch { /* keep the reconciliation result */ }
    };
  }, [scheduleAppearanceReconcile]);
  // 实时对话（2026-09-18）：Rust 持有会话，这里只镜像状态并把板端按键请求解析成当前形象。
  const [realtimeChat, setRealtimeChat] = useState({ active: false, state: "idle", error: "", reason: "" });
  const realtimeReconcilerRef = useRef(null);

  // --- USB status poll (3s) + event hints; Rust owns serial auto-connect. ---
  useEffect(() => {
    let cancelled = false;
    let inFlight = false;
    let slowWarningTimer = null;
    let refreshPending = false;
    let revision = 0;
    const unlisteners = [];
    const check = async () => {
      if (cancelled || inFlight) return;
      inFlight = true;
      const startedAt = revision;
      slowWarningTimer = setTimeout(() => {
        console.warn("[DeviceContext] local device snapshot is taking longer than expected");
      }, USB_STATUS_SLOW_WARNING_MS);
      try {
        const snapshot = await invoke("device_connection_snapshot", { refreshWifi: false });
        if (cancelled || startedAt !== revision) return;
        acceptSnapshot(snapshot);
      } catch (err) {
        if (cancelled) return;
        console.warn("[DeviceContext] local device snapshot failed", err);
      } finally {
        if (slowWarningTimer) clearTimeout(slowWarningTimer);
        slowWarningTimer = null;
        inFlight = false;
        if (!cancelled && refreshPending) {
          refreshPending = false;
          void check();
        }
      }
    };
    const requestRefresh = () => {
      if (cancelled) return;
      // A hint invalidates an older read, never authorizes connection/identity.
      revision += 1;
      refreshPending = true;
      if (!inFlight) {
        refreshPending = false;
        void check();
      }
    };
    const retainListener = (stop) => {
      if (cancelled) stop();
      else unlisteners.push(stop);
    };
    listen("usb-message", (event) => {
      const topic = event?.payload?.topic;
      if (topic === "hello" || topic === "availability") requestRefresh();
    }).then((stop) => {
      retainListener(stop);
      // Recover a status change between the initial query and subscription.
      requestRefresh();
    }).catch(() => {});
    listen("usb-disconnected", requestRefresh).then(retainListener).catch(() => {});
    const onVisibilityRefresh = () => {
      if (typeof document !== "undefined" && document.visibilityState !== "hidden") requestRefresh();
    };
    if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
      window.addEventListener("focus", requestRefresh);
    }
    if (typeof document !== "undefined" && typeof document.addEventListener === "function") {
      document.addEventListener("visibilitychange", onVisibilityRefresh);
    }
    check();
    const id = setInterval(() => {
      if (typeof document !== "undefined" && document.hidden) return;
      check();
    }, USB_STATUS_POLL_MS);
    return () => {
      cancelled = true;
      revision += 1;
      refreshPending = false;
      clearInterval(id);
      if (typeof window !== "undefined" && typeof window.removeEventListener === "function") {
        window.removeEventListener("focus", requestRefresh);
      }
      if (typeof document !== "undefined" && typeof document.removeEventListener === "function") {
        document.removeEventListener("visibilitychange", onVisibilityRefresh);
      }
      if (slowWarningTimer) clearTimeout(slowWarningTimer);
      unlisteners.forEach((stop) => { try { stop(); } catch { /* already closed */ } });
    };
  }, [acceptSnapshot]);

  useEffect(() => {
    if (!watchWifi) {
      setWifiStatus(null);
      setWifiReadError("");
      return;
    }
    const reconciler = createStatusReconciler();
    let verifiedAt = null;
    let lastPollAt = null;
    let hiddenTicks = 0;
    let appliedFrame = null;
    const refreshWifi = async (fresh = false) => {
      // Also runs on focus after system sleep, when interval callbacks may have paused.
      // Keep the existing wifiStatus while the fresh snapshot is in flight so returning
      // from background/sleep never triggers a synthetic disconnect wipe mid-TTS.
      const stale = (verifiedAt !== null && Date.now() - verifiedAt >= WIFI_STATUS_STALE_MS)
        || (lastPollAt !== null && Date.now() - lastPollAt >= WIFI_STATUS_STALE_MS);
      if (stale) verifiedAt = null;
      if (fresh === true || stale) reconciler.invalidate({ replaceTarget: true });
      lastPollAt = Date.now();
      hiddenTicks = 0;
      const snapshot = await reconciler.poll(
        () => boundedLanRead(invoke("device_connection_snapshot", { refreshWifi: true }), "Wi-Fi 状态读取超时，请刷新重试。")
          .catch(error => ({ readError: error?.message || String(error) })),
        (frame) => {
          if (!frame.readError && !acceptSnapshot(frame)) return;
          appliedFrame = frame;
          const { address, status, error } = frame.lan || { address: false, status: null, error: frame.readError };
          const target = status && pairedWifiTarget(status);
          verifiedAt = target ? Date.now() : null;
          setObservedRoute(wifiRoute);
          setWifiReadError(error || (address && !target ? "尚未取得设备的在线状态，请确认双方在同一局域网后刷新。" : ""));
          if (address === false) setWifiPairing(previous => previous || false);
          else setWifiPairing(address);
          setWifiStatus(previous => pairedWifiTargetsEqual(previous, target) ? previous : target);
        },
      );
      // A manual caller sharing this poll must not receive a discarded frame.
      return snapshot && snapshot === appliedFrame ? pairedWifiTarget(snapshot.lan?.status) : null;
    };
    const onPairingChange = event => {
      verifiedAt = null;
      reconciler.invalidate({ replaceTarget: true });
      setWifiPairing(event.detail);
      setWifiReadError("");
      setWifiStatus(null);
      void refreshWifi();
    };
    const onVisibilityRefresh = () => {
      if (typeof document !== "undefined" && !document.hidden) void refreshWifi();
    };
    wifiRefresh.current = refreshWifi;
    void refreshWifi();
    let disposeNavigation;
    let disposed = false;
    listen("lan-navigation-changed", () => { if (!disposed) void refreshWifi(true); })
      .then(stop => { if (disposed) stop(); else disposeNavigation = stop; }).catch(() => {});
    const timer = setInterval(() => {
      if (typeof document !== "undefined" && document.hidden) {
        hiddenTicks += 1;
        const elapsed = lastPollAt === null ? WIFI_STATUS_HIDDEN_POLL_MS : Date.now() - lastPollAt;
        if (hiddenTicks < WIFI_STATUS_HIDDEN_POLL_TICKS && elapsed < WIFI_STATUS_HIDDEN_POLL_MS) return;
      }
      hiddenTicks = 0;
      void refreshWifi();
    }, WIFI_STATUS_POLL_MS);
    window.addEventListener(LAN_AGENT_PAIRING_UPDATED, onPairingChange);
    window.addEventListener("focus", refreshWifi);
    if (typeof document !== "undefined" && typeof document.addEventListener === "function") {
      document.addEventListener("visibilitychange", onVisibilityRefresh);
    }
    return () => {
      reconciler.dispose();
      disposed = true;
      disposeNavigation?.();
      wifiRefresh.current = null;
      clearInterval(timer);
      window.removeEventListener(LAN_AGENT_PAIRING_UPDATED, onPairingChange);
      window.removeEventListener("focus", refreshWifi);
      if (typeof document !== "undefined" && typeof document.removeEventListener === "function") {
        document.removeEventListener("visibilitychange", onVisibilityRefresh);
      }
    };
  }, [watchWifi, wifiRoute, acceptSnapshot]);

  // --- Initial: load bridge profile, detect agents, list appearances ---
  const loadAppearancesData = useCallback(async ({ force = false, throwOnError = false } = {}) => {
    try {
      const records = await listAppearances({ force });
      setAppearances(records);

      return records;
    } catch (err) {
      console.warn("[DeviceContext] listAppearances failed", err);
      if (throwOnError) throw err;
      return [];
    }
  }, []);

  const refreshAppearances = useCallback(
    (options) => loadAppearancesData({ force: true, throwOnError: options?.throwOnError }),
    [loadAppearancesData],
  );

  // This reader is invoked inside the same serialized operation on recovery.
  const readBridgeSelection = useCallback(async (detected = []) => {
    let profile = await invoke("load_bridge_profile");
    const pendingFollow = profile?.pendingFollow || null;
    setPendingFollow(pendingFollow);
    currentSources.current = { ...currentSources.current, pendingFollow };
    let bridgeEnabled = bridgeEnabledAgents(profile);
    const needsInitialSelection = !bridgeEnabled;
    if (needsInitialSelection && !profile?.pendingFollow) {
      const legacy = [...(loadEnabledAgents() || [])].slice(0, 3);
      const first = pickFirstDetectedAgentId(detected, "codex");
      const queue = legacy.length ? legacy : first ? [first] : [];
      if (!queue.length) return;
      profile = await invoke("save_agent_selection", { onlyIfUnset: true,
        input: { enabledAgents: queue, selectedAgentId: queue[0] } });
      bridgeEnabled = bridgeEnabledAgents(profile);
    }
    if (!bridgeEnabled) return profile;
    const selected = profile.selectedAgentId || [...bridgeEnabled][0];
    currentSources.current = { enabledAgents: bridgeEnabled, activeAgentId: selected, pendingFollow };
    setEnabledAgents(bridgeEnabled);
    setActiveAgentId(selected);
    saveEnabledAgents(bridgeEnabled);
    if (needsInitialSelection) {
      await ensureBridgeRuntime({ forceRestart: true });
    }
    if (!readActiveAppearanceId()) {
      const legacy = loadAgentAppearanceMap(await listAppearances());
      confirmAppearance(legacy[selected] || BUILTIN_TERRIER_APPEARANCE_ID);
    }
    return profile;
  }, [confirmAppearance]);

  const loadBridgeSelection = useCallback((detected = []) => {
    const read = profileWrites.current.then(() => readBridgeSelection(detected));
    profileWrites.current = read.catch(() => {});
    return read;
  }, [readBridgeSelection]);

  const refreshAgents = useCallback(async () => {
    if (agentScanRequestRef.current) return agentScanRequestRef.current;

    setAgentScan((current) => ({ ...current, pending: true, error: "" }));
    const request = (async () => {
      try {
        const res = await invoke("detect_local_agents");
        const next = normalizeDetectedAgents(res?.agents || []);
        const scannedAt = Number(res?.scannedAt || res?.scanned_at) || Date.now();
        setAgentOptions(next);
        setAgentScan({
          pending: false,
          scannedAt,
          detectedCount: next.filter((agent) => agent.detected).length,
          error: "",
        });
        await loadBridgeSelection(next);
        return next;
      } catch (err) {
        const message = err?.message || String(err);
        setAgentScan((current) => ({
          ...current,
          pending: false,
          error: message,
        }));
        console.warn("[DeviceContext] detect_local_agents failed", err);
        throw err;
      } finally {
        lastAgentScanAttemptAtRef.current = Date.now();
      }
    })();

    agentScanRequestRef.current = request;
    try {
      return await request;
    } finally {
      if (agentScanRequestRef.current === request) {
        agentScanRequestRef.current = null;
      }
    }
  }, [loadBridgeSelection]);

  useEffect(() => {
    void loadAppearancesData();
    loadBridgeSelection().catch(error => console.warn("[DeviceContext] load_bridge_profile failed", error));
    refreshAgents().catch(() => null);
  }, [loadAppearancesData, loadBridgeSelection, refreshAgents]);

  useEffect(() => {
    const refreshIfStale = () => {
      if (document.visibilityState === "hidden") return;
      const elapsed = Date.now() - lastAgentScanAttemptAtRef.current;
      if (elapsed < AGENT_SCAN_FOCUS_STALE_MS) return;
      refreshAgents().catch(() => null);
    };

    window.addEventListener("focus", refreshIfStale);
    document.addEventListener("visibilitychange", refreshIfStale);
    return () => {
      window.removeEventListener("focus", refreshIfStale);
      document.removeEventListener("visibilitychange", refreshIfStale);
    };
  }, [refreshAgents]);

  // --- Active component updates ---
  // `storage` event fires natively for cross-tab writes. Same-tab writers
  // (e.g. ComponentCenter in Plan 4) must `window.dispatchEvent(new Event("storage"))`
  // after `localStorage.setItem("pet-manager:active-component", ...)` to wake this
  // listener — the native event is cross-tab only.
  useEffect(() => {
    const handler = () => setActiveComponentRevision((revision) => revision + 1);
    window.addEventListener("storage", handler);
    return () => window.removeEventListener("storage", handler);
  }, []);

  const refresh = useCallback(async () => {
    await Promise.all([
      refreshAppearances(),
      refreshAgents().catch(() => null),
    ]);
  }, [refreshAgents, refreshAppearances]);

  const getAppearanceSerialResetRequired = useCallback((expectedBoardDeviceId) => (
    invoke("usb_appearance_serial_reset_required", { expectedBoardDeviceId })
  ), []);

  const recoverAppearanceSerial = useCallback(async (expectedBoardDeviceId) => {
    const status = normalizeUsbStatusPayload(await invoke("usb_recover_appearance_serial", { expectedBoardDeviceId }));
    setUsb(status);
    return status;
  }, []);

  const rescanUsbDevices = useCallback(async () => {
    if (isFirmwareUpdating()) return null;
    // Rescan refreshes the current link. Only setup explicitly changes ports.
    const readStatus = async () => normalizeUsbStatusPayload(await invoke("usb_get_status"));
    const healthyUsb = status => status.connected && status.transport === "usb"
      && !status.boardWedged && status.connectionId
      && String(status.boardDeviceId).trim() && String(status.portName).trim();
    const finish = (status, devices) => {
      setUsb(status);
      return { devices, status };
    };
    const initial = await readStatus();
    if (isFirmwareUpdating()) return null;
    if (healthyUsb(initial)) return finish(initial, []);

    const devices = await invoke("usb_scan_devices");
    if (isFirmwareUpdating()) return null;
    const list = Array.isArray(devices) ? devices : [];
    let lastError = null;
    for (const device of list) {
      const portName = device?.portName;
      if (!portName) continue;
      // Auto-connect can win during enumeration or after a failed probe.
      // The native owner rechecks again under its connection guard.
      const current = await readStatus();
      if (isFirmwareUpdating()) return null;
      if (healthyUsb(current)) return finish(current, list);
      try {
        const candidateStatus = normalizeUsbStatusPayload(
          await invoke("usb_connect", { portName, rescanOnly: true }),
        );
        if (isFirmwareUpdating()) return null;
        if (candidateStatus.connected) return finish(candidateStatus, list);
      } catch (error) {
        if (isFirmwareUpdating()) return null;
        if (String(lastError?.message || lastError) !== "appearance_raw_stream_quarantined_no_probe") {
          lastError = error;
        }
        // Guard contention is global. A busy individual port can still be
        // followed by another candidate, as in the offline setup flow.
        const reason = String(error?.code || error?.message || error);
        if (reason === "usb_busy" || reason === "usb_auto_connection_already_active"
            || reason.startsWith("固件升级进行中")) break;
      }
    }
    const nextUsb = await readStatus();
    if (isFirmwareUpdating()) return null;
    const result = finish(nextUsb, list);
    if (!nextUsb.connected && lastError) throw lastError;
    return result;
  }, []);

  const currentDisplay = useMemo(() => {
    const display = deriveCurrentDisplay(
      appearanceId || BUILTIN_TERRIER_APPEARANCE_ID,
      enabledAgents,
      appearances,
      agentOptions,
      activeAgentId,
    );
    if (!usb.connected && !wifi?.appearanceCapacity) return { ...display, appearanceProof: "offline" };
    const observed = appearanceScope && observedAppearance?.scope === appearanceScope ? observedAppearance : null;
    const retained = observed && appearances.find(record => record.id === observed.appearanceId);
    if (retained && observed.proof) return { ...display, appearance: retained, appearanceProof: observed.proof };
    return { ...display, appearance: null, configuredAppearance: retained || display.appearance, appearanceUnverified: true,
      appearanceStatus: !appearanceScope ? "unavailable" : observed?.proof ? "unmatched" : observed?.status || "checking" };
  }, [appearanceId, enabledAgents, appearances, agentOptions, activeAgentId, usb.connected, wifi, appearanceScope, observedAppearance]);
  const deviceConnected = usb.connected;

  const applyWifiDesktopPet = useCallback(async (appearance, intentOptions = {}) => {
    if (wifi?.usbActive) throw new Error("设备尚未就绪，请稍后再更换形象。");
    if (!wifi?.appearanceCapacity) throw new Error("请更新设备固件后再通过 Wi-Fi 更换形象。");
    if (!wifi.controlTrusted) throw new Error("请通过 USB 连接同一台设备一次，授权无线控制后即可通过 Wi-Fi 更换形象。");
    if (!appearance?.id) throw new Error("请选择一个形象。");
    if (appearanceAssignmentOwnerRef.current) throw new Error(FOLLOW_ASSIGNMENT_BUSY_MESSAGE);
    // A retry entry belongs to the session that failed; once the verified Wi-Fi
    // device or boot changed, the entry refuses instead of mutating the new session.
    const retryScope = { transport: "wifi", boardDeviceId: wifi.boardDeviceId, bootId: wifi.bootId };
    if (intentOptions.requireRetryIntent && !appearanceRetryMatches(appearanceRetryIntentRef.current, retryScope)) {
      throw new Error(APPEARANCE_RETRY_STALE_MESSAGE);
    }
    const lease = reserveAppearance(appearance.id, "sync");
    // Any other explicit switch is a new intent and invalidates a leftover retry entry.
    appearanceRetryIntentRef.current = null;
    appearanceSyncTokenRef.current += 1;
    const owner = { boardDeviceId: wifi.boardDeviceId, bootId: wifi.bootId,
      requestId: intentOptions.requestId || createDesktopPetIntentId(),
      inline: intentOptions.inline, cancelRequested: false };
    const scope = observationScopeRef.current;
    const current = () => appearanceAssignmentOwnerRef.current === owner && scope === observationScopeRef.current;
    appearanceAssignmentOwnerRef.current = owner;
    setAppearanceSync({ ...EMPTY_APPEARANCE_SYNC, pending: true,
      appearanceId: appearance.id, appearanceName: appearance.name,
      transport: "wifi", progress: { text: "正在核对本机素材和设备形象槽位…", indeterminate: true } });
    let unlisten;
    let verified = false;
    let notice = "";
    let result = null;
    try {
      unlisten = await listen("wifi-appearance-progress", ({ payload }) => {
        if (appearanceAssignmentOwnerRef.current !== owner || owner.cancelRequested) return;
        const progress = wifiAppearanceProgress(payload, owner);
        if (progress) setAppearanceSync(current => ({ ...current, progress }));
      });
      if (owner.cancelRequested) throw new Error(APPEARANCE_SYNC_CANCELLED_MESSAGE);
      if (!current()) throw new Error(APPEARANCE_RETRY_STALE_MESSAGE);
      owner.submitted = true;
      const outcome = await invoke("lan_sync_appearance", { appearanceId: appearance.id,
        boardDeviceId: owner.boardDeviceId, bootId: owner.bootId, requestId: owner.requestId });
      if (!current()) throw new Error(APPEARANCE_RETRY_STALE_MESSAGE);
      if (!["alreadyActive", "activated", "uploaded"].includes(outcome)) {
        throw new Error("设备形象结果尚未确认。");
      }
      verified = true;
      setObservedAppearance(null);
      confirmAppearance(appearance.id);
      notice = outcome === "alreadyActive" ? `已确认设备正在使用「${appearance.name}」`
        : outcome === "activated" ? `已切换至设备上的「${appearance.name}」`
          : `已通过 Wi-Fi 传输并激活「${appearance.name}」`;
      result = { notice };
      // Success is device-confirmed and must notify even if the starting view is gone.
      publishAppearanceSettled({ ok: true, appearanceId: appearance.id, appearanceName: appearance.name, notice, transport: "wifi" });
    } catch (reason) {
      const error = reason instanceof Error ? reason : new Error(reason?.message || String(reason));
      if (!current()) throw new Error(APPEARANCE_RETRY_STALE_MESSAGE);
      if (!verified) {
        setObservedAppearance(null);
      }
      if (error?.message === APPEARANCE_SYNC_CANCELLED_MESSAGE) {
        error.userCancelled = true;
      } else if (error?.message === FOLLOW_ASSIGNMENT_BUSY_MESSAGE) {
        error.superseded = true;
      } else {
        appearanceRetryIntentRef.current = { ...retryScope, appearanceId: appearance.id };
        error.appearanceName = appearance.name;
        publishAppearanceSettled({
          ok: false,
          appearanceId: appearance.id,
          appearanceName: appearance.name,
          errorMessage: error?.message || String(error),
          transport: "wifi",
        });
      }
      throw error;
    } finally {
      try { unlisten?.(); } catch { /* Keep the device result. */ }
      lease.release();
      if (appearanceAssignmentOwnerRef.current === owner) {
        appearanceAssignmentOwnerRef.current = null;
        setAppearanceSync(EMPTY_APPEARANCE_SYNC);
        scheduleAppearanceReconcile();
      }
    }
    return result;
  }, [confirmAppearance, publishAppearanceSettled, scheduleAppearanceReconcile, wifi]);

  const applyDesktopPet = useCallback(
    async (appearance, options = {}) => {
      if (options.expectedTarget && !appearanceRetryMatches(options.expectedTarget,
          wifi ? { ...wifi, transport: "wifi" } : { ...usb, transport: "usb" })) {
        throw new Error(APPEARANCE_RETRY_STALE_MESSAGE);
      }
      if (wifi) return applyWifiDesktopPet(appearance, options);
      if (appearanceAssignmentOwnerRef.current) throw new Error(FOLLOW_ASSIGNMENT_BUSY_MESSAGE);
      // Anything but the explicit retry entry starts a fresh intent, which invalidates
      // any retry left over from an earlier failure.
      if (options.requireRetryIntent !== true) appearanceRetryIntentRef.current = null;
      const { initialProgress, onProgress, requireRetryIntent = false } = options;
      // Refuse a stale retry entry: the device, connection or boot must still be the
      // ones the failed switch used, otherwise this click targets a new session.
      const retryScope = {
        transport: "usb",
        boardDeviceId: usb.boardDeviceId || onlineBoardDeviceId || binding?.boardDeviceId || "",
        connectionId: usb.connectionId || "",
        bootId: usb.bootId || "",
      };
      if (requireRetryIntent && !appearanceRetryMatches(appearanceRetryIntentRef.current, retryScope)) {
        throw new Error(APPEARANCE_RETRY_STALE_MESSAGE);
      }
      const lease = reserveAppearance(appearance.id, "sync");
      appearanceRetryIntentRef.current = null;
      const syncToken = appearanceSyncTokenRef.current + 1;
      appearanceSyncTokenRef.current = syncToken;
      const requestId = options.requestId || createDesktopPetIntentId();
      const owner = {
        token: syncToken,
        requestId,
        intentId: requestId,
        inline: options.inline,
        boardDeviceId: usb.boardDeviceId || onlineBoardDeviceId || binding?.boardDeviceId || "",
        connectionId: usb.connectionId || "",
        bootId: usb.bootId || "",
        cancelRequested: false,
      };
      appearanceAssignmentOwnerRef.current = owner;
      const isCurrent = (intentId = owner.intentId) => appearanceAssignmentOwnerRef.current === owner
        && intentId === owner.intentId && (!owner.cancelRequested || owner.submitted)
        && appearanceUsbRef.current.connected === true
        && (!owner.boardDeviceId || appearanceUsbRef.current.boardDeviceId === owner.boardDeviceId)
        && (!owner.connectionId || appearanceUsbRef.current.connectionId === owner.connectionId)
        && (!owner.bootId || appearanceUsbRef.current.bootId === owner.bootId);
      const appearanceSyncMeta = {
        appearanceId: appearance?.id || "",
        appearanceName: appearance?.name || "",
      };
      const emitAppearanceSyncProgress = (progress) => {
        if (appearanceAssignmentOwnerRef.current !== owner) return;
        setAppearanceSync((current) => ({
          pending: true,
          cancelling: current.cancelling,
          progress,
          ...appearanceSyncMeta,
        }));
        onProgress?.(progress);
      };
      const currentAppearanceId = currentDisplay.appearance?.id || "";
      try {
        emitAppearanceSyncProgress({
          ...initialProgress,
          text: "正在确认…",
          stage: "confirming",
          followOnly: false,
          indeterminate: true,
          percent: 0,
        });
        // A fresh click after OTA/replug binds native status, not the previous
        // 3-second UI poll. Once pinned, any later boot/generation change still
        // cancels this intent; never retarget an operation already in progress.
        const freshUsb = normalizeUsbStatusPayload(await invoke("usb_get_status"));
        if (appearanceAssignmentOwnerRef.current !== owner || owner.cancelRequested
          || !freshUsb.connected || !owner.boardDeviceId || freshUsb.boardDeviceId !== owner.boardDeviceId) {
          throw appearanceConfirmationRequired();
        }
        if ((requireRetryIntent || options.expectedTarget)
            && !appearanceRetryMatches(options.expectedTarget || retryScope, { ...freshUsb, transport: "usb" })) {
          throw new Error(APPEARANCE_RETRY_STALE_MESSAGE);
        }
        owner.connectionId = freshUsb.connectionId;
        owner.bootId = freshUsb.bootId;
        appearanceUsbRef.current = freshUsb;
        setUsb(freshUsb);
        const { notice } = await applyDesktopPetAssignment({
          invoke,
          listen,
          appearance,
          boardDeviceId: owner.boardDeviceId,
          currentAppearanceId,
          followIntentId: owner.intentId,
          expectedTarget: owner,
          onSubmit: () => { owner.submitted = true; },
          onProgress: emitAppearanceSyncProgress,
          isCurrent,
        });
        confirmAppearance(appearance.id);
        setObservedAppearance(null);
        setAppearanceRecovery(current => current?.boardDeviceId === owner.boardDeviceId ? null : current);
        publishAppearanceSettled({
          ok: true,
          appearanceId: appearance.id,
          appearanceName: appearance.name,
          notice,
          transport: "usb",
        });
        return { notice };
      } catch (reason) {
        const error = owner.cancelRequested && !owner.submitted
          ? new Error(APPEARANCE_SYNC_CANCELLED_MESSAGE)
          : reason instanceof Error ? reason : new Error(reason?.message || String(reason));
        if (error.message === APPEARANCE_RETRY_STALE_MESSAGE) throw error;
        if (error?.code === "appearance-confirmation-required" || error?.message === APPEARANCE_SYNC_CANCELLED_MESSAGE) {
          setAppearanceRecovery({
            boardDeviceId: owner.boardDeviceId,
            phase: "needed",
            checking: false,
            message: error.outcome === "not_submitted" ? error.message
              : "正在核对设备当前形象，请勿重复提交。",
          });
        }
        // Cancellations and clicks superseded by another switch keep their inline
        // meaning; only a device outcome becomes a success or failure toast.
        if (error?.message === APPEARANCE_SYNC_CANCELLED_MESSAGE) {
          error.userCancelled = true;
        } else if (error?.message === FOLLOW_ASSIGNMENT_BUSY_MESSAGE) {
          error.superseded = true;
        } else {
          appearanceRetryIntentRef.current = {
            transport: "usb",
            appearanceId: appearance?.id,
            boardDeviceId: owner.boardDeviceId || "",
            connectionId: owner.connectionId || "",
            bootId: owner.bootId || "",
          };
          // Only an unconfirmed device result is published; invalid-target guards above
          // still reach the caller inline without claiming a device outcome.
          if (error && typeof error === "object") error.appearanceName = appearance.name;
          publishAppearanceSettled({
            ok: false,
            appearanceId: appearance?.id || "",
            appearanceName: appearance?.name || "",
            errorMessage: error?.message || String(error),
            transport: "usb",
          });
        }
        throw error;
      } finally {
        lease.release();
        if (appearanceAssignmentOwnerRef.current === owner) appearanceAssignmentOwnerRef.current = null;
        if (appearanceSyncTokenRef.current === syncToken) {
          setAppearanceSync({
            pending: false,
            cancelling: false,
            progress: null,
            ...appearanceSyncMeta,
          });
        }
        // 设备侧可能已经切换（例如确认守卫在提交后失败）；落定后只读对账，
        // 让「当前形象」始终等于设备实际形象。
        scheduleAppearanceReconcile();
      }
    },
    [confirmAppearance, applyWifiDesktopPet, binding, currentDisplay, activeAgentId, onlineBoardDeviceId, usb.boardDeviceId, usb.connectionId, usb.bootId, wifi, scheduleAppearanceReconcile, publishAppearanceSettled],
  );

  // --- Appearance switch retry entry -----------------------------------------
  // A failed switch may offer "重试". The entry is valid only for the exact device,
  // connection and boot that failed, and a retry may be consumed exactly once.
  const retryAppearanceSwitch = useCallback(async (appearanceId) => {
    const intent = appearanceRetryIntentRef.current;
    const liveScope = wifi
      ? { transport: "wifi", boardDeviceId: wifi.boardDeviceId || "", bootId: wifi.bootId || "" }
      : { transport: "usb", boardDeviceId: usb.boardDeviceId || "", connectionId: usb.connectionId || "", bootId: usb.bootId || "" };
    if (!appearanceRetryMatches(intent, liveScope) || intent.appearanceId !== appearanceId) {
      throw new Error(APPEARANCE_RETRY_STALE_MESSAGE);
    }
    if (appearanceAssignmentOwnerRef.current) throw new Error(FOLLOW_ASSIGNMENT_BUSY_MESSAGE);
    const appearance = appearances.find((row) => row?.id === appearanceId);
    if (!appearance) throw new Error("形象已不存在，请重新选择形象后再试。");
    // Consume the entry around re-entry; a second click cannot replay a stale failure.
    try {
      return await applyDesktopPet(appearance, { requireRetryIntent: true });
    } finally {
      if (appearanceRetryIntentRef.current === intent) {
        appearanceRetryIntentRef.current = null;
      }
    }
  }, [appearances, applyDesktopPet, usb.boardDeviceId, usb.connectionId, usb.bootId, wifi]);

  const pushToast = useOptionalToast()?.push;
  useEffect(() => {
    if (!pushToast) return;
    let closed = false;
    const release = listen("component-resource-recovery", ({ payload }) => {
      if (closed) return;
      pushToast({ tone: payload?.ok ? "success" : "warning",
        title: payload?.ok ? "设备组件资源已自动修复" : "未能确认组件资源修复结果",
        message: payload?.ok ? payload.componentId : "请刷新设备组件清单，核对资源状态。" });
    }).catch(() => null);
    return () => { closed = true; release.then(stop => stop?.()); };
  }, [pushToast]);
  // Serialize the session route and membership writes to the same profile.
  // Compute each change after the previous write has finished.
  const [dismissedBySource, setDismissedBySource] = useState({});
  const sourceRoute = useRef();
  sourceRoute.current = { dismissedBySource, usb, wifi, realtimeActive: realtimeChat.active,
    checkSwitch: () => invoke("check_agent_switch") };
  const changeSources = useCallback((operation, id, intent) => {
    const requestedRoute = followRouteKey(sourceRoute.current);
    // Capture refusal at click time, even if a previous profile write or a
    // session lookup outlives the utterance. Membership edits stay independent.
    const selected = currentSources.current.activeAgentId;
    const switching = (operation === "select" && (intent || id !== selected || currentSources.current.pendingFollow))
      || (operation === "remove" && id === selected);
    const admission = switching
      ? sourceRoute.current.checkSwitch().then(() => null, error => error || new Error("无法确认语音状态"))
      : null;
    // Claim immediately, including during a blocked recording. Recreating the
    // WebView must never turn an old joystick input into a new switch.
    const wifiClaim = intent?.transport === "wifi" ? invoke("take_wifi_navigation", {
      boardDeviceId: intent.board, bootId: intent.boot, sequence: intent.sequence,
      origin: intent.origin, direction: intent.direction,
    }).catch(() => null) : null;
    const routeCurrent = () => {
      if (!freshNavigation(intent)) return false;
      if (wifiClaim && sourceRoute.current.wifi?.selectionSequence !== intent.sequence) return false;
      if (intent?.transport === "usb") {
        const { usb } = sourceRoute.current;
        if (!usb.connected || usb.boardWedged || usb.transport !== "usb" || usb.runtime !== "esp-p4") return false;
      }
      if (requestedRoute === followRouteKey(sourceRoute.current)) return true;
      if (intent) return false;
      throw new Error("设备连接已变化，请重新选择跟随的 Agent。");
    };
    const write = profileWrites.current.then(async () => {
      if (wifiClaim) {
        const timing = await wifiClaim;
        if (!timing) return;
        intent = { ...intent, observedAt: timing.observedAt, expiresAt: timing.expiresAt };
      }
      if (admission) {
        const denied = await admission;
        if (denied) throw denied;
      }
      if (!routeCurrent()) return;
      const current = currentSources.current;
      const { usb, wifi, realtimeActive } = sourceRoute.current;
      const route = usb.connected ? usb : wifi;
      if (intent && (route?.boardDeviceId !== intent.board || route?.bootId !== intent.boot
          || intent.transport !== (usb.connected ? "usb" : "wifi")
          || (usb.connected && intent.connection !== usb.connectionId))) return;
      const next = updateFollowQueue(current, operation, id, intent);
      // Joystick navigation cannot supersede an unresolved command. An explicit
      // selection, including the saved target, may establish a new binding.
      if (intent && current.pendingFollow) return;
      const restore = current.pendingFollow && operation === "select" && id === current.activeAgentId;
      if (next === current && !restore) return;
      const { enabledAgents: enabled, activeAgentId: active } = next;
      const membershipOnly = !restore && active === current.activeAgentId;
      if (membershipOnly && current.pendingFollow) throw new Error("请先核对待确认的跟随切换。");
      if (!membershipOnly && realtimeActive) throw new Error("请先结束实时对话，再切换 Agent。");
      if (route && !membershipOnly) {
        if (!usb.connected && wifi?.usbActive) {
          if (intent) return;
          throw new Error("设备尚未就绪，请稍后再切换 Agent。");
        }
        const dismissScope = JSON.stringify([route?.boardDeviceId, active]);
        const dismissedAt = sourceRoute.current.dismissedBySource[dismissScope];
        let initialSessions = null;
        if (active === "workbuddy") {
          initialSessions = workbuddyFollowSnapshot(await fetchAgentSessions(active).catch(async () => {
            const bridge = await ensureBridgeRuntime({ fresh: true });
            if (!bridge?.running) throw new Error("会话服务尚未就绪，请稍后再切换。");
            return fetchAgentSessions(active).catch(() => { throw new Error("暂时读不到 WorkBuddy 会话，请重试。"); });
          }), dismissedAt);
        } else if (active !== "deepseek-harness") {
          const rows = await fetchAgentSessions(active).catch(() => null);
          if (Array.isArray(rows)) {
            initialSessions = agentFollowSnapshot(active, rows, dismissedAt);
          }
        }
        if (!routeCurrent()) return;
        if (sourceRoute.current.realtimeActive) throw new Error("请先结束实时对话，再调整跟随。");
        const navigationCurrent = intent?.transport === "usb"
          ? () => routeCurrent() && !sourceRoute.current.realtimeActive
            && currentSources.current === current && !current.pendingFollow
          : undefined;
        const submitted = await dispatchFollowSwitch({ invoke, readBridgeSelection, usb, wifi,
          current, next, initialSessions, navigationCurrent, navigationSequence: wifiClaim ? intent.sequence : undefined });
        if (submitted === false) return;
      } else {
        // Offline and inactive-member edits have no device side effects.
        await invoke("save_agent_selection", { input: {
          enabledAgents: [...enabled], selectedAgentId: active,
          ...(membershipOnly ? { membershipOnly: true, expectedEnabledAgents: [...current.enabledAgents] } : {}),
        } });
      }
      setPendingFollow(null);
      currentSources.current = { enabledAgents: enabled, activeAgentId: active };
      if (!membershipOnly) setActiveAgentId(active);
      setEnabledAgents(enabled);
      saveEnabledAgents(enabled);
      // Rust updates the subscription set without replacing the current
      // device route, retained voice writer, or a running bridge process.
      if (membershipOnly) return;
      try {
        await ensureFollowQueueRuntime(fetchAgentBusStatus, () =>
          ensureBridgeRuntime({ forceRestart: false, fresh: true }));
      } catch (error) {
        // The selection is already committed. Never replay device I/O for a
        // runtime failure, or tell the user their confirmed switch failed.
        pushToast?.({ tone: "warning", title: "跟随已保存，本地服务尚未就绪", message: String(error?.message || error) });
      }
    });
    profileWrites.current = write.catch(() => {});
    return write;
  }, [readBridgeSelection, pushToast]);

  const lastNavigation = useRef({});
  const navigate = useCallback((transport, board, boot, sequence, origin, direction, connection, timing) => {
    if (!board || !boot || !sequence || ![-1, 1].includes(direction)) return;
    const last = lastNavigation.current[transport];
    if (last?.board === board && last.boot === boot && last.sequence >= sequence) return;
    lastNavigation.current[transport] = { board, boot, sequence };
    changeSources("select", "", { board, boot, origin, direction, transport, connection, sequence, ...timing }).catch(error => {
      pushToast?.({ tone: "warning", title: "摇杆切换未完成", message: String(error?.message || error) });
    });
  }, [changeSources, pushToast]);
  useEffect(() => {
    if (!activeAgentId || !usb.connected || usb.transport !== "usb" || !usb.boardDeviceId
        || !usb.bootId || !usb.connectionId || usb.boardWedged) return;
    return listenUsbNavigation({
      listen, invoke, navigate, ready: () => profileWrites.current,
      current: () => ({ ...sourceRoute.current, sources: currentSources.current }),
    });
  }, [navigate, activeAgentId, usb.connected, usb.transport, usb.runtime, usb.boardDeviceId,
    usb.bootId, usb.connectionId, usb.boardWedged]);
  useEffect(() => {
    if (wifi && activeAgentId && !usb.connected) navigate("wifi", wifi.boardDeviceId, wifi.bootId, wifi.selectionSequence, wifi.selectionAgent, wifi.selectionDirection);
  }, [wifi, navigate, activeAgentId, usb.connected]);

  const rememberAgent = useCallback(id => changeSources("select", id), [changeSources]);
  const enableQueuedAgent = useCallback(async id => {
    await changeSources("enable", id);
    return { notice: `已将 ${channelLabelForId(agentOptions, id)} 加入跟随队列` };
  }, [agentOptions, changeSources]);
  const removeQueuedAgent = useCallback(async id => {
    await changeSources("remove", id);
    return { notice: `已取消跟随 ${channelLabelForId(agentOptions, id)}` };
  }, [agentOptions, changeSources]);

  const cancelAppearanceSync = useCallback(async (expectedRequestId) => {
    if (!appearanceSync.pending || appearanceSync.cancelling) {
      return { requested: false };
    }
    const owner = appearanceAssignmentOwnerRef.current;
    if (!owner || (typeof expectedRequestId === "string" && owner.requestId !== expectedRequestId)) return { requested: false };
    // Before submission the UI can stop this intent locally. After submission
    // only a native response can say whether it stopped or already committed.
    owner.cancelRequested = true;
    if (!owner.submitted) return { requested: true };
    const previous = appearanceSync.progress;
    const text = appearanceSync.progress?.indeterminate ? "正在取消形象切换…"
      : appearanceSync.transport === "wifi" ? "正在中断 Wi-Fi 形象传输…"
        : usb.transport === "ble" ? "正在中断蓝牙形象传输…" : "正在中断 USB 形象传输…";
    setAppearanceSync(current => ({
      ...current,
      cancelling: true,
      progress: { ...current.progress, text },
    }));
    const restore = () => {
      if (appearanceAssignmentOwnerRef.current !== owner) return;
      owner.cancelRequested = false;
      setAppearanceSync(current => ({ ...current, cancelling: false,
        progress: current.progress?.text === text ? previous : current.progress }));
    };
    try {
      const result = await invoke("usb_cancel_appearance_sync", { requestId: owner.requestId });
      if (!result?.requested) restore();
      return result;
    } catch (error) {
      restore();
      throw error;
    }
  }, [appearanceSync.cancelling, appearanceSync.pending, appearanceSync.progress, appearanceSync.transport, usb.transport]);



  const setBinding = useCallback(
    (next) => {
      setBindingState(next);
      onBindingChange?.(next);
    },
    [onBindingChange],
  );

  // Native discovery persists a verified USB binding just after it connects.
  // Reconcile only on a new link. Never create a binding for an excluded board.
  useEffect(() => {
    const board = usb.boardDeviceId;
    if (!bindingProp?.boardDeviceId || !usb.connected || usb.transport !== "usb"
        || !board || board === bindingProp.boardDeviceId || !usb.connectionId) return;
    let cancelled = false;
    let timer;
    const reconcile = async (attempt) => {
      const list = await invoke("load_device_bindings").catch(() => null);
      if (cancelled) return;
      const match = Array.isArray(list) && list.find(item => item?.boardDeviceId === board);
      if (match) setBinding(match);
      else if (attempt < 2) timer = window.setTimeout(() => reconcile(attempt + 1), 500 * (attempt + 1));
    };
    void reconcile(0);
    return () => { cancelled = true; window.clearTimeout(timer); };
  }, [bindingProp?.boardDeviceId, setBinding, usb.boardDeviceId, usb.bootId, usb.connected, usb.connectionId, usb.transport]);

  const realtimeTargetRef = useRef({ appearance: null, boardDeviceId: "" });
  const componentVoiceSync = useRef(null);
  if (!componentVoiceSync.current) componentVoiceSync.current = createComponentVoiceSync(invoke);
  useEffect(() => {
    const input = componentPetVoice(currentDisplay.appearance, usb, wifi);
    const sync = () => componentVoiceSync.current(input);
    void sync();
    if (!input) return;
    const timer = setInterval(() => {
      void sync();
    }, 5000);
    return () => { clearInterval(timer); void componentVoiceSync.current(null); };
  }, [currentDisplay.appearance, usb.connected, usb.boardDeviceId, usb.connectionId, usb.bootId,
    wifi?.wifiConnected, wifi?.controlTrusted, wifi?.boardDeviceId, wifi?.bootId]);
  useEffect(() => {
    const onPersonaSaved = (event) => {
      const { appearanceId, personaVoice } = event.detail || {};
      if (!appearanceId || !personaVoice) return;
      setAppearances((records) => records.map((record) => record.id === appearanceId ? withAppearancePersona(record, personaVoice, true) : record));
      const target = realtimeTargetRef.current;
      if (target.appearance?.id === appearanceId) {
        realtimeTargetRef.current = { ...target, appearance: withAppearancePersona(target.appearance, personaVoice, true) };
      }
    };
    window.addEventListener(PERSONA_VOICE_UPDATED_EVENT, onPersonaSaved);
    return () => window.removeEventListener(PERSONA_VOICE_UPDATED_EVENT, onPersonaSaved);
  }, []);
  useEffect(() => {
    realtimeTargetRef.current = {
      appearance: currentDisplay.appearance || null,
      boardDeviceId: usb.connected ? String(usb.boardDeviceId || "").trim() : "",
    };
  }, [currentDisplay.appearance, usb.boardDeviceId, usb.connected]);

  const startRealtimeChat = useCallback(async (options = {}) => {
    const target = realtimeTargetRef.current;
    const selectedAppearance = options.appearance || target.appearance;
    const appearanceId = selectedAppearance?.id;
    const boardDeviceId = String(options.boardDeviceId || target.boardDeviceId || await readRealtimeWifiBoard() || "").trim();
    if (!appearanceId) throw new Error("设备上还没有形象，先在画廊里应用一个形象");
    if (!boardDeviceId) throw new Error("请通过 USB 连接设备，或在设置中完成 Wi-Fi 配对。");
    if (options.isCurrent && !options.isCurrent()) throw new Error("对话请求已取消");
    realtimeReconcilerRef.current?.invalidate();
    const status = await invoke("realtime_chat_start", { input: { boardDeviceId, appearanceId } });
    realtimeReconcilerRef.current?.invalidate();
    setRealtimeChat((current) => mergeStatus(current, { ...status, error: "" }));
    return status;
  }, []);

  const stopRealtimeChat = useCallback(async (reason = "ui", expectedSessionId) => {
    realtimeReconcilerRef.current?.invalidate();
    const status = await invoke("realtime_chat_stop", { reason, expectedSessionId });
    realtimeReconcilerRef.current?.invalidate();
    setRealtimeChat((current) => mergeStopResult(current, status, expectedSessionId));
    return status;
  }, []);

  useEffect(() => {
    let disposed = false;
    const unlisteners = [];
    const reconciler = createStatusReconciler();
    realtimeReconcilerRef.current = reconciler;
    let active = false;
    const pollStatus = () => reconciler.poll(
      () => invoke("realtime_chat_status"),
      status => { active = Boolean(status?.active); setRealtimeChat(current => mergeStatus(current, status)); },
    ).catch(() => {});
    pollStatus();
    listen("realtime-chat-state", (event) => {
      const status = event?.payload;
      if (!disposed && status && typeof status === "object") {
        active = Boolean(status.active);
        schedule();
        reconciler.invalidate();
        setRealtimeChat((current) => mergeStatus(current, status));
      }
    }).then((stop) => { if (disposed) stop(); else unlisteners.push(stop); }).catch(() => {});
    // Recover the final error even if a fast failure raced listener registration.
    let refresh;
    function schedule() {
      clearTimeout(refresh);
      if (!disposed) refresh = setTimeout(() => { void pollStatus().finally(schedule); },
        active ? 2000 : document.hidden ? 30000 : 10000);
    }
    const resume = () => { if (!document.hidden) void pollStatus().finally(schedule); };
    document.addEventListener("visibilitychange", resume);
    window.addEventListener("focus", resume);
    schedule();
    // Buttons are consumed entirely by the native runtime, even during navigation.
    listen("realtime-chat-start-error", ({ payload }) => {
      if (disposed || !payload?.error) return;
      reconciler.invalidate();
      setRealtimeChat(current => realtimeStartFailure(current, payload, realtimeTargetRef.current.boardDeviceId));
    }).then(stop => { if (disposed) stop(); else unlisteners.push(stop); }).catch(() => {});
    return () => {
      disposed = true;
      reconciler.dispose();
      if (realtimeReconcilerRef.current === reconciler) realtimeReconcilerRef.current = null;
      clearTimeout(refresh);
      document.removeEventListener("visibilitychange", resume);
      window.removeEventListener("focus", resume);
      unlisteners.forEach((stop) => { try { stop(); } catch { /* ignore */ } });
    };
  }, [startRealtimeChat]);

  const value = useMemo(
    () => ({
      binding,
      setBinding,
      dismissedBySource, setDismissedBySource,
      usb,
      wifi,
      wifiPairing,
      pairedStatus,
      wifiReadError,
      setWifiSettingsOpen,
      readWifiStatus,
      activeBoardDeviceId,
      realtimeWifiReady,
      deviceOnline,
      onlineBoardDeviceId,
      deviceConnected,
      appearances,
      enabledAgents,
      activeAgentId,
      selectedAgentId: activeAgentId,
      agentOptions,
      agentScan,
      pendingFollow,
      currentDisplay,
      currentComponent,
      currentComponentTarget,
      appearanceSync,
      appearanceSettled,
      appearanceRecovery,
      realtimeChat,
      usageHelp,
      setUsageHelp,
      startRealtimeChat,
      stopRealtimeChat,
      applyDesktopPet,
      verifyAppearanceForDeletion,
      reconcileAppearanceFromDevice,
      retryAppearanceSwitch,
      acknowledgeAppearanceSettled,
      rememberAgent,
      enableQueuedAgent,
      removeQueuedAgent,
      cancelAppearanceSync,
      rescanUsbDevices,
      recoverAppearanceSerial,
      getAppearanceSerialResetRequired,
      refreshAgents,
      refreshAppearances,
      refresh,
    }),
    [
      binding,
      setBinding,
      dismissedBySource, setDismissedBySource,
      usb,
      wifi,
      wifiPairing,
      pairedStatus,
      wifiReadError,
      setWifiSettingsOpen,
      readWifiStatus,
      activeBoardDeviceId,
      realtimeWifiReady,
      deviceOnline,
      onlineBoardDeviceId,
      deviceConnected,
      appearances,
      enabledAgents,
      activeAgentId,
      agentOptions,
      agentScan,
      pendingFollow,
      currentDisplay,
      currentComponent,
      currentComponentTarget,
      appearanceSync,
      appearanceSettled,
      appearanceRecovery,
      realtimeChat,
      usageHelp,
      startRealtimeChat,
      stopRealtimeChat,
      applyDesktopPet,
      verifyAppearanceForDeletion,
      reconcileAppearanceFromDevice,
      retryAppearanceSwitch,
      acknowledgeAppearanceSettled,
      rememberAgent,
      enableQueuedAgent,
      removeQueuedAgent,
      cancelAppearanceSync,
      rescanUsbDevices,
      recoverAppearanceSerial,
      getAppearanceSerialResetRequired,
      refreshAgents,
      refreshAppearances,
      refresh,
    ],
  );

  return <DeviceContext.Provider value={value}>{children}</DeviceContext.Provider>;
}

export function useDeviceContext() {
  const ctx = useContext(DeviceContext);
  if (!ctx) throw new Error("useDeviceContext must be used inside <DeviceContextProvider>");
  return ctx;
}

export function useUsageHelp() {
  return useContext(DeviceContext)?.usageHelp || EMPTY_USAGE_HELP;
}
