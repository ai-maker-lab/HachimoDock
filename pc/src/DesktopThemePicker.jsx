/** One preference shared by the settings gallery and the sidebar shortcut. */
import React, { useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import { Check, ChevronDown, Palette } from "lucide-react";
import {
  DESKTOP_THEMES, desktopThemeUnsaved, getDesktopTheme, rememberDesktopThemeIntro,
  savedDesktopTheme, selectDesktopTheme, subscribeDesktopTheme,
} from "./lib/desktop-theme.js";
import "./desktop-theme-picker.css";

function useTheme() {
  return useSyncExternalStore(subscribeDesktopTheme, getDesktopTheme, getDesktopTheme);
}

export default function DesktopThemePicker({ compact = false }) {
  const current = useTheme();
  const saveFailed = useSyncExternalStore(subscribeDesktopTheme, desktopThemeUnsaved, desktopThemeUnsaved);
  return (
    <div className="desktop-theme-picker">
      <div role="radiogroup" aria-label={compact ? "快速切换外观" : "客户端外观"} className="desktop-theme-picker__choices">
        {DESKTOP_THEMES.map(({ id, name }) => (
          <label key={id} className="desktop-theme-choice" title={compact ? name : undefined}>
            <input type="radio" name={compact ? "sidebar-theme" : "desktop-theme"} value={id}
              checked={current === id} onChange={() => selectDesktopTheme(id)}
              onClick={current === id ? () => selectDesktopTheme(id) : undefined} />
            <span className="desktop-theme-choice__body">
              <span className="desktop-theme-choice__preview" data-preview={id} aria-hidden="true" />
              {name}
              <span className="desktop-theme-choice__tick" aria-hidden="true">
                {current === id && <Check size={12} strokeWidth={3} />}
              </span>
            </span>
          </label>
        ))}
      </div>
      {saveFailed && <p role="status">外观已切换，但未能保存。重启客户端后可能需要重新选择。</p>}
    </div>
  );
}

export function SidebarThemePicker({ children }) {
  const current = useTheme();
  // First launch shows the choices until confirmation or dismissal. A radio
  // already checked by default can be confirmed by clicking it again.
  const [panel, setPanel] = useState(() => savedDesktopTheme() ? "closed" : "intro");
  const open = panel !== "closed";
  const root = useRef(null);
  const toggle = useRef(null);
  const panelId = useId();

  useEffect(() => {
    if (panel === "intro") rememberDesktopThemeIntro();
  }, [panel]);

  useEffect(() => {
    if (!open) return;
    const node = root.current;
    return subscribeDesktopTheme(() => {
      // Keep the save error in view if storage is unavailable.
      if (desktopThemeUnsaved()) return;
      if (node.contains(document.activeElement)) toggle.current.focus({ preventScroll: true });
      setPanel("closed");
    });
  }, [open]);

  useEffect(() => {
    if (panel !== "open") return;
    const node = root.current;
    const close = () => setPanel("closed");
    const closeOutside = event => {
      if (!node.contains(event.target)) close();
    };
    const narrow = window.matchMedia("(max-width: 1080px)");
    narrow.addEventListener("change", close);
    document.addEventListener("pointerdown", closeOutside, true);
    document.addEventListener("focusin", closeOutside);
    // Reveal short-window choices inside the sidebar only. The active page
    // keeps its scroll position and any unsaved editing session.
    const sidebar = node.parentElement;
    const extra = node.getBoundingClientRect().bottom - sidebar.getBoundingClientRect().bottom;
    if (extra > 0) sidebar.scrollTop += extra + 10;
    return () => {
      narrow.removeEventListener("change", close);
      document.removeEventListener("pointerdown", closeOutside, true);
      document.removeEventListener("focusin", closeOutside);
    };
  }, [panel]);

  return (
    <div className="sidebar-theme" ref={root} onKeyDown={event => {
      if (open && event.key === "Escape") {
        event.stopPropagation();
        setPanel("closed");
        toggle.current.focus({ preventScroll: true });
      }
    }}>
      <button type="button" ref={toggle} className="sidebar-theme__toggle" aria-controls={panelId}
        aria-expanded={open} onClick={event => {
          // WebKit does not focus a button on pointer activation. Keep Escape
          // and Tab inside the picker when the user explicitly opens it.
          if (!open) event.currentTarget.focus({ preventScroll: true });
          setPanel(open ? "closed" : "open");
        }}>
        <Palette size={18} aria-hidden="true" />外观
        <span>{DESKTOP_THEMES.find(item => item.id === current).name}</span>
        <ChevronDown size={15} aria-hidden="true" />
      </button>
      <div id={panelId} hidden={!open}>
        {open && <DesktopThemePicker compact />}
      </div>
      {children}
    </div>
  );
}
