// One ordering history per desktop library, shared by the center and Wi-Fi
// maintenance. A receipt affects display order only, never device presence or
// the local revision selected for an ID.
const storageKey = "pet-manager:center:device-installs:v1";

export function createInstallHistory(storage = () => window.localStorage) {
  let installs = new Map();
  try {
    const saved = JSON.parse(storage().getItem(storageKey));
    if (saved && typeof saved === "object" && !Array.isArray(saved)) {
      for (const [id, time] of Object.entries(saved)) {
        if (id && Number.isSafeInteger(time) && time > 0) installs.set(id, time);
      }
    }
  } catch { /* Missing or damaged preferences leave the original order intact. */ }

  const listeners = new Set();
  return {
    getSnapshot: () => installs,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    record(id) {
      if (typeof id !== "string" || !id) return;
      installs = new Map(installs).set(id, Date.now());
      try {
        storage().setItem(storageKey, JSON.stringify(Object.fromEntries(installs)));
      } catch { /* Keep session order even if the desktop storage is full. */ }
      for (const listener of listeners) listener();
    },
  };
}

export const componentInstalls = createInstallHistory();
