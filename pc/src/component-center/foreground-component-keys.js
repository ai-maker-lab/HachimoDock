import { wifiDeviceControlReady } from "../lib/wifi-device-control.js";
import { createInputSession, desktopKeyOwner, followsOnOpen, listenWindowKeys } from "./desktop-input.js";
import { inventoryTargetKey, invalidateSessionDeviceInventory, requestSessionDeviceInventory } from "./device-inventory.js";

const PAGES = new Set(["dashboard", "settings", "gallery", "home"]);
const STATUS_MS = 1500;
const INVENTORY_MS = 15000;

// These host views have no dedicated input panel. New/sensitive views opt out
// unless they are deliberately added here. The component library owns its own
// listener, including the eligible details modal.
export function supportsForegroundComponentKeys(view) {
  return PAGES.has(view);
}

export function foregroundComponentTarget(usb, wifi) {
  if (usb?.connected) {
    const boardDeviceId = String(usb.boardDeviceId || "").trim();
    const connectionId = String(usb.connectionId || "");
    return boardDeviceId && /^[1-9]\d*$/.test(connectionId)
      ? { transport: "usb", boardDeviceId, connectionId, bootId:usb.bootId }
      : null;
  }
  if (!wifiDeviceControlReady(wifi) || wifi.wifiConnected !== true
      || wifi.componentDelivery !== true || wifi.usbActive === true) return null;
  return { transport: "wifi", boardDeviceId: wifi.boardDeviceId, bootId: wifi.bootId,
    association: wifi.componentTarget?.association, controlTrusted: true, panelControl: true };
}

// Run only within a currently approved, visible host page, using the existing
// per-device input ticket and physical-key parsing. Never buffer key events.
export function componentKeySubscription({ surface, view, target, invoke, isBusy = () => false, now = Date.now }) {
  if (!supportsForegroundComponentKeys(view) || !target) return () => {};
  const doc = surface.ownerDocument;
  const win = doc.defaultView;
  const scope = inventoryTargetKey(target);
  let cleanup = null;
  let active = null;
  let lastRead = -Infinity;
  let generation = 0;
  let readingGeneration = null;
  let stopped = false;

  const allowed = () => !stopped && surface.isConnected && surface.dataset.foregroundKeyPage === view
    && doc.visibilityState === "visible" && doc.hasFocus() && !isBusy();
  const clearSession = () => {
    active?.session.dispose();
    active = null;
  };
  const pause = () => {
    if (cleanup) invalidateSessionDeviceInventory(scope);
    cleanup?.();
    cleanup = null;
    clearSession();
    ++generation;
    readingGeneration = null;
    lastRead = -Infinity;
  };

  const update = async () => {
    if (!allowed() || readingGeneration !== null) return;
    const epoch = generation;
    readingGeneration = epoch;
    lastRead = now();
    try {
      const [inventory, library] = await Promise.all([
        requestSessionDeviceInventory(target, invoke),
        invoke("list_component_library"),
      ]);
      if (generation !== epoch || !allowed()) return;
      const entry = !library?.warnings?.length && inventory.transport === target.transport
        ? desktopKeyOwner(inventory, scope, library?.components) : null;
      const identity = entry && JSON.stringify([entry.id, entry.versionHash, entry.desktopInput]);
      if (identity === active?.identity) return;
      clearSession();
      if (!entry) return;
      const automatic = followsOnOpen(entry.desktopInput);
      let state;
      let ticket;
      const call = async (command, args) => {
        if (!allowed()) return undefined;
        const result = await invoke(command, args);
        // All input stays on the same authenticated device route and session.
        // A new native ticket may be a package replacement under the same ID.
        if (result?.transport && result.transport !== target.transport) return undefined;
        if (args.action === "status" || args.action === "probe") {
          if (ticket && result?.keySession !== ticket) return undefined;
          if (result?.transport === target.transport && result.flags === entry.desktopInput
              && typeof result.keySession === "string" && /^[0-9a-f]{32}$/.test(result.keySession)) {
            ticket = result.keySession;
          }
        }
        return result;
      };
      const session = createInputSession(call, entry.id, target.boardDeviceId, entry.desktopInput, next => {
        // An established session rejected after a device-side switch must
        // revalidate the board's installed version before forwarding again.
        const lost = state?.keysReady && !next.keysReady;
        state = next;
        if (lost && active?.session === session) {
          clearSession();
          lastRead = -Infinity;
        }
      }, true);
      active = { identity, session, automatic, get state() { return state; } };
      void (automatic ? session.status() : session.send("probe"));
    } catch {
      if (generation === epoch) clearSession();
    } finally {
      if (readingGeneration === epoch) readingGeneration = null;
    }
  };

  const tick = () => {
    if (!allowed()) {
      if (cleanup) pause();
      return;
    }
    if (!cleanup) {
      cleanup = listenWindowKeys(surface, (action, event, focusSurface) => {
        if (allowed()) return active?.session.send(action, event, focusSurface);
      });
    }
    if (readingGeneration === null && now() - lastRead >= INVENTORY_MS) {
      void update();
    } else if (active?.automatic) {
      void active.session.status();
    } else if (active && !active.state?.ready && !active.state?.pending) {
      void active.session.send("probe");
    }
  };

  win.addEventListener("focus", tick);
  win.addEventListener("blur", pause);
  doc.addEventListener("visibilitychange", tick);
  const timer = win.setInterval(tick, STATUS_MS);
  tick();
  return () => {
    stopped = true;
    pause();
    win.clearInterval(timer);
    win.removeEventListener("focus", tick);
    win.removeEventListener("blur", pause);
    doc.removeEventListener("visibilitychange", tick);
  };
}
