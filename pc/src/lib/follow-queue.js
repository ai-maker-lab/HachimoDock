import { buildP4ConversationQueue, filterDismissedP4Sessions, p4SessionDisplayTitle } from "./p4-session-service.js";
import { deviceSessionTerminalRemainingMs, deviceSessionTransitionRevision, isActiveDeviceSession } from "./session-display.js";

export function agentFollowSnapshot(agentId, rows, clearedAt, now = Date.now()) {
  const visible = buildP4ConversationQueue(filterDismissedP4Sessions(rows, clearedAt), [], now,
    { authoritativeSnapshot: true, restoreRecentTerminal: true });
  const sessions = visible.map(row => {
    const title = p4SessionDisplayTitle(row);
    const liveContent = typeof row.displayContent === "string" ? row.displayContent.trim() : "";
    const summary = typeof row.summary === "string" ? row.summary.trim() : "";
    const content = liveContent
      || (summary && summary !== title && !summary.startsWith("<recommended_plugins>") ? summary : "");
    return {
      id: row.id, title, content, state: row.state,
      transitionRevision: deviceSessionTransitionRevision(row), terminalRemainingMs: deviceSessionTerminalRemainingMs(row, now),
    };
  });
  return { agentId, sessionId: "auto", title: sessions[0]?.title || "", count: sessions.length,
    index: sessions.length ? 1 : 0, displayEnabled: sessions.length > 0, sessions,
    activeSessionIds: visible.filter(isActiveDeviceSession).map(row => row.id) };
}

export function workbuddyFollowSnapshot(rows, clearedAt, now = Date.now()) {
  return agentFollowSnapshot("workbuddy", rows, clearedAt, now);
}

export function usbNavigationOrigin(row, usb, active) {
  const scope = row?._nativeUsbScope;
  if (!usb?.connected || !scope?.connectionId || scope.connectionId !== usb.connectionId
      || scope.boardDeviceId !== usb.boardDeviceId || scope.bootId !== usb.bootId
      || row.boardDeviceId !== scope.boardDeviceId || row.bootId !== scope.bootId) return null;
  return row.agentId || active || null;
}

export function freshNavigation(intent, now = Date.now()) {
  if (!intent) return true;
  if (!["usb", "wifi"].includes(intent.transport)) return false;
  return Number.isSafeInteger(intent.observedAt) && Number.isSafeInteger(intent.expiresAt)
    && intent.observedAt <= now && now < intent.expiresAt && intent.expiresAt - intent.observedAt <= 8000
    && (!intent.onMainScreen || intent.onMainScreen());
}

// Both a live input/event and the initial post-rebuild drain use the same
// one-shot native inbox. The event itself is never authority to switch.
export function listenUsbNavigation({ listen, invoke, ready, current, navigate }) {
  let disposed = false, reading = false, requested = false, stop;
  let lastPageExit = 0;
  const drain = async () => {
    requested = true;
    if (disposed || reading) return;
    reading = true;
    try {
      while (requested && !disposed) {
        requested = false;
        // Wait for any queued profile reads (including initial recovery) before
        // consuming the only copy. A cold renderer has no selected Agent yet.
        await ready();
        if (disposed) return;
        const { usb, sources } = current();
        if (!usb?.connected || usb.transport !== "usb" || usb.runtime !== "esp-p4" || usb.boardWedged
            || !usb.boardDeviceId || !usb.bootId || !usb.connectionId
            || !sources.activeAgentId || !sources.enabledAgents.has(sources.activeAgentId)) continue;
        const { boardDeviceId, bootId, connectionId } = usb;
        const scope = { boardDeviceId, bootId, connectionId };
        const row = await invoke("take_usb_navigation", { scope });
        if (disposed || !row) continue;
        const live = current();
        if (live.realtimeActive || live.sources.pendingFollow || sources.pendingFollow
            || live.sources.activeAgentId !== row.origin || sources.activeAgentId !== row.origin
            || !live.usb?.connected || live.usb.transport !== "usb" || live.usb.runtime !== "esp-p4" || live.usb.boardWedged
            || !Object.keys(scope).every(key => row.scope?.[key] === scope[key] && live.usb[key] === scope[key])
            || !Number.isInteger(row.seq) || row.seq <= 0 || row.seq > 0xffffffff
            || ![-1, 1].includes(row.direction)) continue;
        // A later page change can arrive after the native take but before
        // the profile queue reaches the actual device write.
        const timing = { observedAt: row.observedAt, expiresAt: row.expiresAt,
          onMainScreen: () => !disposed && row.seq > lastPageExit };
        if (freshNavigation({ transport: "usb", ...timing })) {
          navigate("usb", boardDeviceId, bootId, row.seq, row.origin, row.direction, connectionId, timing);
        }
      }
    } catch {
      // A lost take response is not permission to replay an input or to fall
      // back to an unverified WebView event.
    } finally {
      reading = false;
    }
  };
  listen("usb-message", ({ payload: envelope }) => {
    const row = envelope?.payload;
    if (disposed || envelope?.topic !== "input/event" || !row?.context) return;
    const { usb, sources } = current();
    if (row.context !== "main") {
      const scope = row._nativeUsbScope;
      if (scope?.runtime === "esp-p4" && typeof row.context === "string" && usb?.connected
          && scope.boardDeviceId === usb.boardDeviceId && scope.connectionId === usb.connectionId
          && scope.bootId === usb.bootId && row.boardDeviceId === scope.boardDeviceId
          && (row.bootId === undefined || row.bootId === scope.bootId)
          && Number.isInteger(row.seq) && row.seq > lastPageExit && row.seq <= 0xffffffff) lastPageExit = row.seq;
      return;
    }
    if (!["nav_left", "nav_right"].includes(row.action)) return;
    if (usbNavigationOrigin(row, usb, sources.activeAgentId)) void drain();
  }).then(unlisten => {
    if (disposed) return unlisten();
    stop = unlisten;
    void drain();
  }).catch(() => {});
  return () => { disposed = true; stop?.(); };
}

export function followRouteKey({usb,wifi}) {
  if (usb.connected) return JSON.stringify(["usb", usb.boardDeviceId, usb.bootId, usb.connectionId]);
  return wifi ? JSON.stringify(["wifi", wifi.boardDeviceId, wifi.bootId]) : "offline";
}

export function updateFollowQueue(current, operation, id, intent) {
  const enabled = new Set(current.enabledAgents);
  let active = current.activeAgentId;
  if (intent) {
    if (intent.origin !== active || ![-1, 1].includes(intent.direction) || !enabled.has(active)) return current;
    const order = [...enabled];
    id = order[(order.indexOf(active) + intent.direction + order.length) % order.length];
  }
  if (!id) return current;
  switch (operation) {
    case "select":
      if (!enabled.has(id) || active === id) return current;
      active = id;
      break;
    case "enable":
      if (enabled.has(id)) return current;
      if (enabled.size >= 3) throw new Error("最多跟随 3 个 Agent");
      enabled.add(id);
      // Adding a monitor is not a request to move the live voice target.
      if (!enabled.has(active)) active = enabled.values().next().value;
      break;
    case "remove":
      if (!enabled.delete(id)) return current;
      if (!enabled.size) throw new Error("至少保留一个 Agent");
      if (active === id) active = enabled.values().next().value;
      break;
    default:
      return current;
  }
  return { enabledAgents: enabled, activeAgentId: active };
}

export async function ensureFollowQueueRuntime(probe, ensure) {
  // Rust updates the existing monitors on every commit. A target change
  // only needs recovery if the running bridge cannot answer a health probe.
  const status = await probe().catch(() => null);
  if (status?.ok) return;
  const runtime = await ensure();
  if (!runtime?.running) throw new Error("跟随配置已保存，本地桥接服务尚未就绪。");
}

// One connected switch owns both device IO and durable selection. Keep the
// profile queue held during reconciliation so another operation cannot start
// from the previous selection after a lost reply.
export async function dispatchFollowSwitch({
  invoke, readBridgeSelection, usb, wifi, current, next, initialSessions, navigationCurrent, navigationSequence,
}) {
  const agentId = next.activeAgentId;
  const enabledAgents = [...next.enabledAgents];
  const committed = profile => !profile?.pendingFollow && profile?.selectedAgentId === agentId
    && Array.isArray(profile.enabledAgents) && profile.enabledAgents.length === enabledAgents.length
    && enabledAgents.every((id, index) => profile.enabledAgents[index] === id);
  try {
    if (usb.connected) {
      const targetDeviceId = await invoke("get_or_create_desktop_device_id");
      const profile = await invoke("load_bridge_profile");
      if (navigationCurrent && (!navigationCurrent() || profile?.pendingFollow
          || profile?.selectedAgentId !== current.activeAgentId
          || !Array.isArray(profile.enabledAgents) || profile.enabledAgents.length !== current.enabledAgents.size
          || ![...current.enabledAgents].every((id, index) => profile.enabledAgents[index] === id))) return false;
      if (current.pendingFollow && committed(profile)) return;
      const result = await invoke("dispatch_remote_cli_binding", { input: {
        boardDeviceId: usb.boardDeviceId, expectedConnectionId: usb.connectionId,
        expectedBootId: usb.bootId, targetDeviceId, targetSource: agentId, enabledAgents,
        initialSessions, previousSource: current.activeAgentId, mqttNamespace: profile?.mqttNamespace,
      } });
      if (!result?.usbSent || !result.ok || !result.profileSaved || result.targetSource !== agentId) {
        throw new Error(result?.error || "跟随切换结果待核对。");
      }
    } else {
      await invoke("lan_follow_agent", { boardDeviceId: wifi.boardDeviceId,
        bootId: wifi.bootId, agentId, initialSessions, enabledAgents,
        ...(navigationSequence ? { navigationSequence } : {}) });
    }
  } catch (error) {
    const recovered = await readBridgeSelection().catch(() => null);
    if (!committed(recovered)) throw error;
  }
}
