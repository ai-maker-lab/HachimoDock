// A view is a subscriber, never the owner of a paid action. Retain no files or credentials.
const active = new Map();
const observers = new Set();
export const currentAction = id => active.get(id);
export function observeActions(fn) {
  observers.add(fn);
  return () => observers.delete(fn);
}
function notify(job, result) {
  for (const observer of observers) {
    try { observer(job, result); } catch { /* A stale view cannot break a write. */ }
  }
}
export function claimAction(job) {
  if (active.has(job.appearanceId)) return false;
  active.set(job.appearanceId, job);
  notify(job);
  return true;
}
export function publishAction(job, result) {
  if (active.get(job.appearanceId) !== job) return;
  if (result) active.delete(job.appearanceId);
  notify(job, result);
}
export function assertNoActiveAction(id) {
  if (active.has(id)) throw new Error("此形象的动作正在生成，请等生成结束后再操作。");
}

// A lost reply is not evidence that the provider rejected a paid request.
// Keep only a flag per action, never a credential, prompt, image or result URL.
const pending = new Map();
function flagKey(job) {
  return "pet-manager:unconfirmed-action:" + JSON.stringify([job.appearanceId, job.family]);
}
export function hasUnconfirmedRequest(job) {
  const key = flagKey(job);
  if (pending.has(key)) return pending.get(key);
  try { return localStorage.getItem(key) === "1"; } catch { return false; }
}
export function markUnconfirmedRequest(job, value) {
  const key = flagKey(job);
  try {
    if (value) localStorage.setItem(key, "1");
    else localStorage.removeItem(key);
    pending.delete(key);
  } catch {
    pending.set(key, value);
  }
}
