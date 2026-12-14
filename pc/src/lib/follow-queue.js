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
      active = id;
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

export async function ensureFollowQueueRuntime(operation, probe, ensure) {
  // Focus is routed by the device binding. The bridge owns in-flight sessions
  // for the whole queue and only needs new monitors when membership changes.
  if (operation === "select") {
    const status = await probe().catch(() => null);
    if (status?.ok) return;
  }
  const runtime = await ensure(operation !== "select");
  if (!runtime?.running) throw new Error("跟随配置已保存，本地桥接服务尚未就绪。");
}

// One connected switch owns both device IO and durable selection. Keep the
// profile queue held during reconciliation so another operation cannot start
// from the previous selection after a lost reply.
export async function dispatchFollowSwitch({
  invoke, readBridgeSelection, usb, wifi, current, next, initialSessions,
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
        bootId: wifi.bootId, agentId, initialSessions, enabledAgents });
    }
  } catch (error) {
    const recovered = await readBridgeSelection().catch(() => null);
    if (!committed(recovered)) throw error;
  }
}
