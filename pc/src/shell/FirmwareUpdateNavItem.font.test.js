// Exercise the sidebar's real effects and rendered states without a device.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";
import { transformSync } from "esbuild";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import * as versions from "../lib/firmware-version.js";
import { pairedWifiTarget } from "./DeviceContext.pure.js";

const { code } = transformSync(readFileSync(new URL("./FirmwareUpdateNavItem.jsx", import.meta.url), "utf8"),
  { loader: "jsx", format: "cjs" });
const boardDeviceId = "p4-010203040506", bootId = "0000000000000001";
const firmware = "0.7.154-p4-r354-wifi6";
const wifi = (patch = {}) => pairedWifiTarget({
  boardDeviceId, bootId, firmware, bundledFirmwareVersion: firmware, firmwareDisposition: "latest", needsFontCheck: true,
  wifiConnected: true, wirelessOta: true, controlTrusted: true, panelControl: true, rtcKey: 253, ...patch,
});
const flush = () => new Promise(setImmediate);

function fixture(ensure = () => {}) {
  const calls = [], state = [], effects = [], timers = new Map();
  let index, view, progress;
  const hooks = {
    ...React,
    useState(initial) {
      const i = index++;
      if (!(i in state)) state[i] = initial;
      return [state[i], value => { state[i] = typeof value === "function" ? value(state[i]) : value; }];
    },
    useEffect(fn, deps) {
      const i = index++, prev = effects[i];
      if (prev && deps.every((v, j) => v === prev.deps[j])) return;
      prev?.cleanup?.();
      effects[i] = { deps, cleanup: fn() };
    },
  };
  const module = { exports: {} };
  runInNewContext(code, {
    module,
    setTimeout(fn, ms) { timers.set(fn, ms); return fn; },
    clearTimeout(fn) { timers.delete(fn); },
    require(name) {
      if (name === "react") return hooks;
      if (name.endsWith("firmware-version.js")) return versions;
      return {
        Download: "svg", LoaderCircle: "svg", useToast: () => ({}), useExitProtection() {},
        useFirmwareProgress: () => progress, isFirmwareUpdating: () => Boolean(progress),
        async invoke(command, args) {
          if (command === "usb_get_bundled_firmware_info") return { currentVersion: firmware, version: firmware, firmwareDisposition: "latest" };
          assert.equal(command, "ensure_device_bubble_font");
          calls.push({ ...args });
          return ensure(calls.length);
        },
      };
    },
  });
  return {
    calls, timers,
    render(target = wifi(), usb = {}, updating = false) {
      progress = updating ? { label: "更新中" } : null;
      index = 0;
      view = module.exports.default({ wifi: target, usb });
      return renderToStaticMarkup(view);
    },
    retry() { React.Children.toArray(view.props.children).find(n => n.props.children === "重试字库").props.onClick(); },
    async tick(delay) {
      assert.deepEqual([...timers.values()], [delay]);
      const [fn] = timers.keys();
      timers.delete(fn);
      fn();
      await flush();
    },
  };
}

test("a valid sleep notice shows asleep instead of disconnected and does not probe another board", () => {
  const f = fixture();
  const sleeping = { connected: false, scanState: "sleeping", sleepWake: { wakeUtcMs: Date.now() + 90_000 } };
  for (const peer of [null, wifi()]) {
    const html = f.render(peer, sleeping);
    assert.match(html, /已休眠/);
    assert.doesNotMatch(html, /未连接|核对字库|已最新|<button/);
  }
  assert.deepEqual(f.calls, []);
  assert.match(f.render(null, { ...sleeping, sleepWake: { wakeUtcMs: Date.now() - 1 } }), /未连接/);
});

test("Wi-Fi preserves versions but yields control to USB until the same boot is free", async () => {
  const f = fixture();
  const busy = f.render(wifi({ rtcKey: 255 }));
  assert.match(busy, /已最新/);
  assert.doesNotMatch(busy, /USB 占用|USB 控制|重试字库|字库待核对/);
  assert.match(busy, /r354-wifi6/);
  const older = { firmware: "0.7.154-p4-r353-wifi6", firmwareDisposition: "update" };
  assert.match(f.render(wifi({ ...older, rtcKey: 255, firmwareDisposition: "usbBusy" })), /<button[^>]*disabled[^>]*>更新/);
  assert.equal(f.calls.length, 0);
  assert.match(f.render(wifi(older)), />更新</);
  await flush();
  assert.doesNotMatch(f.render(), /USB 占用|字库/);
  assert.deepEqual(f.calls, [{ board: boardDeviceId, connection: null, boot: bootId }]);
});

test("Wi-Fi waits for capability and trust, retries only read failures with capped backoff", async () => {
  const f = fixture(n => { if (n < 7) throw { code: "font_probe_unavailable", message: "timeout" }; });
  f.render(wifi({ controlTrusted: false }));
  f.render(wifi({ panelControl: false }));
  assert.equal(f.calls.length, 0);
  f.render();
  await flush();
  for (const delay of [5000, 10000, 20000, 40000, 60000, 60000]) {
    assert.match(f.render(), /字库待核对/);
    assert.doesNotMatch(f.render(), /重试字库/);
    await f.tick(delay);
  }
  assert.doesNotMatch(f.render(), /字库/);
  assert.equal(f.calls.length, 7);
  assert.equal(f.timers.size, 0);
});

test("device-side USB lease between status polls pauses pending retries and recovers when released", async () => {
  const f = fixture(n => { if (n === 1) throw { code: "usb_busy", message: "busy" }; });
  f.render();
  await flush();
  assert.doesNotMatch(f.render(), /USB 占用|USB 控制|重试字库|字库待核对/);
  f.render(wifi({ rtcKey: 255 }));
  assert.equal(f.timers.size, 0);
  f.render();
  await flush();
  assert.doesNotMatch(f.render(), /USB 占用|字库/);
  assert.equal(f.calls.length, 2);
});

test("a Wi-Fi write failure stays manual across ordinary polls and a brief reconnect", async () => {
  const f = fixture(n => { if (n === 1) throw "无线字库传输连接中断"; });
  f.render();
  await flush();
  assert.match(f.render(), /重试字库/);
  f.render(null);
  assert.match(f.render(), /重试字库/);
  assert.equal(f.calls.length, 1);
  assert.equal(f.timers.size, 0);
  f.retry();
  f.render();
  await flush();
  assert.doesNotMatch(f.render(), /重试字库/);
  assert.equal(f.calls.length, 2);
});

test("unknown Wi-Fi failures cannot opt into automatic retry by their wording", async () => {
  for (const error of ["字库状态暂不可用", { code: "write_failed", message: "设备的 USB 控制通道正被占用" }]) {
    const f = fixture(() => { throw error; });
    f.render();
    await flush();
    assert.match(f.render(), /重试字库/);
    assert.equal(f.timers.size, 0);
  }
});

test("OTA cancels a scheduled check and a late Wi-Fi result cannot override a USB check", async () => {
  let reject;
  const f = fixture(n => {
    if (n === 1) throw { code: "font_probe_unavailable" };
    if (n === 2) return new Promise((_, fail) => { reject = fail; });
  });
  f.render();
  await flush();
  f.render(wifi(), {}, true);
  assert.equal(f.timers.size, 0);
  f.render();
  const usb = { connected: true, boardDeviceId, connectionId: "17", firmware, needsFontCheck: true, runtime: "esp-p4" };
  f.render(null, usb);
  reject({ code: "font_probe_unavailable" });
  await flush();
  assert.equal(f.timers.size, 0);
  assert.doesNotMatch(f.render(null, usb), /字库/);
  assert.deepEqual(f.calls[2], { board: boardDeviceId, connection: "17", boot: null });
});


test("sidebar trusts the native offer rather than inferring an update from labels", () => {
  const f = fixture();
  for (const disposition of [undefined, "unknown", "needsUsb", "blocked", "latest"]) {
    const html = f.render(wifi({ firmware: "0.1.1", needsFontCheck: false, firmwareDisposition: disposition }));
    assert.doesNotMatch(html, />更新</);
  }
  assert.match(f.render(wifi({ firmwareDisposition: "update", needsFontCheck: false })), />更新</);
});
