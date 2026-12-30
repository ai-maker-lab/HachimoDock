export const PULSES = 1;
export const TEXT = 2;
export const TEXT_LIMIT = 192;

export function validInputFlags(flags) {
  return flags === PULSES || flags === TEXT || flags === (PULSES | TEXT);
}

export function followsOnOpen(flags) {
  return validInputFlags(flags) && Boolean(flags & PULSES);
}

const keyCode = /^(?:Key[A-Z]|Digit[0-9]|Arrow(?:Up|Down|Left|Right)|Enter|Space|Backspace|Delete|Home|End|PageUp|PageDown|Insert|F(?:[1-9]|1[0-2])|Numpad(?:[0-9]|Add|Subtract|Multiply|Divide|Decimal|Enter)|Minus|Equal|BracketLeft|BracketRight|Backslash|Semicolon|Quote|Comma|Period|Slash|Backquote)$/;

// A text mailbox alone does not grant access to physical key names. Match
// the active installed revision against an unambiguous local declaration.
export function desktopKeyOwner(inventory, scope, entries) {
  if (!scope || inventory?.scope !== scope || inventory.freshness !== "live"
    || !inventory.activeWidgetId || !Array.isArray(inventory.items) || !Array.isArray(entries)) return null;
  const live = inventory.items.filter(item => item.active);
  if (live.length !== 1 || live[0].id !== inventory.activeWidgetId
    || live[0].manifestState !== "valid" || !live[0].version) return null;
  const matches = entries.filter(item => item.id === live[0].id && item.version === live[0].version);
  const [entry] = matches;
  if (matches.length !== 1 || entry.valid !== true || !entry.versionHash || entry.desktopKeys !== true
    || !validInputFlags(entry.desktopInput) || !(entry.desktopInput & TEXT)) return null;
  return entry;
}

const interactive = 'button, a[href], input, textarea, select, label, summary, iframe, [contenteditable], [role="button"], [role="textbox"], [role="combobox"], [role="searchbox"], [role="switch"], [role="menuitem"], [role="tab"], [role="checkbox"], [role="radio"], [tabindex]:not([tabindex="-1"])';

export function listenWindowKeys(surface, send) {
  const doc = surface.ownerDocument;
  // WebKit may keep focus on the enclosing main/dialog after a button click.
  // Hold until a new pointer gesture outside a control. Never retain the target.
  let onControl = false;
  const pointer = event => {
    onControl = event.composedPath().some(node => node.matches?.(interactive));
  };
  const key = event => {
    if (!onControl) void send("key", event, surface);
  };
  doc.addEventListener("pointerdown", pointer, true);
  doc.addEventListener("keydown", key);
  return () => {
    doc.removeEventListener("pointerdown", pointer, true);
    doc.removeEventListener("keydown", key);
  };
}

// Only bare focus in this visible component view is eligible. In particular,
// a key in a control, an editor, a nested dialog or a preview belongs to it.
// Do not intercept browser actions, inspect event.key, or retain the event.
export function windowKey(event, surface) {
  const doc = surface?.ownerDocument;
  const target = event?.target;
  if (!doc || !surface.isConnected || !target || event.currentTarget !== doc
    || doc.visibilityState !== "visible" || !doc.hasFocus() || doc.activeElement !== target
    || event.type !== "keydown" || event.isTrusted !== true || event.defaultPrevented || event.repeat
    || event.isComposing || event.keyCode === 229 || event.composedPath?.()[0] !== target
    || typeof event.code !== "string" || !keyCode.test(event.code)) return "";
  const dialog = surface.closest('[role="dialog"]');
  if (target !== doc.body && target !== dialog && !target.matches?.("main.app-content")) return "";
  if (target.isContentEditable || target.matches?.(interactive) || doc.designMode === "on" || !surface.getClientRects().length
    || surface.closest('[hidden], [inert], [aria-hidden="true"]')) return "";
  for (const overlay of doc.querySelectorAll('dialog[open], [role="dialog"], [role="alertdialog"], [aria-modal="true"]')) {
    if (overlay !== dialog && overlay.getClientRects().length) return "";
  }
  if (event.getModifierState?.("AltGraph")) return "";
  return [event.ctrlKey && "ctrl", event.altKey && "alt", event.shiftKey && "shift",
    event.metaKey && "meta", event.code].filter(Boolean).join("+");
}

export function inspectDesktopText(text) {
  if (typeof text !== "string") return { bytes: 0, error: "", valid: false };
  const bytes = new TextEncoder().encode(text).length;
  let error = "";
  if (bytes > TEXT_LIMIT) error = "文字过长，请分次发送。";
  else if (text.startsWith("\tHACHI-KEY/1\t")) error = "文字开头与键位标识冲突，请修改后发送。";
  else if (/[\u0000-\u0008\u000b-\u001f\u007f\ud800-\udfff]/u.test(text)) {
    error = "包含不支持的字符。可以使用换行和制表符。";
  }
  return { bytes, error, valid: bytes > 0 && !error };
}

const disconnected = {
  ready: false, running: false, systemCounter: false, transport: "", keysReady: false,
  pending: "", error: "", message: "",
};
export const initialInput = { ...disconnected, textUnconfirmed: false };

// One panel owns one device and package revision. Never replay user input on a new target.
export function createInputSession(invoke, widgetId, boardDeviceId, flags, render, desktopKeys = false) {
  const automatic = followsOnOpen(flags);
  const hasTarget = Boolean(widgetId && boardDeviceId && validInputFlags(flags));
  let state = initialInput;
  let disposed = false;
  let revision = 0;
  let queuedTaps = 0;
  let checking = false;
  let keySession = "";
  const update = (patch) => {
    state = { ...state, ...patch };
    render(state);
  };
  const call = (action, text) => invoke("component_desktop_input", {
    widgetId, expectedBoardDeviceId: boardDeviceId, action,
    ...(action === "key" ? { expectedKeySession: keySession } : {}),
    ...(action === "text" || action === "key" ? { text } : {}),
  });

  function connection(result, action) {
    if (result?.flags !== flags || !["usb", "wifi"].includes(result.transport)) return null;
    if (automatic && result.running !== true) return null;
    if (action === "status" || action === "probe") {
      keySession = desktopKeys === true && (flags & TEXT) && typeof result.keySession === "string"
        && /^[0-9a-f]{32}$/.test(result.keySession) ? result.keySession : "";
    }
    return { ready: true, running: automatic, systemCounter: result.systemCounter === true,
      keysReady: Boolean(keySession), transport: result.transport, error: "" };
  }

  // The native follower runs independently of the panel. Polls only observe that
  // session and must not change the outcome of an explicit text submission.
  async function status() {
    if (disposed || !hasTarget || !automatic || checking || state.pending) return;
    checking = true;
    const current = ++revision;
    try {
      const result = await call("status");
      if (disposed || current !== revision) return;
      update(connection(result, "status") ?? disconnected);
    } catch {
      if (!disposed && current === revision) {
        update({ ...disconnected, error: "暂时无法确认跟随状态，正在自动重试。" });
      }
    } finally {
      checking = false;
    }
  }

  function fail(action, error) {
    queuedTaps = 0;
    const manualError = typeof error === "string" && error ? error : "设备未确认，请检查连接并刷新。";
    const followError = action === "tap" ? "试敲未得到确认，正在重新检测连接。" : "";
    const keyError = automatic ? "设备未确认按键，正在重新检测连接。" : "设备未确认按键，请刷新状态。";
    update({ ...disconnected, error: action === "key" ? keyError : automatic ? followError : manualError,
      textUnconfirmed: action === "text" || state.textUnconfirmed });
    return false;
  }

  async function send(action, text, surface) {
    if (disposed || !hasTarget) return false;
    if (action === "probe") {
      if (automatic) return false;
    } else if (action === "tap") {
      if (!automatic || !state.ready) return false;
    } else if (action === "text") {
      if (!state.ready || !(flags & TEXT) || !inspectDesktopText(text).valid) return false;
    } else if (action === "key") {
      if (!state.ready || !state.keysReady || !(flags & TEXT) || desktopKeys !== true) return false;
      text = windowKey(text, surface);
      if (!text) return false;
    } else {
      return false;
    }
    if (state.pending) {
      // Buffer counts only. Bound practice-area bursts without retaining keyboard events.
      if (action === "tap" && state.pending === "tap" && queuedTaps < 8) queuedTaps++;
      if (action === "key" && state.pending === "key") {
        update({ message: "设备仍在确认上一个按键，期间的按键未发送。" });
      }
      return false;
    }
    ++revision;
    update({ pending: action, error: "", message: "" });
    try {
      const response = await call(action, text);
      if (disposed) return false;
      if (action === "key" && response?.keyBusy === true) {
        update({ pending: "", message: "设备正在接收其他输入，本次按键未发送。" });
        return false;
      }
      const link = connection(response, action);
      if (!link) return fail(action, "请确认设备正在运行此版本的组件，然后刷新。");
      update({
        ...link, pending: "",
        textUnconfirmed: action !== "text" && state.textUnconfirmed,
        message: action === "text" ? "文字已发送。" : action === "tap" ? "已试敲。" : state.message,
      });
      if (queuedTaps) {
        queuedTaps--;
        void send("tap");
      }
      return true;
    } catch (error) {
      if (disposed) return false;
      return fail(action, error);
    }
  }

  return { send, status, dispose() { disposed = true; queuedTaps = 0; keySession = ""; } };
}
