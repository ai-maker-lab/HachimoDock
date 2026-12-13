import { useCallback, useContext, useEffect, useLayoutEffect, useRef } from "react";
import { DeviceContext } from "../shell/DeviceContext.jsx";
import { appearanceTarget, deliverAppearance } from "./appearance-delivery.js";

const useTargetEffect = typeof window === "undefined" ? useEffect : useLayoutEffect;

export function useAppearanceDelivery(usb, wifi, boundBoard, appearanceId) {
  const device = useContext(DeviceContext);
  const target = appearanceTarget(usb, wifi, boundBoard);
  const scope = JSON.stringify([target, appearanceId]);
  const latest = useRef(device);
  useTargetEffect(() => { latest.current = device; }, [device]);
  const current = useRef(null);
  const pending = useRef(null);
  useTargetEffect(() => {
    const owner = { target, appearanceId };
    current.current = owner;
    return () => { current.current = null; };
  }, [scope]);

  const send = useCallback(async () => {
    const owner = current.current;
    if (!owner?.target || pending.current) return null;
    const requestId = crypto.randomUUID();
    pending.current = requestId;
    try {
      const { appearances, applyDesktopPet } = latest.current;
      // A new detail record can exist before the provider has reloaded its
      // persona and voice data. Resolve that record before changing the device.
      let selected = appearances.find(row => row.id === owner.appearanceId);
      if (!selected) {
        const refreshed = await latest.current.refreshAppearances();
        if (current.current !== owner) return null;
        selected = refreshed.find(row => row.id === owner.appearanceId);
        if (!selected) throw new Error("找不到待传输的形象，请刷新形象列表。");
      }
      const message = await deliverAppearance(applyDesktopPet, owner.target, selected, requestId,
        () => current.current === owner);
      return current.current === owner ? message : null;
    } catch (error) {
      if (current.current === owner) throw error;
      return null;
    } finally {
      pending.current = null;
    }
  }, []);
  const cancel = useCallback(() => pending.current
    ? latest.current.cancelAppearanceSync(pending.current)
    : Promise.resolve({ requested: false }), []);
  return { available: !!target && !!appearanceId && !!device?.applyDesktopPet, send, cancel };
}
