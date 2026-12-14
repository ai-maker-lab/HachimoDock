// Only readiness probes are repeatable. ASR access and the device command
// are deliberately outside this loop, including when an ACK is lost.
const retryDelays = [500, 1500, 3000, 5000];

function wait(ms, signal) {
  return new Promise(resolve => {
    const done = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", done);
      resolve();
    };
    const timer = setTimeout(done, ms);
    signal.addEventListener("abort", done, { once: true });
  });
}

export async function waitForVoiceBridge(ensure, current, signal, sleep = wait) {
  for (let attempt = 0; current() && !signal.aborted; attempt++) {
    try {
      const result = await ensure({ fresh: true });
      if (result?.running) return;
      throw new Error(result?.message || "本地 Bridge 未启动");
    } catch (error) {
      if (!current() || signal.aborted) return;
      if (attempt >= retryDelays.length) throw error;
      await sleep(retryDelays[attempt], signal);
    }
  }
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
