/**
 * [Input] Public quota windows reported by the Rust providers, in milliseconds.
 * [Output] One primary dial and independent detail rows. Native WorkBuddy has no historical fallback.
 * [Sync] pc/src/dashboard/.folder.md
 */
const quotaStates = {
  unavailable: { indicator: "暂缺", reason: "暂无额度数据" },
  waiting: { indicator: "等待", reason: "等待客户端启动" },
  unlinked: { indicator: "未连", reason: "未关联套餐" },
  unsupported: { indicator: "暂无", reason: "暂不支持读取额度" },
  pending: { indicator: "•••", reason: "正在查询额度" },
  error: { indicator: "失败", reason: "额度查询失败" },
  stale: { indicator: "过期", reason: "上次数据已过期" },
  balance: { indicator: "余额", reason: "暂无余额数据" },
  reset: { indicator: "重置", reason: "周期已重置，等待新数据" },
  off: { indicator: "关闭", reason: "已关闭额度查询" },
};

// One scope for the renderer and the IPC request. Selecting another current
// target within the same queue leaves the quota subscription intact.
export function followedQuotaIds(agents, enabledAgents) {
  const followed = new Set([...enabledAgents].slice(0, 3));
  return [...new Set(agents.filter(a => a.detected === true && followed.has(a.id)).map(a => a.id))];
}

// A current, explicitly supported web capability is required. Never show a
// legacy login prompt or a previous web account's usage to a native client.
export function hasQuotaPage(agentId, selectedSource, page, platform = globalThis.navigator) {
  if (selectedSource !== "official" || !["doubao-work", "workbuddy"].includes(agentId)) return false;
  const system = [platform?.userAgentData?.platform, platform?.platform, platform?.userAgent].join(" ");
  if (/\b(?:windows|win32|win64|winnt)\b/i.test(system)) return false;
  if (agentId === "workbuddy" && /Macintosh|MacIntel|macOS/i.test(system)) return false;
  return [page?.openLabel, page?.waitingLabel].every(label =>
    typeof label === "string" && label.trim() && label.length <= 32);
}

export function quotaSnapshot(row, platform) {
  if (row.selectedSource !== "official" || hasQuotaPage(row.agentId, row.selectedSource, row.quotaPage, platform)) {
    return row;
  }
  return { agentId: row.agentId, status: "unavailable", windows: [],
    detail: "额度来源与当前版本不一致，请从系统托盘退出旧版后重新打开客户端。" };
}

const validTime = value => Number.isSafeInteger(value) && value > 0 && value <= 8.64e15;
const quantity = new Intl.NumberFormat("zh-CN", { maximumFractionDigits: 3 });
const amount = value => value > 0 && value < 0.001 ? "<0.001" : quantity.format(value);

export function quotaView(record, now) {
  // A stale desktop sample may belong to the previous WorkBuddy account.
  const discard = record?.agentId === "workbuddy" && record.selectedSource === "native"
    && record.status === "stale";
  const status = discard ? "unavailable" : record?.status;
  const balance = status === "balance";
  const detail = !discard && typeof record?.detail === "string" ? record.detail.trim() : "";
  const windows = [];
  let expired = false;
  if ((status === "ok" || status === "stale") && Array.isArray(record.windows)) {
    // Bonus points are supplementary detail, never a replacement dial after reset.
    for (const w of record.agentId === "workbuddy" ? record.windows.slice(0, 1) : record.windows) {
      if (!w?.label || typeof w.label !== "string" || !Number.isFinite(w.usedPercent)
        || w.usedPercent < 0 || w.usedPercent > 100) continue;
      if (w.resetsAt != null) {
        if (!validTime(w.resetsAt)) continue;
        if (w.resetsAt <= now) {
          expired = true;
          continue;
        }
      }
      const units = Number.isFinite(w.used) && Number.isFinite(w.total) && w.used >= 0 && w.total > 0
        ? `${amount(w.used)} / ${amount(w.total)} ${w.unit || ""}`.trim() : "";
      const underOne = w.lessThanOne === true && w.usedPercent < 1;
      windows.push({ ...w, units, underOne, usedText: underOne ? "<1%" : percent(w.usedPercent),
        remainingText: underOne ? ">99%" : percent(100 - w.usedPercent) });
    }
  }
  const stale = status === "stale";
  const off = status === "unlinked" && record.selectedSource === "off";
  const waiting = record?.status === "unavailable" && record.waitingForClient === true;
  const reset = expired && !windows.length;
  const state = reset ? "reset" : off ? "off" : waiting ? "waiting" : status;
  const face = Object.hasOwn(quotaStates, state) ? quotaStates[state] : quotaStates.unavailable;
  const hasReading = windows.length > 0 || (balance && detail !== "");
  const observedAt = hasReading && validTime(record?.observedAt) ? record.observedAt : null;
  const value = !stale && windows.length ? windows[0].usedPercent : null;
  return {
    windows,
    value,
    indicator: value == null ? face.indicator : "",
    reason: (balance || off || waiting) && detail ? detail : face.reason,
    stale,
    balance,
    detail: balance || off || waiting || reset ? "" : detail,
    observedAt,
    stamp: observedAt
      ? `${stale || record.refreshing ? "上次读取" : "最近读取"} ${localStamp(observedAt)}` : "",
  };
}

export function percent(value, compact = false) {
  // A nonzero fraction must never advertise a fresh or exhausted allowance.
  if (value > 0 && value < 1) return "<1%";
  if (value > 99 && value < 100) return ">99%";
  return `${compact ? Math.round(value) : quantity.format(value)}%`;
}

export function dialTicks(value) {
  if (value === 0) return 0;
  if (value === 100) return 32;
  return Math.min(31, Math.max(1, Math.round(value * 32 / 100)));
}

export function resetLabel(reset, now) {
  if (!reset) return "重置时间未知";
  const minutes = Math.ceil((reset - now) / 60000);
  if (minutes <= 0) return "等待新数据";
  if (minutes < 60) return `${minutes} 分钟后重置`;
  if (minutes < 1440) {
    const rest = minutes % 60;
    return `${Math.floor(minutes / 60)} 小时${rest ? ` ${rest} 分` : ""}后重置`;
  }
  return `${localStamp(reset)} 重置`;
}

export function localStamp(at) {
  const date = new Date(at);
  const pad = value => String(value).padStart(2, "0");
  return `${date.getMonth() + 1}/${date.getDate()} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function placeQuotaPanel(anchor, panel, width, height) {
  const margin = 10;
  const fit = (value, max) => Math.max(margin, Math.min(value, max - margin));
  let left = anchor.left - 12, top = anchor.top - panel.height - 18;
  if (top < margin) top = anchor.bottom + 18;
  if (top + panel.height > height - margin) {
    left = anchor.right + panel.width + 12 > width - margin
      ? anchor.left - 12 - panel.width : anchor.right + 12;
    top = height - panel.height - margin;
  }
  return { left: fit(left, width - panel.width), top: fit(top, height - panel.height) };
}

const MIN_POLL_MS = 2000;
const PENDING_POLL_MS = 4000;
const IDLE_POLL_MS = 60000;

// One poll timer and one request per visible list. A reset removes old readings
// even while a new request is pending. Focus events never bypass throttling.
export function watchQuotas(agents, read, publish, host = window, { listen, home = { entered: true } } = {}) {
  const doc = host.document;
  const manual = new Map();
  let generation = 0, pending = false, wakeQueued = false, disposed = false;
  let timer, expiryTimer, records = [], nextAllowed = 0, delay = MIN_POLL_MS;
  const visible = () => !disposed && doc.visibilityState !== "hidden";
  function render() {
    host.clearTimeout(expiryTimer);
    const now = Date.now();
    publish(manual.size ? records.map(row => manual.has(row.agentId)
      ? { ...row, manualRefreshing: true } : row) : records, now);
    const expiration = Math.min(...records.flatMap(record =>
      quotaView(record, now).windows.map(w => w.resetsAt ?? Infinity)));
    if (expiration !== Infinity) {
      expiryTimer = host.setTimeout(render, Math.min(2147483647, expiration - now));
    }
  }
  function clear() {
    generation++;
    host.clearTimeout(timer);
    host.clearTimeout(expiryTimer);
    pending = false;
    wakeQueued = false;
    records = [];
    manual.clear();
    delay = MIN_POLL_MS;
    nextAllowed = 0;
  }
  async function poll() {
    if (!visible() || pending) return;
    const request = generation;
    const submitted = [...manual].filter(([, state]) => state === "submitted");
    const entered = home.entered;
    home.entered = false;
    pending = true;
    let result;
    try {
      result = await (entered ? read(agents, true) : read(agents));
      if (!Array.isArray(result)) throw new Error("invalid quota list");
    } catch {
      result = agents.map(agentId => ({ agentId, status: "error" }));
    }
    if (request !== generation || !visible()) return;
    pending = false;
    for (const [id] of submitted) manual.delete(id);
    records = agents.map(agentId => quotaSnapshot(result.find(row => row?.agentId === agentId)
      || { agentId, status: "unavailable" }, host.navigator));
    render();
    // Rust runs and throttles each provider independently. Check its cache
    // promptly while work is in flight and honor the earliest retry deadline.
    const waiting = records.some(row => row.status === "pending" || row.refreshing === true);
    const failed = records.some(row => row.status === "error");
    let next = waiting ? Math.min(PENDING_POLL_MS, delay) : failed ? delay : IDLE_POLL_MS;
    delay = waiting || failed ? Math.min(IDLE_POLL_MS, next * 2) : MIN_POLL_MS;
    for (const row of records) {
      if (row.status === "unavailable" && Number.isSafeInteger(row.retryAfterMs) && row.retryAfterMs >= 0) {
        next = Math.min(next, row.retryAfterMs);
      }
    }
    nextAllowed = Date.now() + MIN_POLL_MS;
    timer = host.setTimeout(poll, wakeQueued ? MIN_POLL_MS : Math.max(MIN_POLL_MS, next));
    wakeQueued = false;
  }
  function wake() {
    if (!visible()) return;
    // A quick return during a background refresh still gets one follow-up
    // snapshot after the throttle, without waiting a full idle minute.
    if (pending) { wakeQueued = true; return; }
    host.clearTimeout(timer);
    timer = host.setTimeout(poll, Math.max(0, nextAllowed - Date.now()));
  }
  function restart() {
    if (disposed) return;
    clear();
    publish([], Date.now());
    wake();
  }
  function visibility() {
    home.entered = true;
    restart();
  }
  // Keep the button disabled until a snapshot started after the command.
  // An older in-flight read cannot release it or trigger a second command.
  async function refreshAgent(agentId, submit) {
    const row = records.find(r => r.agentId === agentId);
    if (!visible() || !row || manual.has(agentId) || row.refreshing || row.connecting
      || row.status === "pending" || row.status === "unsupported" || row.selectedSource === "off") return;
    const request = generation;
    manual.set(agentId, "sending");
    render();
    try {
      await submit(agentId);
    } catch {
      if (request !== generation) return;
      manual.delete(agentId);
      render();
      throw new Error("暂时无法刷新额度，请稍后重试");
    }
    if (request !== generation) return;
    manual.set(agentId, "submitted");
    wake();
  }
  // Native events carry only an Agent ID. Keep existing readings visible
  // and share the same throttled snapshot as focus and normal polling.
  async function subscribe() {
    try {
      return await listen("agent-quota-changed", event => {
        if (agents.includes(event?.payload)) wake();
      });
    } catch {
      return null;
    }
  }
  const subscription = listen && subscribe();
  doc.addEventListener("visibilitychange", visibility);
  host.addEventListener("focus", wake);
  wake();
  return {
    refresh: restart,
    refreshAgent,
    stop() {
      if (disposed) return;
      disposed = true;
      clear();
      doc.removeEventListener("visibilitychange", visibility);
      host.removeEventListener("focus", wake);
      // Registration can finish after the follow list is replaced.
      subscription?.then(unlisten => unlisten?.()).catch(() => {});
    },
  };
}
