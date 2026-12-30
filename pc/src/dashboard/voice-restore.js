// Only Rust may select the physical P4 hold key. A stored or unsynced draft
// cannot start a different microphone, disable a live one, or rewrite a map.
export async function requestVoiceControl(invoke, target, retry = false) {
  const control = { ...target, action: retry ? "retry" : "restore", voiceButton: "" };
  const result = await invoke("ensure_device_voice_runtime", { input: { interactive: false, control } });
  if (result?.deferred || result?.unmapped) return { ...result, running: false };
  if (result?.ok === false && result.running === false && result.message) return result;
  if (result?.ok !== true || result.running !== true || !/^(?:sw[123]|encoder_button)\.hold$/.test(result.voiceButton)) {
    throw new Error(result?.message || "设备语音暂不可用，请检查设备连接和语音识别配置。");
  }
  return result;
}

// Legacy boards use only the encoder long press. An unknown reply is not
// evidence of either a binding or its removal.
export function legacyVoiceBinding(reply, boardDeviceId, scope) {
  if (!boardDeviceId || reply?.ok !== true || reply.boardDeviceId !== boardDeviceId) return null;
  const bindings = (reply.config ?? reply).bindings;
  if (!Array.isArray(bindings)) return null;
  const presses = bindings.filter(binding => binding?.event === "button.encoder.long_press");
  if (presses.length !== 1 || !presses[0].action) return null;
  return { scope, mapped: presses[0].action === "voice_ptt" };
}

// A stop always follows a start that already reached the transport. Recheck
// the target before sending a queued start, and reuse confirmed starts only
// within the same connection, boot, Agent and button assignment.
export function createVoiceSignalQueue() {
  let tail = Promise.resolve();
  let latestStart = null;
  return (startKey, current, send) => {
    // If a reply is still outstanding, a concurrent request must share it
    // even on failure. A stop separates two independent start requests.
    if (startKey && latestStart?.key === startKey && (latestStart.sent || latestStart.current())) {
      return latestStart.pending;
    }
    const request = { key: startKey, current, sent: false };
    latestStart = startKey ? request : null;
    request.pending = tail.then(() => {
      if (startKey && !current()) return;
      request.sent = true;
      return send();
    });
    const forget = () => { if (latestStart === request) latestStart = null; };
    tail = request.pending.then(result => {
      if (result?.ok !== true || result?.usbSent === false) forget();
    }, forget);
    return request.pending;
  };
}
