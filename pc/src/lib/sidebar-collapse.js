/**
 * [Input] Window width, the persisted user choice (localStorage) and keyboard events.
 * [Output] Whether the app sidebar shows as a 64 px icon rail: the user's explicit choice when one exists, otherwise collapsed below the narrow breakpoint.
 * [Pos] lib node in pc/src/lib, consumed by App.jsx.
 * [Sync] If this file changes, update this header.
 */

export const SIDEBAR_COLLAPSED_STORAGE_KEY = "pet-manager.sidebar-collapsed";
/** Below this width the sidebar collapses automatically (matches the former stacked-nav breakpoint). */
export const SIDEBAR_NARROW_QUERY = "(max-width: 1080px)";

/** Saved choice: true / false, or null when the user never toggled. */
export function loadSidebarChoice(storage = globalThis.localStorage) {
  try {
    const raw = storage?.getItem(SIDEBAR_COLLAPSED_STORAGE_KEY);
    return raw === "1" ? true : raw === "0" ? false : null;
  } catch {
    return null;
  }
}

export function saveSidebarChoice(collapsed, storage = globalThis.localStorage) {
  try { storage?.setItem(SIDEBAR_COLLAPSED_STORAGE_KEY, collapsed ? "1" : "0"); } catch {}
}

/** Initial state: an explicit choice wins; otherwise follow the window width. */
export function initialSidebarCollapsed(choice, narrow) {
  return choice === null ? Boolean(narrow) : choice;
}

/**
 * Tracks the breakpoint crossings. Narrowing remembers the state the sidebar had
 * just before it and collapses; widening restores that remembered state.
 * Returns the next collapsed value, or null when the width did not cross.
 * Kept outside React state updaters: an updater may run after later events and
 * must not read mutable closure variables.
 */
export function createSidebarBreakpointTracker(initialNarrow, savedChoice) {
  let narrow = Boolean(initialNarrow);
  // Started narrow: restore the saved choice (or expanded) once widened.
  let beforeNarrow = narrow ? savedChoice === true : null;
  return function onWidthChange(isNarrow, currentCollapsed) {
    if (Boolean(isNarrow) === narrow) return null;
    narrow = Boolean(isNarrow);
    if (narrow) {
      beforeNarrow = Boolean(currentCollapsed);
      return true;
    }
    const restored = beforeNarrow ?? false;
    beforeNarrow = null;
    return restored;
  };
}

/** ⌘\ on macOS, Ctrl+\ elsewhere; ignored while typing or composing text. */
export function isSidebarToggleShortcut(event, isMac) {
  if (!event || event.isComposing || event.repeat) return false;
  if (event.key !== "\\" && event.code !== "Backslash") return false;
  if (event.altKey || event.shiftKey) return false;
  if (isMac ? !event.metaKey || event.ctrlKey : !event.ctrlKey || event.metaKey) return false;
  const target = event.target;
  const tag = typeof target?.tagName === "string" ? target.tagName.toLowerCase() : "";
  return !(target?.isContentEditable || tag === "input" || tag === "textarea" || tag === "select");
}
