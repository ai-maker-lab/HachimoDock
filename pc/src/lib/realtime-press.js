// Native code owns hardware-key admission, cancellation and ACKs. The renderer
// only surfaces an error when it still applies to this idle, visible target.
export function realtimeStartFailure(current, payload, boardDeviceId) {
  if (current?.active || !payload?.boardDeviceId
    || (boardDeviceId && payload.boardDeviceId !== boardDeviceId)
    || typeof payload.error !== "string" || !payload.error.trim()) return current;
  return { ...current, active: false, state: "idle", boardDeviceId: payload.boardDeviceId, error: payload.error };
}
