/**
 * [Input] Synthetic native quota responses. Never opens a provider or reads a login.
 * [Output] Coverage of primary-window selection, timing, placement, visibility and WorkBuddy account changes.
 * [Sync] pc/src/dashboard/.folder.md
 */
import test from "node:test";
import assert from "node:assert/strict";
import {
  followedQuotaIds, dialTicks, hasQuotaPage, quotaSnapshot, percent, placeQuotaPanel, quotaView, resetLabel, watchQuotas,
} from "./agent-quota.js";

const now = Date.UTC(2026, 0, 1);
function sample(usedPercent = 60, resetsAt = now + 10000) {
  return {
    agentId: "codex", status: "ok", observedAt: now,
    windows: [{ label: "5 小时", usedPercent, resetsAt },
      { label: "7 天", usedPercent: 34, resetsAt: now + 40000 }],
  };
}

test("only detected members of the follow queue get a dial and a query, up to three", () => {
  const agents = [
    { id: "codex", detected: true }, { id: "workbuddy", detected: false },
    { id: "claude-code" }, { id: "openclaw", detected: true }, { id: "codex", detected: true },
    { id: "kiro", detected: true }, { id: "devin", detected: true },
  ];
  const scope = (...ids) => followedQuotaIds(agents, new Set(ids));
  assert.deepEqual(scope(), []);
  assert.deepEqual(scope("codex", "workbuddy", "claude-code"), ["codex"]);
  assert.deepEqual(scope("openclaw", "codex"), ["codex", "openclaw"]);
  assert.deepEqual(scope("kiro", "devin", "openclaw", "codex"), ["openclaw", "kiro", "devin"]);
});

const page = { openLabel: "打开官方用量页", waitingLabel: "等待官方页面确认…" };
test("only supported desktop clients with an explicit quota action can offer a page", () => {
  for (const id of ["workbuddy", "doubao-work"]) {
    assert.equal(hasQuotaPage(id, "official", page, { platform: "Linux" }), true);
    assert.equal(hasQuotaPage(id, "official", page, { platform: "MacIntel" }), id === "doubao-work");
    for (const flag of [false, true, undefined, null, 1, "true", {}, { ...page, openLabel: "" }]) {
      assert.equal(hasQuotaPage(id, "official", flag, {}), false);
    }
    for (const source of ["native", "off", "api", undefined]) assert.equal(hasQuotaPage(id, source, page, {}), false);
  }
  for (const id of ["deepseek-harness", "codex", "unknown"]) assert.equal(hasQuotaPage(id, "official", page, {}), false);
});

test("Windows discards legacy login actions, hints and quota values without affecting native sources", () => {
  for (const platform of [{ platform: "Win32" }, { userAgentData: { platform: "Windows" } },
    { userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)" }]) {
    for (const agentId of ["workbuddy", "doubao-work"]) {
      const old = { ...sample(83), agentId, selectedSource: "official", canOpenQuotaPage: true,
        quotaPage: page, detail: "请打开官方用量页，在页面内登录并确认套餐", source: "官方用量",
        options: [{ value: "official" }] };
      assert.equal(hasQuotaPage(agentId, "official", page, platform), false);
      const result = quotaSnapshot(old, platform);
      assert.equal(result.status, "unavailable");
      assert.equal(quotaView(result, now).value, null);
      assert.doesNotMatch(JSON.stringify(result), /登录|官方用量|quotaPage|options/);
      const fresh = { ...sample(21), agentId, selectedSource: "native" };
      assert.equal(quotaSnapshot(fresh, platform), fresh);
    }
  }
});

test("the dial selects the first unexpired window without adding or averaging windows", () => {
  const data = sample();
  const first = quotaView(data, now);
  assert.equal(first.value, 60);
  assert.equal(first.windows.length, 2);
  const after = quotaView(data, now + 10000);
  assert.equal(after.value, 34);
  assert.equal(after.windows.length, 1);
  assert.equal(after.windows[0].label, "7 天");
  const reset = quotaView(data, now + 40000);
  assert.equal(reset.value, null);
  assert.match(reset.reason, /已重置/);
  assert.deepEqual(reset.windows, []);
});

test("a bounded fraction reported as less than one is distinguishable from zero", () => {
  const data = sample(0);
  assert.equal(quotaView(data, now).windows[0].usedText, "0%");
  data.windows[0].lessThanOne = true;
  const first = quotaView(data, now).windows[0];
  assert.equal(first.usedText, "<1%");
  assert.equal(first.remainingText, ">99%");
});

test("unknown, balance, stale or malformed data cannot look like a fresh zero", () => {
  for (const status of ["stale", "error", "pending", "unavailable", "unlinked", "balance", "unsupported", undefined]) {
    const view = quotaView({ ...sample(0), status }, now);
    assert.equal(view.value, null);
    assert.ok(view.reason);
    assert.equal(view.windows.length, status === "stale" ? 2 : 0);
  }
  for (const usedPercent of [-1, 101, NaN, Infinity, null, undefined, "0", false]) {
    const data = sample();
    data.windows[0].usedPercent = usedPercent;
    assert.equal(quotaView(data, now).value, 34);
  }
  for (const reset of [0, -2, "123", NaN, Infinity]) assert.equal(quotaView(sample(1, reset), now).value, 34);
  assert.equal(quotaView(sample(0, null), now).value, 0);
  assert.equal(quotaView({ ...sample(0), windows: null }, now).value, null);
  assert.equal(quotaView({ status: "stale", windows: sample().windows }, now + 50000).windows.length, 0);
});

test("a pending query, a failed reading and a disabled source have distinct, non-numeric faces", () => {
  const record = sample(0);
  assert.equal(quotaView(record, now).indicator, "");
  assert.equal(quotaView(record, now + 40000).indicator, "重置");
  for (const [status, indicator] of [
    ["pending", "•••"], ["unavailable", "暂缺"], ["error", "失败"], ["stale", "过期"],
    ["balance", "余额"], ["unlinked", "关闭"],
  ]) {
    const view = quotaView({ ...record, status, selectedSource: status === "unlinked" ? "off" : "native" }, now);
    assert.equal(view.value, null);
    assert.equal(view.indicator, indicator);
  }
});

test("a stopped client shows one waiting message without any old balance or timestamp", () => {
  for (const [agentId, detail] of [
    ["deepseek-harness", "等待 DeepSeek 启动"],
    ["mimocode", "等待 MiMo 启动"],
    ["doubao-work", "等待豆包工作启动"],
  ]) {
    const record = { ...sample(), agentId, selectedSource: "native", status: "unavailable",
      waitingForClient: true, detail };
    const view = quotaView(record, now);
    assert.equal(view.indicator, "等待");
    assert.equal(view.reason, detail);
    assert.equal(view.detail, "");
    assert.equal(view.stamp, "");
    assert.deepEqual(view.windows, []);
    assert.equal(quotaView({ ...record, detail: "" }, now).reason, "等待客户端启动");
    assert.equal(quotaView({ ...record, waitingForClient: "true" }, now).indicator, "暂缺");
    assert.equal(quotaView({ ...record, status: "pending" }, now).indicator, "•••");
  }
});

test("WorkBuddy uses base points only and drops prior account details when native data is stale", () => {
  const record = { ...sample(36), agentId: "workbuddy", selectedSource: "native", detail: "剩余奖励积分 90" };
  Object.assign(record.windows[0], { label: "基础积分", used: 360, total: 1000, unit: "积分" });
  record.windows[1].label = "奖励积分";
  const current = quotaView(record, now);
  assert.equal(current.value, 36);
  assert.equal(current.windows.length, 1);
  assert.equal(current.windows[0].units, "360 / 1,000 积分");
  assert.equal(current.detail, record.detail);
  assert.match(current.stamp, /^最近读取 /);
  const stale = quotaView({ ...record, status: "stale" }, now);
  assert.equal(stale.value, null);
  assert.deepEqual(stale.windows, []);
  assert.equal(stale.stamp, "");
  assert.equal(stale.detail, "");
  const official = quotaView({ ...record, selectedSource: "official", status: "stale" }, now);
  assert.equal(official.value, null);
  assert.equal(official.windows[0].usedText, "36%");
  assert.match(official.stamp, /^上次读取 /);
  const expired = quotaView(record, now + 10000);
  assert.equal(expired.value, null);
  assert.equal(expired.detail, "");
  assert.equal(expired.stamp, "");
});

test("WorkBuddy accepts missing reset dates and never rounds tiny positive points to zero", () => {
  const record = { agentId: "workbuddy", status: "ok", selectedSource: "native", observedAt: now,
    windows: [{ label: "套餐基础积分", used: 0.0001, total: 500, usedPercent: 0.00002, unit: "积分" }] };
  const view = quotaView(record, now);
  assert.equal(view.windows[0].units, "<0.001 / 500 积分");
  assert.equal(view.windows[0].usedText, "<1%");
  assert.equal(resetLabel(view.windows[0].resetsAt, now), "重置时间未知");
  for (const status of ["unavailable", "unlinked", "unsupported", "error", "pending"]) {
    const missing = quotaView({ ...record, status }, now);
    assert.equal(missing.value, null);
    assert.equal(missing.stamp, "");
    assert.deepEqual(missing.windows, []);
  }
});

test("MiniMax dials show the five-hour plan first and switch to the weekly window on reset", () => {
  const record = { agentId: "minimax", selectedSource: "native", source: "MiniMax Code",
    status: "ok", observedAt: now, windows: [
      { label: "5 小时", usedPercent: 25, resetsAt: now + 15_000 },
      { label: "每周", usedPercent: 40, resetsAt: now + 90_000 },
    ] };
  const current = quotaView(record, now);
  assert.equal(current.value, 25);
  assert.equal(dialTicks(current.value), 8);
  assert.deepEqual(current.windows.map(w => [w.label, w.usedText, w.remainingText, resetLabel(w.resetsAt, now)]), [
    ["5 小时", "25%", "75%", "1 分钟后重置"],
    ["每周", "40%", "60%", "2 分钟后重置"],
  ]);
  const weekly = quotaView(record, now + 15_000);
  assert.equal(weekly.value, 40);
  assert.deepEqual(weekly.windows.map(w => w.label), ["每周"]);
  const expired = quotaView(record, now + 90_000);
  assert.equal(expired.value, null);
  assert.equal(expired.indicator, "重置");
  assert.equal(expired.stamp, "");
});

test("MiniMax credits alone display as a balance, never as an inferred subscription percentage", () => {
  for (const detail of ["可用积分 0", "可用积分 135"]) {
    const record = { agentId: "minimax", selectedSource: "native", source: "MiniMax Code",
      status: "balance", observedAt: now, windows: [], detail };
    const view = quotaView(record, now);
    assert.equal(view.balance, true);
    assert.equal(view.indicator, "余额");
    assert.equal(view.value, null);
    assert.deepEqual(view.windows, []);
    assert.equal(view.reason, detail);
    assert.equal(view.detail, "");
    assert.match(view.stamp, /^最近读取 /);
  }
});

test("a native or API wallet has no percentage even with a stray quota window", () => {
  for (const selectedSource of ["native", "api"]) {
    const data = { ...sample(80), agentId: "deepseek-harness", selectedSource, status: "balance",
      detail: "可用余额 0.00 CNY，0.004 USD" };
    const view = quotaView(data, now);
    assert.equal(view.value, null);
    assert.deepEqual(view.windows, []);
    assert.equal(view.reason, data.detail);
    assert.equal(view.detail, "");
    assert.match(view.stamp, /^最近读取 /);
    assert.equal(quotaView({ ...data, detail: "" }, now).stamp, "");
  }
});

test("an empty, failed, disabled or expired reading has no timestamp", () => {
  for (const status of ["pending", "ok", "balance", "unavailable", "unlinked", "stale", "error"]) {
    const view = quotaView({ status, windows: [], observedAt: now, selectedSource: "off" }, now);
    assert.equal(view.observedAt, null);
    assert.equal(view.stamp, "");
    if (status === "unlinked") assert.equal(view.reason, "已关闭额度查询");
  }
});

test("exact boundaries and small nonzero fractions have distinct marks and labels", () => {
  for (const [value, label, bars] of [
    [0, "0%", 0], [.03, "<1%", 1], [50, "50%", 16], [99.9, ">99%", 31], [100, "100%", 32],
  ]) {
    assert.equal(percent(value, true), label);
    assert.equal(dialTicks(value), bars);
  }
  assert.equal(percent(12.25), "12.25%");
  assert.equal(percent(12.25, true), "12%");
});

test("quantity and time labels stay tied to their own provider window", () => {
  const data = sample(0);
  Object.assign(data.windows[0], { unit: "积分", used: 0, total: 1000 });
  Object.assign(data.windows[1], { unit: "积分", used: 0, total: 0 });
  const view = quotaView(data, now);
  assert.equal(view.windows[0].units, "0 / 1,000 积分");
  assert.equal(view.windows[1].units, "");
  assert.equal(resetLabel(null, now), "重置时间未知");
  assert.equal(resetLabel(now + 1, now), "1 分钟后重置");
  assert.equal(resetLabel(now + 3660000, now), "1 小时 1 分后重置");
  assert.equal(resetLabel(now, now), "等待新数据");
});

test("the detail panel fits above, below and beside anchors at either viewport edge", () => {
  for (const width of [900, 1024, 1200, 1280]) {
    for (const height of [540, 760]) {
      for (const left of [0, 240, width - 42]) {
        for (const top of [0, 160, height - 42]) {
          for (const panelHeight of [180, 300, height - 20]) {
            const panel = { width: 270, height: panelHeight };
            const anchor = { left, right: left + 42, top, bottom: top + 42 };
            const p = placeQuotaPanel(anchor, panel, width, height);
            assert.ok(p.top >= 10 && p.top + panel.height <= height - 10);
            assert.ok(p.left >= 10 && p.left + panel.width <= width - 10);
            assert.ok(p.top + panel.height <= top || p.top >= anchor.bottom
              || p.left + panel.width <= left || p.left >= anchor.right);
          }
        }
      }
    }
  }
});

function setup(t, read, visible = true, agents = ["codex"], options) {
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now });
  const doc = Object.assign(new EventTarget(), { visibilityState: visible ? "visible" : "hidden" });
  const host = Object.assign(new EventTarget(), { document: doc, setTimeout, clearTimeout });
  const seen = [], readings = [], snapshots = [];
  const watcher = watchQuotas(agents, read, (rows, at) => {
    if (rows.length) assert.deepEqual(rows.map(row => row.agentId), agents);
    snapshots.push(rows);
    const values = rows.map(row => quotaView(row, at).value);
    readings.push(values);
    seen.push({ value: values[0] ?? null, status: rows[0]?.status });
  }, host, options);
  t.after(watcher.stop);
  return {
    watcher, seen, readings, snapshots, host,
    async tick(ms) { t.mock.timers.tick(ms); await Promise.resolve(); },
    focus() { host.dispatchEvent(new Event("focus")); },
    show(value) {
      doc.visibilityState = value ? "visible" : "hidden";
      doc.dispatchEvent(new Event("visibilitychange"));
    },
  };
}

const queue = ["workbuddy", "codex", "antigravity"];
function reading(agentId, usedPercent) {
  return { agentId, status: "ok", windows: [{ label: "用量", usedPercent }] };
}

test("native changes wake only followed agents and coalesce without clearing other dials", async t => {
  let emit, eventName, complete, calls = 0, removed = 0;
  const ids = ["codex", "mimocode"];
  const env = setup(t, () => {
    if (++calls === 2) return new Promise(resolve => { complete = resolve; });
    return [reading("codex", 43), calls === 1
      ? { agentId: "mimocode", status: "unavailable", waitingForClient: true, retryAfterMs: 60000 }
      : reading("mimocode", 25)];
  }, true, ids, { async listen(name, handler) {
    eventName = name;
    emit = payload => handler({ payload });
    return () => { removed++; };
  } });
  await env.tick(0);
  assert.equal(eventName, "agent-quota-changed");
  for (const other of ["workbuddy", { agentId: "mimocode" }, null]) emit(other);
  await env.tick(2200);
  assert.equal(calls, 1);
  emit("mimocode");
  emit("mimocode");
  await env.tick(0);
  assert.equal(calls, 2);
  emit("codex");
  emit("mimocode");
  await env.tick(10000);
  assert.equal(calls, 2);
  assert.deepEqual(env.readings, [[43, null]]);
  complete([reading("codex", 43), reading("mimocode", 19)]);
  await env.tick(0);
  await env.tick(1999);
  assert.equal(calls, 2);
  await env.tick(1);
  assert.deepEqual(env.readings, [[43, null], [43, 19], [43, 25]]);
  env.show(false);
  emit("codex");
  await env.tick(65000);
  assert.equal(calls, 3);
  env.show(true);
  env.watcher.stop();
  emit("mimocode");
  await env.tick(65000);
  assert.equal(calls, 3);
  assert.equal(removed, 1);
});

test("replacing the queue retires a late listener without re-entering home", async t => {
  let accept, removed = 0;
  const args = [], home = { entered: true };
  const read = (...params) => { args.push(params); return []; };
  const env = setup(t, read, true, ["codex"], { home,
    listen: () => new Promise(resolve => { accept = resolve; }) });
  await env.tick(0);
  env.watcher.stop();
  env.watcher.stop();
  const next = watchQuotas(["mimocode"], read, () => {}, env.host, { home });
  t.after(next.stop);
  accept(() => { removed++; });
  await env.tick(0);
  assert.equal(removed, 1);
  assert.deepEqual(args, [[["codex"], true], [["mimocode"]]]);
});

test("native listener failure leaves the quota retry and idle timers active", async t => {
  let calls = 0;
  const env = setup(t, () => ++calls === 1
    ? [{ agentId: "doubao-work", status: "unavailable", waitingForClient: true, retryAfterMs: 5000 }]
    : [reading("doubao-work", 17)], true, ["doubao-work"], { async listen() { throw new Error("offline"); } });
  await env.tick(0);
  await env.tick(4999);
  assert.equal(calls, 1);
  await env.tick(1);
  assert.deepEqual(env.readings, [[null], [17]]);
  await env.tick(59999);
  assert.equal(calls, 2);
  await env.tick(1);
  assert.equal(calls, 3);
});

test("only the first visible home snapshot and returning from hidden carry entered", async t => {
  let emit;
  const calls = [];
  const env = setup(t, (...args) => {
    calls.push(args);
    return [{ agentId: "codex", status: "unavailable" }];
  }, true, ["codex"], { async listen(_, handler) { emit = handler; } });
  await env.tick(0);
  await env.tick(59999);
  assert.deepEqual(calls, [[["codex"], true]]);
  await env.tick(1);
  env.focus();
  await env.tick(2000);
  emit({ payload: "codex" });
  await env.tick(2000);
  env.watcher.refresh();
  await env.tick(0);
  assert.deepEqual(calls.slice(1), Array(4).fill([["codex"]]));
  env.show(false);
  await env.tick(60000);
  env.show(true);
  await env.tick(0);
  assert.deepEqual(calls[5], [["codex"], true]);
});

test("a manual refresh targets one agent and stays disabled through the next snapshot", async t => {
  const ids = ["mimocode", "codex"];
  const calls = [];
  let count = 0, finish;
  const env = setup(t, () => [
    ++count === 2 ? { agentId: ids[0], status: "pending" } : reading(ids[0], 12),
    reading(ids[1], 73),
  ], true, ids);
  await env.tick(0);
  const submit = id => { calls.push(id); return new Promise(resolve => { finish = resolve; }); };
  const refresh = id => env.watcher.refreshAgent(id, submit);
  const first = refresh(ids[0]);
  await refresh(ids[0]);
  await refresh("other");
  assert.deepEqual(env.snapshots.at(-1).map(row => !!row.manualRefreshing), [true, false]);
  finish();
  await first;
  await refresh(ids[0]);
  await env.tick(1999);
  assert.equal(count, 1);
  await env.tick(1);
  await refresh(ids[0]);
  assert.deepEqual(env.readings.at(-1), [null, 73]);
  assert.deepEqual(calls, ["mimocode"]);
  await env.tick(2000);
  assert.deepEqual(env.readings.at(-1), [12, 73]);
  assert.ok(env.snapshots.at(-1).every(row => !row.manualRefreshing));
  await assert.rejects(env.watcher.refreshAgent(ids[0], async () => { throw Error("private"); }), /暂时无法刷新/);
  assert.ok(env.snapshots.at(-1).every(row => !row.manualRefreshing));
});

test("a slow followed provider cannot delay the next completed reading by a minute", async t => {
  const env = setup(t, ids => {
    assert.deepEqual(ids, queue);
    const age = Date.now() - now;
    return [
      age < 26000 ? { agentId: "antigravity", status: "pending" } : reading("antigravity", 0),
      reading("workbuddy", 21),
      age < 10000 ? { agentId: "codex", status: "pending" } : reading("codex", 63),
      reading("other", 88),
    ];
  }, true, queue);
  await env.tick(0);
  assert.deepEqual(env.readings.at(-1), [21, null, null]);
  await env.tick(2000);
  for (let i = 0; i < 2; i++) await env.tick(4000);
  assert.deepEqual(env.readings.at(-1), [21, 63, null]);
  for (let i = 0; i < 4; i++) await env.tick(4000);
  assert.deepEqual(env.readings.at(-1), [21, 63, 0]);
  const count = env.readings.length;
  await env.tick(59999);
  assert.equal(env.readings.length, count);
});

test("the next snapshot follows the earliest provider retry and resumes fast checks while refreshing", async t => {
  const env = setup(t, () => {
    const age = Date.now() - now;
    function retried(agentId, after, used) {
      if (age < after) return { agentId, status: "unavailable", retryAfterMs: after - age };
      if (age === after) return { agentId, status: "pending" };
      return reading(agentId, used);
    }
    return [reading("workbuddy", 21), retried("codex", 10000, 45), retried("antigravity", 20000, 8)];
  }, true, queue);
  await env.tick(0);
  await env.tick(9999);
  assert.deepEqual(env.readings, [[21, null, null]]);
  await env.tick(1);
  await env.tick(2000);
  assert.deepEqual(env.readings.at(-1), [21, 45, null]);
  await env.tick(8000);
  await env.tick(2000);
  assert.deepEqual(env.readings.at(-1), [21, 45, 8]);
  assert.equal(env.readings.length, 5);
});

test("retry hints cannot cause a hot loop or suppress the normal visible refresh", async t => {
  const hints = [0, 999999, "0", -1];
  const env = setup(t, () => [{ agentId: "codex", status: "unavailable", retryAfterMs: hints.shift() }]);
  await env.tick(0);
  await env.tick(1999);
  assert.equal(env.seen.length, 1);
  await env.tick(1);
  assert.equal(env.seen.length, 2);
  for (let count = 2; count <= 4; count++) {
    await env.tick(59999);
    assert.equal(env.seen.length, count);
    await env.tick(1);
    assert.equal(env.seen.length, count + 1);
  }
});

test("focus bursts are coalesced and a local reset updates the face between reads", async t => {
  let calls = 0;
  const env = setup(t, () => { calls++; return [sample(), { ...sample(), agentId: "other" }]; });
  await env.tick(0);
  assert.equal(env.seen.at(-1).value, 60);
  env.focus();
  env.focus();
  await env.tick(1000);
  assert.equal(calls, 1);
  await env.tick(1000);
  assert.equal(calls, 2);
  await env.tick(8000);
  assert.equal(env.seen.at(-1).value, 34);
  await env.tick(30000);
  assert.equal(env.seen.at(-1).value, null);
  await env.tick(20000);
  assert.equal(calls, 2);
  env.watcher.stop();
  env.focus();
  await env.tick(60000);
  assert.equal(calls, 2);
});

test("returning during a read schedules one prompt follow-up, without overlapping requests", async t => {
  let calls = 0, complete;
  const env = setup(t, () => {
    if (++calls === 1) return new Promise(resolve => { complete = resolve; });
    return [sample(82)];
  });
  await env.tick(0);
  env.focus();
  env.focus();
  await env.tick(3000);
  assert.equal(calls, 1);
  complete([sample(14)]);
  await env.tick(0);
  assert.equal(env.seen.at(-1).value, 14);
  await env.tick(2000);
  assert.equal(env.seen.at(-1).value, 82);
  assert.equal(calls, 2);
});

test("hidden dashboards stop querying and discard delayed results from retired sessions", async t => {
  let calls = 0, complete;
  const env = setup(t, () => {
    calls++;
    if (calls === 1) return new Promise(resolve => { complete = resolve; });
    return [sample(20, null)];
  }, false);
  await env.tick(65000);
  assert.equal(calls, 0);
  env.show(true);
  await env.tick(0);
  env.focus();
  await env.tick(60000);
  assert.equal(calls, 1);
  env.show(false);
  await env.tick(65000);
  env.show(true);
  await env.tick(0);
  assert.equal(calls, 2);
  complete([sample(85, null)]);
  await env.tick(0);
  assert.equal(env.seen.at(-1).value, 20);
  env.watcher.refresh();
  assert.equal(env.seen.at(-1).value, null);
  await env.tick(0);
  assert.equal(calls, 3);
});

test("a failed refresh drops the old value and retries without exposing the raw exception", async t => {
  let calls = 0;
  const env = setup(t, () => {
    calls++;
    if (calls <= 2) return [{ agentId: "codex", status: "pending" }];
    if (calls === 3) return [sample(68)];
    if (calls === 4) throw new Error("private error");
    if (calls === 5) return [{ ...reading("codex", 71), refreshing: true }];
    return [reading("codex", 77)];
  });
  await env.tick(0);
  assert.equal(env.seen.at(-1).status, "pending");
  await env.tick(2000);
  assert.equal(calls, 2);
  await env.tick(3999);
  assert.equal(calls, 2);
  await env.tick(1);
  assert.equal(env.seen.at(-1).value, 68);
  env.watcher.refresh();
  await env.tick(0);
  assert.deepEqual(env.seen.at(-1), { value: null, status: "error" });
  await env.tick(2000);
  assert.equal(env.seen.at(-1).value, 71);
  await env.tick(4000);
  assert.equal(env.seen.at(-1).value, 77);
});
