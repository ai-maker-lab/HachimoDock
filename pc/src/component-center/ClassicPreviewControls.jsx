import React, {useRef} from "react";
import {resolvePhysicalControls} from "./wasm-preview/input.mjs";
import "./classic-preview.css";

// Keep the preview local to its focusable screen. Buttons and the keyboard
// both enter AppSurface through its existing input/confirmation checks.
export default function ClassicPreviewControls({bindings, reservedEvents, enabled, confirming, inputAction, allowed, children}) {
  const screen = useRef(null);
  const controls = resolvePhysicalControls(bindings, reservedEvents);
  const available = control => enabled && (confirming
    ? ["button.sw1.short_press", "button.sw2.short_press"].includes(control.event)
    : allowed(control.action));
  function keyDown(e) {
    if (!enabled || e.target !== e.currentTarget || e.defaultPrevented || e.nativeEvent.isComposing
        || e.keyCode === 229 || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    const control = controls.find(item => item.code && item.code === e.code)
      || (["Space", "Enter"].includes(e.code) && controls.find(item => item.code === "KeyZ"));
    if (!control) return;
    e.preventDefault();
    e.stopPropagation();
    if (!e.repeat && available(control)) inputAction.current?.(control.action);
  }
  return <div className="classic-preview">
    <div className="classic-preview__screen" ref={screen} role="group" aria-label="游戏试玩画面"
      tabIndex={enabled ? 0 : -1} onKeyDown={keyDown}
      onPointerDownCapture={e => {
        if (enabled && e.button === 0 && !e.target.closest('[role="button"],[role="slider"]')) {
          screen.current.focus({preventScroll: true});
        }
      }}>
      {children}
    </div>
    {controls.length > 0 && <>
      <div className="classic-preview__controls" role="group" aria-label="试玩按键">
        {controls.map(control => <button key={control.event} type="button" className="btn-secondary"
          disabled={!available(control)} title={control.event}
          onClick={e => {
            if (e.detail) screen.current.focus({preventScroll: true});
            inputAction.current?.(control.action);
          }}><kbd>{control.keyLabel}</kbd>{control.label || control.action}</button>)}
      </div>
      <p>点击画面后可用标注的按键试玩。按 Esc 关闭详情。</p>
    </>}
  </div>;
}
