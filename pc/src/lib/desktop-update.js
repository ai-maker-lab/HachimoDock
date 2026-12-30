// The native side resolves the repository, verifies every byte and prompts
// again. The renderer can only accept the exact release last offered.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
export function createDesktopUpdate(call, onProgress) {
  let state = { phase:"idle", release:null, percent:0, message:"" };
  const watchers = new Set();
  const patch = changes => {
    state = { ...state, ...changes };
    for (const watcher of watchers) watcher();
  };
  const active = () => ["checking","installing","restarting"].includes(state.phase);
  return {
    getSnapshot: () => state,
    subscribe(fn) { watchers.add(fn); return () => watchers.delete(fn); },
    async check(quiet=false) {
      if (active()) return;
      patch({phase:"checking", message:"", percent:0});
      try {
        const result = await call("check_desktop_update");
        if (!result?.currentVersion) throw Error("invalid result");
        patch({phase:result.release?"available":"latest", release:result.release || null});
      } catch (e) {
        patch({phase:quiet?"idle":"error", release:null, message:quiet?"":(typeof e==="string"?e:"无法检查更新，请稍后重试")});
      }
    },
    async cancel() {
      if (state.phase!=="installing" || !state.downloading || state.cancelling) return;
      patch({cancelling:true});
      try {
        const cancelled = await call("cancel_desktop_update");
        if (!cancelled && state.phase==="installing") patch({cancelling:false});
      } catch { if (state.phase==="installing") patch({cancelling:false}); }
    },
    async install() {
      if (state.phase !== "available" || !state.release) return;
      const expected = state.release;
      patch({phase:"installing", percent:0, message:"", downloading:false, cancelling:false});
      let stop;
      try {
        stop = await onProgress("desktop-update-progress", ({payload}) => {
          if (state.phase==="installing" && Number.isInteger(payload) && payload>=state.percent && payload<=100)
            patch({percent:payload,downloading:payload<100});
        });
        await call("install_desktop_update", {expected});
        patch({phase:"restarting"});
      } catch (e) {
        patch({phase:e==="已取消更新"?"available":"error", message:typeof e==="string"?e:"更新未完成，请重新检查"});
      } finally { stop?.(); }
    }
  };
}
export const desktopUpdate = createDesktopUpdate(invoke,listen);

// Only the main local app checks. A background check never starts a download.
export function scheduleDesktopCheck() {
  if (!globalThis.window?.__TAURI_INTERNALS__) return () => {};
  let disposed=false, timer;
  const key="hachimi.desktopUpdate.checked";
  const day=86400000;
  const schedule = delay => { if (!disposed) timer=setTimeout(check,delay); };
  async function check() {
    const {phase}=desktopUpdate.getSnapshot();
    if (!["idle","latest"].includes(phase)) {
      schedule(3600000);
      return;
    }
    try {
      const elapsed=Date.now()-Number(localStorage.getItem(key));
      if (elapsed>=0 && elapsed<day) {
        schedule(day-elapsed);
        return;
      }
    } catch {}
    await desktopUpdate.check(true);
    const result=desktopUpdate.getSnapshot().phase;
    if (result==="latest") {
      try { localStorage.setItem(key,String(Date.now())); } catch {}
    }
    // A recreated WebView must be able to rediscover an outstanding offer.
    schedule(result==="idle"?3600000:day);
  }
  schedule(25000);
  return ()=>{ disposed=true; clearTimeout(timer); };
}
