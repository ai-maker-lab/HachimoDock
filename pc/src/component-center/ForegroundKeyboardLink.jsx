import { useLayoutEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { isFirmwareUpdating } from "../lib/firmware-progress.js";
import { componentKeySubscription, foregroundComponentTarget } from "./foreground-component-keys.js";

export default function ForegroundKeyboardLink({ view, usb, wifi, surfaceRef, componentId, blocked }) {
  const target = foregroundComponentTarget(usb, wifi);
  const { transport, boardDeviceId, connectionId, bootId, association, controlTrusted, panelControl } = target || {};
  useLayoutEffect(() => {
    if (!transport || blocked) return undefined;
    let cancelled = false;
    let stop;
    // The parent <main> ref may attach after the child's layout effect on
    // first mount. Wait for the commit, and cancel in the same layout phase.
    queueMicrotask(() => {
      if (cancelled || !surfaceRef.current) return;
      stop = componentKeySubscription({
        view,
        surface: surfaceRef.current,
        target: { transport, boardDeviceId, connectionId, bootId, association, controlTrusted, panelControl },
        invoke,
        isBusy: isFirmwareUpdating,
      });
    });
    return () => { cancelled = true; stop?.(); };
  }, [view, transport, boardDeviceId, connectionId, bootId, association, controlTrusted, panelControl,
    componentId, surfaceRef, blocked]);
  return null;
}
