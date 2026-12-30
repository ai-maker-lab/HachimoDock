import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Keyboard } from "lucide-react";
import Button from "../shell/Button";
import {
  createInputSession, followsOnOpen, initialInput, inspectDesktopText, listenWindowKeys, TEXT, TEXT_LIMIT, validInputFlags,
} from "./desktop-input.js";
import "./desktop-input.css";

export default function DesktopInputPanel({ component, boardDeviceId = "", active = true,
  keyTarget = false, library = false, scope = "" }) {
  const flags = component?.desktopInput;
  if (!component?.id || !validInputFlags(flags)) return null;
  const desktopKeys = component.desktopKeys === true && Boolean(flags & TEXT);
  if (library && (!desktopKeys || !keyTarget || !active || !boardDeviceId)) return null;
  return (
    <InputControls
      key={JSON.stringify([component.id, component.versionHash, boardDeviceId, desktopKeys && scope, flags, desktopKeys, library])}
      widgetId={component.id} boardDeviceId={boardDeviceId} flags={flags} active={active}
      desktopKeys={desktopKeys} keyTarget={keyTarget} library={library} name={component.name}
    />
  );
}

function pulseHint({ ready, systemCounter }, listen) {
  if (!ready) return "在设备上打开这个组件后，电脑会自动连接。";
  if (listen && !systemCounter) return "当前系统不支持跨应用计数，可在本页直接按键。";
  return systemCounter ? "在其他应用打字也会联动，只发送敲击次数。关闭详情后仍会跟随，退出客户端时停止。"
    : "当前系统不支持自动计数，可在下方练习区试敲。";
}

function InputControls({ widgetId, boardDeviceId, flags, active, desktopKeys, keyTarget, library, name }) {
  const automatic = followsOnOpen(flags);
  const session = useRef(null);
  const surface = useRef(null);
  const [state, setState] = useState(initialInput);
  const [draft, setDraft] = useState("");
  const [composing, setComposing] = useState(false);
  const { ready, pending, systemCounter, transport } = state;
  const disabled = !active || !ready || Boolean(pending);
  const { bytes, error, valid } = inspectDesktopText(draft);
  const send = (action, text) => session.current?.send(action, text);

  useEffect(() => {
    const owner = createInputSession(invoke, widgetId, boardDeviceId, flags, setState, desktopKeys);
    session.current = owner;
    return () => {
      owner.dispose();
      session.current = null;
    };
  }, [widgetId, boardDeviceId, flags, desktopKeys]);

  useEffect(() => {
    if (!active || !boardDeviceId) return;
    const owner = session.current;
    // Changing window visibility must not discard a pending text receipt.
    let visible = true;
    Promise.resolve().then(() => {
      if (!visible) return;
      return automatic ? owner.status() : owner.send("probe");
    });
    const timer = automatic ? setInterval(() => owner.status(), 1500) : null;
    return () => {
      visible = false;
      if (timer !== null) clearInterval(timer);
    };
  }, [active, automatic, boardDeviceId]);

  // Key-only widgets have no follower status poll. Re-probe on a lost
  // connection only while this revision is still visible and current.
  useEffect(() => {
    if (automatic || !active || !desktopKeys || !keyTarget || !boardDeviceId || ready || pending || !state.error) return;
    const timer = setInterval(() => {
      if (document.visibilityState === "visible" && document.hasFocus()) void session.current?.send("probe");
    }, 3000);
    return () => clearInterval(timer);
  }, [active, automatic, boardDeviceId, desktopKeys, keyTarget, ready, pending, state.error]);

  const listen = active && desktopKeys && keyTarget && ready && state.keysReady;
  useEffect(() => {
    const element = surface.current;
    const owner = session.current;
    if (!listen || !element || !owner) return;
    return listenWindowKeys(element, owner.send);
  }, [listen]);

  if (library) {
    if (!listen) return null;
    return (
      <div className="desktop-input__link" ref={surface} role="status">
        <Keyboard size={16} aria-hidden="true" />
        <span>当前按键联动 · {name}　仅在本页空白处响应，输入框内暂停。</span>
      </div>
    );
  }

  function practice(event) {
    if (event.repeat || event.nativeEvent.isComposing || event.ctrlKey || event.metaKey || event.altKey
      || event.key === "Tab" || event.key === "Escape") return;
    void send("tap");
  }

  return (
    <section className="desktop-input" aria-label="电脑输入" ref={surface}>
      <div className="desktop-input__row">
        <h4><Keyboard size={16} aria-hidden="true" />电脑输入</h4>
        {ready && <span className="desktop-input__badge" role="status">
          {transport === "wifi" ? "Wi-Fi" : "USB"} {automatic && systemCounter ? "自动跟随中" : "已连接"}
        </span>}
        {!automatic && <Button size="small" variant="ghost" disabled={!boardDeviceId || !active || Boolean(pending)}
          loading={pending === "probe"} loadingLabel="检测中…" onClick={() => send("probe")}>刷新状态</Button>}
      </div>
      {!boardDeviceId && <p>请通过 USB 或已配对的 Wi-Fi 连接设备，再在设备上打开这个组件。</p>}
      {automatic && boardDeviceId && (
        <>
          <div className="desktop-input__row">
            {!state.error && <p>{pulseHint(state, listen)}</p>}
            {ready && <Button size="small" disabled={disabled} onClick={() => send("tap")}>试敲</Button>}
          </div>
          {ready && !systemCounter && !listen && (
            <input readOnly className="desktop-input__field" aria-label="按键练习区"
              placeholder="点击这里练习敲击，仅在此处接收按键次数"
              disabled={!active || (Boolean(pending) && pending !== "tap")} onKeyDown={practice} />
          )}
        </>
      )}
      {desktopKeys && <p>{listen
        ? "按键联动中。在「我的组件」或本页空白处直接按键，输入框和其他应用中的键名不会发送。"
        : "将此版本同步到设备并打开，确认连接后即可在本页直接按键。"}</p>}
      {!!(flags & TEXT) && (
        <>
          <textarea className="desktop-input__field" rows={2} aria-label="发给组件的文字"
            placeholder="仅点击“发送文字”后才会把这里的内容发给组件"
            value={draft} readOnly={!active || !boardDeviceId || pending === "text"} autoComplete="off" spellCheck={false}
            onCompositionStart={() => setComposing(true)} onCompositionEnd={() => setComposing(false)}
            onChange={(event) => setDraft(event.target.value)} />
          <div className="desktop-input__row">
            <p className={error ? "desktop-input__error" : ""}>{error} {bytes} / {TEXT_LIMIT} 字节</p>
            <Button size="small" variant="primary" disabled={disabled || !valid || composing}
              loading={pending === "text"} loadingLabel="发送中…" onClick={async () => {
                if (!composing && await send("text", draft)) setDraft("");
              }}>发送文字</Button>
          </div>
          {state.textUnconfirmed && <p role="alert" className="desktop-input__error">
            设备未确认收到文字。草稿已保留，请先检查设备，避免重复发送。
          </p>}
        </>
      )}
      {state.error ? <p role="alert" className="desktop-input__error">{state.error}</p>
        : state.message && <p role="status">{state.message}</p>}
    </section>
  );
}
