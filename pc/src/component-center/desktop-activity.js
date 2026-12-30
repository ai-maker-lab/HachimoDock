export function hasDesktopActivity(component) {
  const sources = component?.pcApplication?.content?.[0]?.sources;
  return !!sources && typeof sources === "object" && !Array.isArray(sources)
    && Object.values(sources).some(entry =>
      entry?.kind === "local-telemetry" && entry.source === "desktop.activity");
}

export function activitySummary(data) {
  const snapshot = data.snapshot ?? {};
  const requested = new Set(data.metrics ?? ["shortcuts", "clicks", "keys", "movement"]);
  const support = {
    shortcuts: data.shortcutsSupported === true,
    clicks: data.mouseSupport === true,
    movement: data.mouseSupport === true,
    heatmap: data.mouseSupport === true,
    keys: data.keySupport === true,
  };
  const available = data.serviceEnabled !== false && data.phase !== "unsupported"
    && Object.keys(support).some(key => requested.has(key) && support[key]);
  function label(supported, value, prefix = "") {
    if (!available || !data.running || !supported || typeof value !== "string") return "—";
    return (value.startsWith(prefix) ? value.slice(prefix.length) : value).trim() || "—";
  }
  return {
    metrics: [
      ["shortcuts", "复制", snapshot.copyLabel],
      ["shortcuts", "粘贴", snapshot.pasteLabel],
      ["clicks", "鼠标点击", snapshot.clicksLabel, "点击"],
      ["keys", "按键", snapshot.keysLabel, "按键"],
      ["movement", "鼠标移动", snapshot.distanceLabel, "移动"],
      ["heatmap", "鼠标热区", snapshot.heatStatus],
    ].filter(([key]) => requested.has(key))
      .map(([key, name, value, prefix]) => [name, label(support[key], value, prefix)]),
    unsupported: [
      requested.has("shortcuts") && !support.shortcuts && "快捷键",
      ["clicks", "movement", "heatmap"].some(key => requested.has(key)) && !support.clicks && "鼠标",
      requested.has("keys") && !support.keys && "按键",
    ].filter(Boolean).join("、"),
    shortcutsRequested: requested.has("shortcuts"),
    keysAvailable: requested.has("keys") && support.keys,
    available,
  };
}

export const activityModes = { smart: "智能", foreground: "仅前台", always: "始终运行", off: "关闭" };
export const activityIdleDays = [1, 3, 7, 14, 30];

// The native service owns activation and expiry. Opening a view only observes
// this component. A command supersedes an in-flight read and is never replayed.
export function observeActivity(request, componentId, update) {
  let timer, data = null, closed = false, busy = false, revision = 0;
  async function run(action, settings = {}) {
    if (closed || busy || !componentId) return;
    clearTimeout(timer);
    const current = ++revision;
    busy = action !== "status";
    if (busy) update({ data, pending: action });
    try {
      const reply = await request("component_activity_control", { componentId, action, ...settings });
      if (closed || current !== revision) return;
      if (reply?.componentId !== componentId || !Object.hasOwn(activityModes, reply.mode)
        || !activityIdleDays.includes(reply.idleDays)
        || (reply.metrics !== undefined && !Array.isArray(reply.metrics))
        || (reply.serviceEnabled !== undefined && typeof reply.serviceEnabled !== "boolean")
        || !["waiting", "running", "sleeping", "off", "unsupported"].includes(reply.phase)
        || reply.running !== (reply.phase === "running")) throw new Error();
      data = reply;
      update({ data });
    } catch {
      if (closed || current !== revision) return;
      data = null;
      const error = action === "status" ? "暂时无法读取统计状态，正在重试。"
        : "未能确认操作结果，正在重新读取统计状态。";
      update({ data, error });
    } finally {
      if (!closed && current === revision) {
        busy = false;
        timer = setTimeout(() => run("status"), 2000);
      }
    }
  }
  void run("status");
  return {
    configure(view, mode, idleDays) {
      if (!data || view !== data || !Object.hasOwn(activityModes, mode) || !activityIdleDays.includes(idleDays)
        || (mode === data.mode && idleDays === data.idleDays)) return;
      if (mode !== "off" && !activitySummary(data).available) return;
      return run("configure", { mode, idleDays });
    },
    toggle(view) {
      if (!data || view !== data) return;
      if (data.running) return run("stop");
      if (!["smart", "off"].includes(data.mode) || !activitySummary(data).available) return;
      return run("start", { mode: "smart", idleDays: data.idleDays });
    },
    close() {
      closed = true;
      clearTimeout(timer);
    },
  };
}
