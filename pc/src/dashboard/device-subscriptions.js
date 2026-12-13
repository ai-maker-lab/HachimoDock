import { listen } from "@tauri-apps/api/event";

// Registration and removal both cross IPC. A retired handler must already
// be inert even if either round trip is still pending.
export function createDeviceSubscriptions(register = listen) {
  let disposed = false;
  const subscriptions = new Set();
  const retries = new Set();
  async function remove(stop) {
    try { await stop(); }
    catch { console.warn("[device] event cleanup failed"); }
  }
  async function subscribe(name, handler, delay = 500) {
    if (disposed) return;
    try {
      const stop = await register(name, event => { if (!disposed) handler(event); });
      if (disposed) void remove(stop);
      else subscriptions.add(stop);
    } catch {
      if (disposed) return;
      console.warn("[device] event subscription failed", name);
      const timer = setTimeout(() => {
        retries.delete(timer);
        void subscribe(name, handler, Math.min(delay * 2, 10000));
      }, delay);
      retries.add(timer);
    }
  }
  function dispose() {
    disposed = true;
    for (const timer of retries) clearTimeout(timer);
    for (const stop of subscriptions) void remove(stop);
    retries.clear();
    subscriptions.clear();
  }
  return { subscribe, dispose };
}
