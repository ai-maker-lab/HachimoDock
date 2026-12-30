/** The compact header owns narrow screens. Its disclosure never changes this preference. */
export const RAIL_KEY = "pet-manager.sidebar-collapsed";
export const WIDE_SIDEBAR = "(min-width: 1081px)";

export function sidebarCollapsed(host = globalThis.window) {
  try { return host?.localStorage.getItem(RAIL_KEY) === "1"; }
  catch { return false; }
}

export function saveSidebarCollapsed(collapsed, host = globalThis.window) {
  try { host.localStorage.setItem(RAIL_KEY, collapsed ? "1" : "0"); }
  catch { /* Storage can be disabled. Keep the live layout usable. */ }
}

export function sidebarShortcut(event) {
  if (event.defaultPrevented || event.isComposing || event.keyCode === 229 || event.repeat
      || event.altKey || event.shiftKey || Boolean(event.metaKey) === Boolean(event.ctrlKey)
      || (event.key !== "\\" && event.code !== "Backslash")) return false;
  const target = event.target;
  return !target?.isContentEditable && !target?.closest?.(
    'input, textarea, select, [role="textbox"], [role="combobox"], [role="dialog"], [aria-modal="true"]'
  );
}
