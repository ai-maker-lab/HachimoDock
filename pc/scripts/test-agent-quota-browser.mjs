/**
 * Exercise the production dashboard and its real sidebar theme switch.
 * Run after npm run build:web. Pass a directory to capture 2x PNGs.
 * Only static files from dist are served. No Tauri process, logins or network.
 */
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { FIXED_AGENT_OPTIONS } from "../src/lib/agent-appearance-config.js";
import { DESKTOP_THEME_KEY } from "../src/lib/desktop-theme.js";
import { installDesktopFixture } from "./desktop-ipc-fixture.mjs";

const root = fs.realpathSync(process.env.PET_TEST_DIST || fileURLToPath(new URL("../dist", import.meta.url)));
const origin = "http://127.0.0.1:4173";
const output = process.argv[2] && path.resolve(process.argv[2]);
if (output) fs.mkdirSync(output, { recursive: true });

function installQuotaFixture(themeKey, agentIds) {
  localStorage.setItem(themeKey, "classic");
  localStorage.setItem("pet-manager.device-guide-seen", "1");
  const binding = { boardDeviceId: "p4-123456789abc", desktopDeviceId: "demo-mac" };
  const direct = {
    ...binding, connected: true, runtime: "esp-p4", bootId: "0000000000000001", connectionId: "1",
    transport: "usb", capabilities: { bluetoothKeyboardConfig: "p4-ble-keyboard-config-v1" },
  };
  const profile = {
    enabledAgents: ["codex", "workbuddy", "doubao-work"], selectedAgentId: "codex", hasSavedSelection: true,
  };
  // Deliberately synthetic readings matching the A mockup. Keep examples out of the app.
  const now = Date.now();
  const reset = mins => now + mins * 60000;
  const hours = (usedPercent, minutes) => ({ label: "5 小时", usedPercent, resetsAt: reset(minutes) });
  const week = usedPercent => ({ label: "7 天", usedPercent, resetsAt: reset(4400) });
  const points = (usedPercent, total, label = "本期积分") => ({
    label, usedPercent, used: total * usedPercent / 100, total, unit: "积分", resetsAt: reset(8400),
  });
  const samples = {
    workbuddy: { windows: [points(36, 1000, "套餐基础积分")],
      source: "WorkBuddy · 客户端积分", detail: "基础积分剩余 640.00，平台奖励积分剩余 90.00" },
    "deepseek-harness": { status: "balance", source: "DeepSeek Harness · 登录账号", detail: "充值余额 18.36 元 · 赠金 1.20 元" },
    codex: { plan: "Plus", windows: [hours(68, 102), week(42)] },
    "doubao-work": { plan: "个人会员", windows: [{ ...hours(17, 47), label: "当前时段" }, week(20)] },
  };
  const installed = ["workbuddy", "codex", "deepseek-harness", "mimocode", "antigravity", "claude-code",
    "doubao-work", "qianwen-work", "trae", "qoder", "cursor-agent", "openclaw"];
  const agents = agentIds
    .map(id => ({ id, detected: installed.includes(id) }));
  const selections = { "doubao-work": "official" };
  const audit = window.quotaFixture = { installed, requests: [], changes: [], follow: [], connections: [],
    refreshes: [], suspended: 0, dshStopped: true };
  function snapshot(agentId) {
    const selectedSource = selections[agentId] || "native";
    const primary = agentId === "doubao-work"
      ? { value: "official", label: "官方用量", note: "读取本期额度。" }
      : { value: "native", label: "本机账号", note: "仅使用已授权的额度查询。" };
    let reading = samples[agentId];
    if (agentId === "deepseek-harness" && audit.dshStopped) {
      reading = { status: "unavailable", waitingForClient: true, detail: "等待 DeepSeek 启动" };
    }
    if (agentId === "workbuddy" && audit.workbuddyOffline) {
      reading = { status: "unavailable", source: samples.workbuddy.source, detail: "暂未连接 WorkBuddy 客户端" };
    }
    if (agentId === "doubao-work" && audit.cancelled) {
      reading = { status: "unavailable", detail: "已关闭官方用量页，未读取到额度" };
    }
    if (selectedSource === "api") {
      reading = { status: "balance", source: "DeepSeek API", detail: "可用余额 6.25 USD" };
    }
    return {
      agentId, observedAt: now, status: "ok", windows: [], selectedSource, quotaPage: selectedSource === "official"
        ? { openLabel: "打开官方用量页", waitingLabel: "等待官方页面确认…" } : undefined,
      source: agentId === "codex" ? "示例 · Codex CLI" : "示例",
      options: [
        primary,
        ...(agentId === "codex" ? [{ value: "zero", label: "零用量示例", note: "此模拟账号明确报告已用 0%。" }] : []),
        ...(agentId === "deepseek-harness" ? [{ value: "api", label: "API 余额", note: "已授权的独立 API 账号。" }] : []),
        { value: "off", label: "关闭查询", note: "停止查询此 Agent 的额度。" },
      ],
      ...(selectedSource === "off" ? { status: "unlinked", detail: "查询已关闭" }
        : selectedSource === "zero" ? { windows: [hours(0, 300)] } : reading),
    };
  }
  const callbacks = new Map(), subscriptions = new Map();
  window.quotaChanged = payload => {
    let count = 0;
    for (const [id, { event, handler }] of subscriptions) {
      if (event !== "agent-quota-changed") continue;
      callbacks.get(handler)({ event, id, payload });
      count++;
    }
    return count;
  };
  let id = 0;
  const feed = window.fixtureAgentFeed({});
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_, n) => subscriptions.delete(n) };
  window.__TAURI_INTERNALS__ = {
    transformCallback(fn) { callbacks.set(++id, fn); return id; },
    unregisterCallback(n) { callbacks.delete(n); },
    convertFileSrc: f => f,
    async invoke(command, args = {}) {
      switch (command) {
        case "plugin:event|listen": subscriptions.set(++id, args); return id;
        case "usb_get_status": return direct;
        case "load_device_bindings": return [binding];
        case "device_connection_snapshot": return window.fixtureDeviceSnapshot(direct,
          args.refreshWifi ? { address: false, status: null } : undefined);
        case "usb_get_bundled_firmware_info": return { boardModel: "wifi6", firmwareDisposition: "latest" };
        case "subscribe_agent_session_feed": return feed.subscribe(args);
        case "unsubscribe_agent_session_feed": return feed.unsubscribe(args);
        case "list_appearances": return [];
        case "detect_local_agents": return { agents };
        case "load_bridge_profile": return { ...profile };
        case "local_bridge_request": return { ok: true, agents: [], events: [], sessions: [], cursor: 0 };
        case "realtime_chat_status": return { active: false, state: "idle" };
        case "ensure_device_voice_runtime": return { running: false, deferred: true };
        case "ensure_bridge_runtime": return { running: true };
        case "agent_quota_connect":
          audit.connections.push(args);
          audit.cancelled = audit.connections.length === 1;
          if (audit.cancelled) throw new Error("private failure");
          return null;
        case "agent_quota_snapshot":
          if (!args.agents.length) { audit.suspended++; return []; }
          audit.requests.push({ ids: [...args.agents], enabled: [...profile.enabledAgents], entered: args.entered });
          return args.agents.map(snapshot);
        case "agent_quota_refresh":
          audit.refreshes.push(args);
          return new Promise(resolve => { window.finishQuotaRefresh = resolve; });
        case "agent_quota_set_source":
          audit.changes.push(args);
          selections[args.agentId] = args.source;
          return null;
        case "codex_accounts_request":
          return { settings: { visible: [], revision: 1, order: [] }, accounts: [], maxAccounts: 8 };
        case "check_agent_switch": return null;
        case "get_or_create_desktop_device_id": return binding.desktopDeviceId;
        case "dispatch_remote_cli_binding":
          audit.follow.push({ command, args });
          profile.enabledAgents = args.input.enabledAgents;
          profile.selectedAgentId = args.input.targetSource;
          return { ok: true, profileSaved: true, usbSent: true, targetSource: profile.selectedAgentId };
        case "lan_follow_agent":
        case "save_agent_selection":
          audit.follow.push({ command, args });
          if (command === "save_agent_selection") Object.assign(profile, args.input);
          return { ...profile };
        default: return {};
      }
    },
  };
}

async function offline(route) {
  const url = new URL(route.request().url());
  if (url.origin !== origin) return route.abort();
  const file = path.resolve(root, "." + (url.pathname === "/" ? "/index.html" : decodeURIComponent(url.pathname)));
  if (!file.startsWith(root + path.sep) || !fs.existsSync(file)
    || !fs.realpathSync(file).startsWith(root + path.sep) || !fs.statSync(file).isFile()) return route.abort();
  if (file.endsWith(".mp4")) {
    const bytes = fs.readFileSync(file);
    const headers = { "accept-ranges": "bytes", "content-type": "video/mp4" };
    const range = /^bytes=(\d+)-(\d*)$/.exec(route.request().headers().range || "");
    if (!range) return route.fulfill({ headers, body: bytes });
    const from = Number(range[1]), to = Math.min(Number(range[2] || bytes.length), bytes.length - 1);
    if (from > to) return route.fulfill({ status: 416 });
    headers["content-range"] = `bytes ${from}-${to}/${bytes.length}`;
    return route.fulfill({ status: 206, headers, body: bytes.subarray(from, to + 1) });
  }
  return route.fulfill({ path: file });
}

const browser = await chromium.launch({
  ...(process.env.PET_TEST_BROWSER ? { executablePath: process.env.PET_TEST_BROWSER } : { channel: "chrome" }),
  headless: true,
  args: ["--disable-background-networking", "--disable-sync", "--autoplay-policy=no-user-gesture-required"],
});
try {
  const page = await browser.newPage({
    viewport: { width: 1280, height: 875 }, deviceScaleFactor: output ? 2 : 1,
    offline: true, serviceWorkers: "block", locale: "zh-CN",
  });
  page.setDefaultTimeout(8000);
  const errors = [];
  page.on("pageerror", err => errors.push(err.message));
  await page.route("**/*", offline);
  await page.addInitScript({ content: `(${installDesktopFixture})();(${installQuotaFixture})(${JSON.stringify(DESKTOP_THEME_KEY)}, ${JSON.stringify(FIXED_AGENT_OPTIONS.map(a => a.id))});` });
  await page.goto(origin);
  const dial = id => page.locator(`.agent-quota__dial[data-agent-id="${id}"]`);
  const codex = dial("codex");
  const panel = page.locator(".agent-quota__panel");
  const official = panel.getByRole("button", { name: "打开官方用量页" });
  const sourceButton = panel.getByRole("button", { name: "额度来源" });
  const sourceSelect = panel.getByLabel("选择额度来源");
  async function checkNative(...expected) {
    assert.equal(await official.count(), 0);
    await sourceButton.click();
    assert.equal(await sourceSelect.inputValue(), "native");
    assert.deepEqual(await sourceSelect.locator("option").evaluateAll(nodes => nodes.map(o => o.value)), expected);
    assert.doesNotMatch(await panel.innerText(), /请登录|重新登录|安装|CodexBar|Tokei/);
    await panel.getByRole("button", { name: "收起来源" }).click();
  }
  async function switchSource(source) {
    await sourceButton.click();
    await sourceSelect.selectOption(source);
    await checkPanel();
    await panel.getByRole("button", { name: "应用", exact: true }).click();
  }
  const row = id => page.locator(".channel-row").filter({ has: dial(id) });
  const namedRow = name => page.locator(".channel-row").filter({ has: page.getByText(name, { exact: true }) });
  const followed = ["codex", "workbuddy", "doubao-work"];
  const normal = [], surfaces = [];
  async function checkQueue(expected) {
    // Wait for a post-membership snapshot. UI rows and the persistent queue
    // have different ordering, so compare IDs without requiring visual order.
    await page.waitForFunction(ids => {
      const request = window.quotaFixture.requests.at(-1);
      return request?.ids.length === ids.length && ids.every(id => request.ids.includes(id));
    }, expected);
    const ids = await page.locator(".agent-quota__dial").evaluateAll(els => els.map(el => el.dataset.agentId));
    assert.deepEqual(ids.sort(), [...expected].sort());
    assert.equal(await page.locator(".channel-row.is-active .agent-quota__dial").count(), expected.length);
    assert.equal(await page.locator(".channel-row:not(.is-active) .channel-row__icon .lucide-code").count(),
      FIXED_AGENT_OPTIONS.length - expected.length);
    assert.equal(await page.locator(".channel-row:not(.is-active) .agent-quota__dial").count(), 0);
  }
  async function checkPlainIcon(item) {
    const icon = item.locator(".channel-row__icon .lucide-code");
    await icon.hover();
    await page.waitForTimeout(250);
    assert.equal(await panel.count(), 0);
  }
  async function capture(name) {
    if (!output) return;
    await page.screenshot({
      path: path.join(output, `HachimoDock-Quota-${name}.png`),
      animations: "disabled", fullPage: false,
    });
  }
  async function checkPanel() {
    await panel.waitFor({ state: "visible" });
    const p = await panel.boundingBox();
    const v = page.viewportSize();
    assert.ok(p && p.x >= 0 && p.y >= 0 && p.x + p.width <= v.width + 1 && p.y + p.height <= v.height + 1,
      JSON.stringify({ p, v }));
  }
  await codex.locator("text").waitFor();
  await page.evaluate(() => document.fonts.ready);
  await page.waitForFunction(() => document.querySelector(".film video")?.readyState >= 2);
  await page.locator(".film video").evaluate(video => { video.pause(); video.currentTime = 5.6; });
  await page.waitForFunction(() => {
    const v = document.querySelector(".film video");
    return !v.seeking && v.readyState >= 2 && Math.abs(v.currentTime - 5.6) < .1;
  });
  await checkQueue(followed);
  assert.equal(await page.evaluate(() => window.quotaFixture.requests[0].entered), true);
  const installedCount = await page.evaluate(() => window.quotaFixture.installed.length);
  assert.equal(await page.locator(".channel-row.is-undetected .channel-row__icon").count(),
    FIXED_AGENT_OPTIONS.length - installedCount);
  assert.equal(await page.locator(".channel-row.is-undetected .agent-quota__dial").count(), 0);
  assert.equal(await dial("workbuddy").locator("text").textContent(), "36%");
  assert.equal(await dial("doubao-work").locator("text").textContent(), "17%");
  assert.equal(await codex.locator("path").count(), 32);
  const originalVideo = await page.locator(".film video").elementHandle();
  const initialFollow = await page.evaluate(() => window.quotaFixture.follow.length);

  for (const theme of ["classic", "apricot", "pine", "strawberry"]) {
    if (theme !== "classic") {
      await page.locator(".sidebar-theme__toggle").click();
      await page.locator(`.sidebar-theme input[name="sidebar-theme"][value="${theme}"]`).click();
    }
    await page.waitForFunction(name => document.documentElement.dataset.desktopTheme === name, theme);
    await page.mouse.move(2, 2);
    await panel.waitFor({ state: "hidden" });
    await checkQueue(followed);
    const colors = await codex.evaluate(button => [...new Set(
      [...button.querySelectorAll("path")].map(p => getComputedStyle(p).stroke))]);
    assert.equal(colors.length, 2);
    normal.push(colors[0]);
    assert.equal(await codex.locator("text").textContent(), "68%");
    const preview = await originalVideo.evaluate(video => ({
      retained: video === document.querySelector(".film video") && video.paused,
      fit: getComputedStyle(video).objectFit,
      matte: getComputedStyle(video).filter.includes("companion-black-matte"),
      town: getComputedStyle(document.querySelector(".companion-hero > div"), "::after")
        .backgroundImage.includes("strawberry-town"),
    }));
    assert.deepEqual(preview, { retained: true, fit: "contain", matte: theme === "strawberry", town: theme === "strawberry" });
    if (theme === "strawberry") {
      const sidebar = await page.locator(".app-sidebar").evaluate(async root => {
        // Wait for the previous theme's navigation colors to finish transitioning.
        await Promise.all(root.getAnimations({ subtree: true })
          .filter(animation => animation instanceof CSSTransition)
          .map(animation => animation.finished));
        const current = root.querySelector('.sidebar-nav button[aria-current="page"]');
        const other = root.querySelector('.sidebar-nav button:not([aria-current])');
        return {
          fill: getComputedStyle(root).backgroundImage,
          active: getComputedStyle(current).backgroundImage,
          ink: getComputedStyle(current).color,
          dot: getComputedStyle(current, "::after").backgroundColor,
          secondary: getComputedStyle(other).color,
          picker: getComputedStyle(root.querySelector(".sidebar-theme__toggle")).backgroundColor,
        };
      });
      assert.match(sidebar.fill, /radial-gradient.*linear-gradient.*255, 250, 240/);
      assert.match(sidebar.active, /linear-gradient.*rgb\(250, 66, 50\).*rgb\(228, 30, 21\)/);
      assert.ok(colors.includes("rgb(228, 33, 25)"));
      assert.equal(sidebar.ink, "rgb(255, 255, 255)");
      assert.equal(sidebar.dot, sidebar.ink);
      assert.equal(sidebar.secondary, "rgb(96, 62, 52)");
      assert.equal(sidebar.picker, "rgba(255, 255, 255, 0.55)");
      const initialSize = page.viewportSize();
      await page.setViewportSize({ width: 1200, height: 760 });
      const toggle = page.locator(".sidebar-theme__toggle");
      await toggle.click();
      const rail = page.locator(".app-sidebar");
      assert.equal(await rail.evaluate(node => getComputedStyle(node).scrollbarWidth), "none");
      assert.notEqual(await page.locator(".app-content").evaluate(node => getComputedStyle(node).scrollbarWidth), "none");
      await capture("strawberry-picker");
      await rail.evaluate(node => { node.scrollTop = 0; });
      await page.mouse.move(90, 300);
      await page.mouse.wheel(0, 320);
      await page.waitForFunction(() => document.querySelector(".app-sidebar").scrollTop > 0);
      await toggle.click();
      await page.setViewportSize(initialSize);
      assert.equal(await originalVideo.evaluate(video => {
        const film = video.closest(".film");
        const previous = film.dataset.previewBackdrop;
        try {
          delete film.dataset.previewBackdrop;
          return getComputedStyle(video).filter;
        } finally {
          film.dataset.previewBackdrop = previous;
        }
      }), "none");
    }
    await capture(theme);
    await codex.hover();
    await checkPanel();
    const detail = await panel.innerText();
    for (const token of ["Plus", "5 小时", "已用 68%", "7 天", "已用 42%", "示例 · Codex CLI"]) {
      assert.ok(detail.includes(token), detail);
    }
    surfaces.push(await panel.evaluate(node => getComputedStyle(node).backgroundColor));
    await capture(theme + "-hover");
    await codex.click();
    await page.mouse.move(2, 2);
    await page.waitForTimeout(250);
    await checkPanel();
    await page.keyboard.press("Escape");
    await panel.waitFor({ state: "hidden" });
    await dial("workbuddy").hover();
    await checkPanel();
    assert.equal(await dial("workbuddy").locator("text").textContent(), "36%");
    assert.equal(await panel.locator(".agent-quota__meter").count(), 1);
    for (const token of ["套餐基础积分", "360 / 1,000 积分", "平台奖励积分剩余 90.00", "最近读取", "WorkBuddy · 客户端积分"]) {
      assert.ok((await panel.innerText()).includes(token), token);
    }
    assert.equal(await official.count(), 0);
    await page.keyboard.press("Escape");
    assert.equal(await row("codex").locator(".channel-row__status").innerText(), "当前操控目标");
  }
  assert.equal(new Set(normal).size, 4, JSON.stringify(normal));
  assert.equal(new Set(surfaces).size, 4, JSON.stringify(surfaces));

  await checkPlainIcon(namedRow("DeepSeek Harness"));
  await dial("workbuddy").focus();
  await checkPanel();
  await checkNative("native", "off");
  for (const offline of [true, false]) {
    await page.evaluate(value => {
      window.quotaFixture.workbuddyOffline = value;
      window.dispatchEvent(new Event("focus"));
    }, offline);
    await panel.getByText(offline ? "暂未连接 WorkBuddy 客户端" : "已用 36%", { exact: true }).waitFor();
    assert.equal(await dial("workbuddy").locator("text").count(), offline ? 0 : 1);
    assert.equal(await official.count(), 0);
    if (offline) {
      assert.doesNotMatch(await panel.innerText(), /上次读取|最近读取|历史数据|36%|平台奖励|安装|打开套餐|辅助功能/);
      assert.equal(await panel.locator(".agent-quota__meter").count(), 0);
    }
  }
  await page.keyboard.press("Escape");
  await dial("doubao-work").focus();
  await official.click();
  await panel.getByText(/已关闭官方用量页/).waitFor();
  assert.equal(await dial("doubao-work").locator("text").count(), 0);
  assert.doesNotMatch(await panel.innerText(), /private failure|CodexBar|Tokei|最近读取|上次读取|17%/);
  await official.click();
  await panel.getByText("已用 17%", { exact: true }).waitFor();
  assert.equal(await dial("doubao-work").locator("text").textContent(), "17%");
  assert.deepEqual(await page.evaluate(() => window.quotaFixture.connections),
    [{ agentId: "doubao-work" }, { agentId: "doubao-work" }]);
  await page.keyboard.press("Escape");
  await codex.focus();
  await checkPanel();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Tab");
  assert.equal(await panel.evaluate(el => el.contains(document.activeElement)), true);
  const manage = panel.getByRole("button", { name: "管理 Codex 额度账号" });
  if (await manage.count()) {
    await manage.click();
    const modal = page.getByRole("dialog", { name: "Codex 额度账号" });
    await modal.getByText("添加账号", { exact: true }).waitFor();
    await page.keyboard.press("Escape");
    await modal.waitFor({ state: "hidden" });
  }
  const sources = ["off", "zero", "native"];
  for (const source of sources) {
    await codex.hover();
    await switchSource(source);
    if (source === "off") {
      await panel.getByText("查询已关闭", { exact: true }).waitFor();
      assert.equal(await codex.locator("text").count(), 0);
      assert.doesNotMatch(await panel.innerText(), /最近读取|上次读取|未关联套餐/);
    } else if (source === "zero") {
      await panel.getByText("已用 0%", { exact: true }).waitFor();
      assert.equal(await codex.locator("text").textContent(), "0%");
    } else {
      await panel.getByText("已用 68%", { exact: true }).waitFor();
      assert.equal(await codex.locator("text").textContent(), "68%");
    }
    await page.keyboard.press("Escape");
    await panel.waitFor({ state: "hidden" });
  }
  for (const width of [900, 1024, 1200, 1280]) {
    await page.setViewportSize({ width, height: 540 });
    for (const [item, block] of [[codex, "start"], [dial("doubao-work"), "end"]]) {
      await item.evaluate((node, block) => node.scrollIntoView({ block }), block);
      await item.hover();
      await checkPanel();
      await page.keyboard.press("Escape");
      await page.mouse.move(2, 2);
    }
  }
  const audit = await page.evaluate(() => window.quotaFixture);
  assert.ok(audit.requests.length);
  assert.equal(audit.follow.length, initialFollow, "quota interaction changed the follow queue");
  assert.deepEqual(audit.changes, sources.map(source => ({ agentId: "codex", source })));
  // The real follow buttons must remain independent and accessible.
  const work = namedRow("WorkBuddy");
  await work.getByRole("button", { name: "取消跟随" }).click();
  await checkQueue(["codex", "doubao-work"]);
  await checkPlainIcon(work);
  await work.getByRole("button", { name: "跟随", exact: true }).click();
  await work.getByRole("button", { name: "取消跟随" }).waitFor();
  await checkQueue(followed);
  await dial("workbuddy").locator("text").waitFor();
  assert.equal(await dial("workbuddy").locator("text").textContent(), "36%");
  // Adding an Agent no longer moves an active voice target. Move it explicitly.
  assert.equal(await work.locator(".channel-row__status").innerText(), "已在跟随队列");
  assert.equal(await row("codex").locator(".channel-row__status").innerText(), "当前操控目标");
  await work.getByRole("button", { name: "设为当前" }).click();
  await work.getByText("当前操控目标", { exact: true }).waitFor();
  await row("codex").getByRole("button", { name: "设为当前" }).click();
  await row("codex").getByText("当前操控目标", { exact: true }).waitFor();
  await checkQueue(followed);
  const after = await page.evaluate(() => window.quotaFixture);
  for (const { ids, enabled } of after.requests) {
    assert.ok(ids.length >= 1 && ids.length <= 3);
    assert.equal(new Set(ids).size, ids.length);
    assert.ok(ids.every(id => enabled.includes(id) && followed.includes(id)), JSON.stringify({ ids, enabled }));
  }
  assert.equal(after.changes.length, sources.length);
  assert.deepEqual(after.follow.slice(initialFollow).map(v => v.command),
    ["save_agent_selection", "save_agent_selection", "dispatch_remote_cli_binding", "dispatch_remote_cli_binding"]);
  const [removed, added, activated, selected] = after.follow.slice(initialFollow).map(v => v.args.input);
  assert.deepEqual(removed.enabledAgents, ["codex", "doubao-work"]);
  assert.equal(removed.selectedAgentId, "codex");
  assert.deepEqual(added.enabledAgents, ["codex", "doubao-work", "workbuddy"]);
  assert.equal(added.selectedAgentId, "codex");
  assert.equal(added.membershipOnly, true);
  assert.equal(activated.targetSource, "workbuddy");
  assert.deepEqual(activated.enabledAgents, added.enabledAgents);
  assert.deepEqual(selected.enabledAgents, added.enabledAgents);
  assert.equal(selected.targetSource, "codex");
  assert.equal(await row("codex").locator(".channel-row__status").innerText(), "当前操控目标");

  // Swap one queue member. A wallet never fills a dial or changes accounts implicitly.
  const dsh = "deepseek-harness";
  await work.getByRole("button", { name: "取消跟随" }).click();
  await checkQueue(["codex", "doubao-work"]);
  await namedRow("DeepSeek Harness").getByRole("button", { name: "跟随", exact: true }).click();
  await checkQueue(["codex", "doubao-work", dsh]);
  await dial(dsh).hover();
  await panel.getByText("等待 DeepSeek 启动", { exact: true }).waitFor();
  assert.equal(await dial(dsh).getAttribute("aria-label"), "DeepSeek Harness，等待 DeepSeek 启动");
  assert.equal(await dial(dsh).locator(".agent-quota__indicator").innerText(), "等待");
  assert.doesNotMatch(await panel.innerText(), /暂无额度数据|最近读取|充值余额/);
  assert.equal(await page.evaluate(id => {
    window.quotaFixture.dshStopped = false;
    return window.quotaChanged(id);
  }, dsh), 1);
  await panel.getByText("账户余额", { exact: true }).waitFor();
  await panel.getByText(/没有可换算的套餐总额/).waitFor();
  await panel.getByText("充值余额 18.36 元 · 赠金 1.20 元", { exact: true }).waitFor();
  assert.equal(await page.evaluate(() => window.quotaFixture.requests.at(-1).entered), undefined);
  const refresh = panel.getByRole("button", { name: "刷新", exact: true });
  await refresh.click();
  const refreshing = panel.getByRole("button", { name: "刷新中", exact: true });
  await refreshing.waitFor();
  assert.equal(await refreshing.isDisabled(), true);
  assert.equal(await codex.locator("text").textContent(), "68%");
  await page.evaluate(() => window.finishQuotaRefresh());
  await refresh.waitFor();
  assert.deepEqual(await page.evaluate(() => window.quotaFixture.refreshes), [{ agentId: dsh }]);
  assert.equal(await page.evaluate(() => window.quotaFixture.requests.at(-1).entered), undefined);
  await checkPanel();
  await checkNative("native", "api", "off");
  for (const source of ["api", "off", "native"]) {
    await switchSource(source);
    if (source === "api") {
      await panel.getByText("可用余额 6.25 USD", { exact: true }).waitFor();
      assert.doesNotMatch(await panel.innerText(), /充值余额|赠金/);
    } else if (source === "off") {
      await panel.getByText("查询已关闭", { exact: true }).waitFor();
      assert.doesNotMatch(await panel.innerText(), /USD|充值余额|赠金|最近读取|上次读取/);
    } else {
      await panel.getByText("充值余额 18.36 元 · 赠金 1.20 元", { exact: true }).waitFor();
      assert.doesNotMatch(await panel.innerText(), /USD/);
    }
    assert.doesNotMatch(await panel.innerText(), /%|套餐用量|安装|请登录|重新登录/);
    assert.equal(await panel.locator(".agent-quota__meter").count(), 0);
    assert.equal(await dial(dsh).locator("text").count(), 0);
    assert.equal(await official.count(), 0);
  }
  const final = await page.evaluate(() => window.quotaFixture);
  assert.deepEqual(final.connections, audit.connections);
  assert.deepEqual(final.changes.slice(after.changes.length), ["api", "off", "native"]
    .map(source => ({ agentId: dsh, source })));
  for (const { ids, enabled } of final.requests.slice(after.requests.length)) {
    assert.ok(ids.length <= 3 && ids.every(id => enabled.includes(id) && id !== "workbuddy"));
  }
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({ themes: 4, widths: 4, accents: normal, surfaces,
    detected: installedCount, undetected: FIXED_AGENT_OPTIONS.length - installedCount,
    followed: followed.length, plainIcons: FIXED_AGENT_OPTIONS.length - followed.length,
    sourceChanges: final.changes.length, followChanges: final.follow.length - initialFollow,
    officialQueries: final.connections, output }, null, 2));
} finally {
  await browser.close();
}
