/** Desktop-only appearance preference, restored before the first React render. */
// Start this season once on both upgrades and clean installs. Older clients
// keep their own saved preference, including the Christmas release's v2 key.
export const DESKTOP_THEME_KEY = "pet-manager.desktop-theme.v3";
const DEFAULT_DESKTOP_THEME = "strawberry";
export const DESKTOP_THEMES = [
  { id: "strawberry", name: "欢乐元旦" },
  { id: "apricot", name: "杏酪暖阳" },
  // Keep the theme ID stable for the embedded community.
  { id: "pine", name: "松枝圣诞" },
  { id: "classic", name: "经典简洁" },
];

function normalizeTheme(value) {
  return DESKTOP_THEMES.some(theme => theme.id === value) ? value : DEFAULT_DESKTOP_THEME;
}

// The sidebar and settings page can stay mounted together. Notify both without
// remounting the app or waiting for a storage event (not fired in this window).
const subscribers = new Set();
const unsaved = new WeakSet();

export function subscribeDesktopTheme(callback) {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

export function getDesktopTheme(host = globalThis.window) {
  return normalizeTheme(host?.document.documentElement.dataset.desktopTheme);
}

export function desktopThemeUnsaved(host = globalThis.window) {
  return unsaved.has(host);
}

function applyTheme(host, theme, saved) {
  host.document.documentElement.dataset.desktopTheme = theme;
  if (saved) unsaved.delete(host);
  else unsaved.add(host);
  for (const notify of subscribers) notify();
}

export function savedDesktopTheme(host = globalThis.window) {
  try {
    const value = host?.localStorage.getItem(DESKTOP_THEME_KEY);
    return DESKTOP_THEMES.find(theme => theme.id === value)?.id;
  } catch {
    // Storage restrictions must never prevent the client from starting.
    return undefined;
  }
}

export function restoreDesktopTheme(host = window) {
  applyTheme(host, savedDesktopTheme(host) ?? DEFAULT_DESKTOP_THEME, true);
}

// Remember the default once the picker mounts, even if the user leaves it
// alone. Do not notify subscribers here: this first introduction stays open.
export function rememberDesktopThemeIntro(host = window) {
  try {
    const previous = host.localStorage.getItem(DESKTOP_THEME_KEY);
    if (!DESKTOP_THEMES.some(theme => theme.id === previous)) {
      host.localStorage.setItem(DESKTOP_THEME_KEY, DEFAULT_DESKTOP_THEME);
    }
  } catch {
    // Keep the picker usable when WebView storage is blocked.
  }
}

export function selectDesktopTheme(value, host = window) {
  const theme = normalizeTheme(value);
  // Keep the live choice even when the WebView cannot persist it.
  let saved = true;
  try {
    host.localStorage.setItem(DESKTOP_THEME_KEY, theme);
  } catch {
    saved = false;
  }
  applyTheme(host, theme, saved);
  return saved;
}
