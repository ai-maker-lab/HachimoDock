import test from "node:test";
import assert from "node:assert/strict";
import { requireButtonReadback } from "../lib/button-readback.js";
import { DEVICE_BUTTON_CONFIG_MODEL_VERSION, DEVICE_BUTTON_CONFIG_STORAGE_KEY } from "../component-center/button-config.js";
import { decodeBluetoothShortcut } from "../lib/bluetooth-shortcut.js";
import { readFileSync } from "node:fs";

// Run the production callback body, with transport/setState boundaries stubbed.
// No copied decision logic, React mount, Tauri invocation or physical device.
const source = readFileSync(new URL("../DeviceDashboard.jsx", import.meta.url), "utf8");
const prefix = "const refreshButtonConfigFromBoard = useCallback(async () => {";
const start = source.indexOf(prefix);
assert.ok(start >= 0);
const end = source.indexOf("\n  }, [", start);
assert.ok(end > start);
const body = source.slice(start + prefix.length, end);
const schema = source.slice(source.indexOf("export const VOICE_CONFIG_STORAGE_KEY"),
  source.indexOf("export async function dispatchBoardButtonConfig")).replaceAll("export ", "");
const buttonApi = new Function("DEVICE_BUTTON_CONFIG_MODEL_VERSION", "DEVICE_BUTTON_CONFIG_STORAGE_KEY",
  "decodeBluetoothShortcut", "navigator", schema + "\nreturn { usesPicoButtonDefaults, effectiveButtonConfig, " +
  "normalizeVoiceConfig, buttonConfigForDevice, boardButtonConfigMatchesClient, buttonDifferenceMessage, " +
  "resolveButtonConfigForRuntime, buildBoardButtonConfigBindings };")(
  DEVICE_BUTTON_CONFIG_MODEL_VERSION, DEVICE_BUTTON_CONFIG_STORAGE_KEY, decodeBluetoothShortcut, { platform: "Win32" });

function fixture({ matches = false, delayed = false, systemSettings = true, queryReply, overrides } = {}) {
  let acknowledge, started;
  const entered = new Promise(resolve => { started = resolve; });
  const ack = new Promise(resolve => { acknowledge = resolve; });
  const events = [], writes = [];

  const queryToken = { current: 0 }, revision = { current: 1 }, target = { current: "board/connection/boot" };
  const bindings = {
    usb: { connected: true, runtime: "esp-p4", capabilities: { systemSettings } }, hasKnownRuntime: true,
    requireButtonReadback, isP4Runtime: true, SETTINGS_NOT_READY: "系统设置暂未生效",
    effectiveButtonConfig: buttonApi.effectiveButtonConfig, picoDefaults: false,
    buttonConfigTargetBoardDeviceId: "board", buttonConfigQueryTokenRef: queryToken,
    buttonConfigRevisionRef: revision, voiceTarget: { key: target.current }, voiceTargetKeyRef: target,
    voiceConfigRef: { current: { enabled: true, buttonActions: { p4_sw3_long: "system_settings" } } }, normalizeVoiceConfig: x => x,
    buttonConfigForDevice: config => config,
    resolveButtonConfigForRuntime: config => ({ config, voiceButton: "sw2", voiceEnabled: true }),
    dispatchBoardButtonConfig: async input => { writes.push(input); throw Error("automatic write"); },
    invoke: async command => { assert.equal(command, "usb_get_button_config"); started(); if (delayed) await ack; return queryReply ?? { ok:true,boardDeviceId:"board",bindings:[{event:"button.sw3.short_press",action:"page_back"}] }; },
    boardButtonConfigMatchesClient: () => matches, buttonDifferenceMessage: () => "采用设备配置",
    setVoiceConfigOtaState: x => events.push(["state", x]),
    setVoiceConfigDirty: x => events.push(["dirty", x]),
    ...overrides,
  };
  const run = new Function(...Object.keys(bindings), `return async function () {${body}\n}`)(...Object.values(bindings));
  return { run, entered, acknowledge, events, writes, queryToken, revision, target };
}

for (const change of ["query", "revision", "connection"]) {
  test(`discard old button read after ${change} changes`, async () => {
    const f = fixture({ delayed: true });
    const pending = f.run();
    await f.entered;
    if (change === "query") f.queryToken.current++;
    if (change === "revision") f.revision.current++;
    if (change === "connection") f.target.current = "other-board/new-connection";
    const count = f.events.length;
    f.acknowledge();
    await pending;
    assert.equal(f.events.length, count);
    assert.equal(f.writes.length, 0);
  });
}

test("a valid different mapping on connection requires an explicit choice", async () => {
  const f = fixture();
  await f.run();
  assert.equal(f.writes.length, 0);
  assert.ok(f.events.some(([type, value]) => type === "state" && value.message.includes("采用设备配置")));
  assert.ok(f.events.some(([type, value]) => type === "dirty" && value));
});

test("a matching current button map returns verified bindings and clears pending edits without writing", async () => {
  const f = fixture({ matches: true });
  const readback = await f.run();
  assert.equal(f.writes.length, 0);
  assert.equal(readback.boardDeviceId, "board");
  assert.deepEqual(readback.bindings, [{event: "button.sw3.short_press", action: "page_back"}]);
  assert.ok(f.events.some(([type, value]) => type === "dirty" && value === false));
  assert.equal(f.events.at(-1)[1].tone, "success");
});

test("matching supported bindings still show a deferred system settings action", async () => {
  const f = fixture({ matches: true, systemSettings: false });
  await f.run();
  assert.equal(f.writes.length, 0);
  assert.ok(f.events.some(([type, value]) => type === "state" && value.tone === "warning"));
});

const picoUsb = {
  connected: true, transport: "usb", runtime: "esp-p4", boardDeviceId: "board",
  firmware: "0.7.179-p4-r393-pico", capabilities: { inputDoublePress: true },
};
const picoConfig = buttonApi.normalizeVoiceConfig({});
function picoReadback(action = "disabled") {
  const actions = { ...picoConfig.buttonActions, p4_sw3_long: action || "disabled" };
  const bindings = buttonApi.buildBoardButtonConfigBindings(actions, picoConfig.buttonValues, "esp-p4", true)
    .filter(row => action || row.event !== "button.sw3.long_press");
  return { ok: true, boardDeviceId: "board", config: { bindings } };
}
function picoScope(usb = picoUsb, current = picoConfig) {
  return { ...buttonApi, usb, picoDefaults: buttonApi.usesPicoButtonDefaults(usb), voiceConfigRef: { current } };
}

test("USB Pico R393 verifies SW3 as unbound without changing the shared draft or writing", async () => {
  for (const action of ["disabled", null]) {
    const overrides = picoScope();
    const f = fixture({ overrides, queryReply: picoReadback(action) });
    await f.run();
    assert.equal(f.events.at(-1)[1].tone, "success");
    assert.deepEqual(f.events.at(-2), ["dirty", false]);
    assert.equal(f.writes.length, 0);
    assert.equal(buttonApi.effectiveButtonConfig(picoConfig, overrides.picoDefaults).buttonActions.p4_sw3_long, "disabled");
    assert.equal(picoConfig.buttonActions.p4_sw3_long, "system_settings");
  }
});

test("unknown, conflicting, older and WiFi6 targets do not inherit the Pico exception", async () => {
  for (const patch of [
    { firmware: "" }, { firmware: "0.7.74-p4-video1" }, { firmware: "0.7.179-p4-r393-wifi6" },
    { capabilities: { firmwareUpdate: { hardwareBoardModel: "wifi6" } } },
    { capabilities: { firmwareUpdate: { boardModel: "wifi6" } } },
  ]) {
    const overrides = picoScope({ ...picoUsb, ...patch });
    assert.equal(overrides.picoDefaults, false);
    const f = fixture({ overrides, queryReply: picoReadback() });
    await f.run();
    assert.equal(f.events.at(-1)[1].message, "系统设置暂未生效");
  }
  for (const patch of [{ transport: "ble" }, { connected: false }, { runtime: "linux" }, { capabilities: { systemSettings: true } }]) {
    assert.equal(buttonApi.usesPicoButtonDefaults({ ...picoUsb, ...patch }), false);
  }
});

test("Pico keeps real SW3 conflicts and deferred custom settings visible", async () => {
  for (const action of ["page_back", "agent_prompt", "voice_ptt"]) {
    const f = fixture({ overrides: picoScope(), queryReply: picoReadback(action) });
    await f.run();
    assert.deepEqual(f.events.at(-2), ["dirty", true]);
    assert.match(f.events.at(-1)[1].message, /SW3 长按/);
    assert.equal(f.writes.length, 0);
    const custom = { ...picoConfig, buttonActions: { ...picoConfig.buttonActions, p4_sw3_long: action } };
    assert.equal(buttonApi.effectiveButtonConfig(custom, true), custom);
  }
  const custom = { ...picoConfig, buttonActions: { ...picoConfig.buttonActions, p4_sw2_long: "system_settings" } };
  const f = fixture({ overrides: picoScope(picoUsb, custom), queryReply: picoReadback() });
  await f.run();
  assert.equal(f.events.at(-1)[1].message, "系统设置暂未生效");
});

test("explicit Pico sync verifies the effective map but saves the original cross-device preference", async () => {
  const marker = "const applyVoiceConfigOverUsb = useCallback(async () => {";
  const begin = source.indexOf(marker) + marker.length;
  const body = source.slice(begin, source.indexOf("\n  }, [", begin));
  const writes = [], saved = [], states = [];
  const deps = {
    ...picoScope(), buttonConfigRevisionRef: { current: 1 }, voiceTarget: { key: "board" },
    voiceTargetKeyRef: { current: "board" }, isP4Runtime: true, requireButtonReadback,
    dispatchBoardButtonConfig: async input => writes.push(input),
    invoke: async op => { assert.equal(op, "usb_get_button_config"); return picoReadback(); },
    storeButtonDraft: draft => saved.push(draft), refreshVoiceMapping() {}, setVoiceConfigDirty() {},
    setVoiceConfigOtaState: state => states.push(state),
  };
  await new Function(...Object.keys(deps), "return (async()=>{" + body + "})();")(...Object.values(deps));
  assert.equal(states.at(-1).tone, "success");
  assert.equal(writes.length, 1);
  assert.equal(writes[0].buttonActions.p4_sw3_long, "disabled");
  assert.equal(saved[0].buttonActions.p4_sw3_long, "system_settings");
});

test("a malformed or foreign USB query cannot trigger client-authoritative repair", async () => {
  for (const queryReply of [{}, {ok:true,boardDeviceId:"other",bindings:[{event:"e",action:"a"}]}]) {
    const f=fixture({queryReply});
    assert.equal(await f.run(), null);
    assert.equal(f.writes.length,0);
    assert.ok(f.events.some(([type, value])=>type==="dirty" && value));
    assert.ok(f.events.some(([type,value])=>type==="state" && value.message.includes("已停止自动写入")));
  }
});

test("adopting device buttons re-reads the selected device and never writes to the board", async () => {
  const prefix = "const adoptDeviceButtons = async () => {";
  const start = source.indexOf(prefix) + prefix.length;
  const body = source.slice(start, source.indexOf("\n  };", start));
  for (const wireless of [true, false]) {
    for (const stale of [true, false]) {
      const saved = [], reads = [], state = {ok:true, boardDeviceId:"b", bindings:[{event:"e",action:"page_back"}]};
      const scope = {current:"target"};
      const read = async op => { reads.push(op); if (stale) scope.current = "other"; return state; };
      const deps = {
        usb:{connected:!wireless,boardDeviceId:"b",runtime:"esp-p4"}, wifiInputTarget:{boardDeviceId:"b"}, picoDefaults:false,
        buttonConfigRevisionRef:{current:1}, wifiInputScope:"target", voiceTarget:{key:"target"},
        voiceTargetKeyRef:scope, wifiInputScopeRef:scope, setVoiceConfigOtaState:()=>{},
        wifiDeviceControl:(_invoke,_wifi,op)=>read(op), invoke:op=>read(op),
        isP4Runtime:true, requireButtonReadback, P4_RUNTIME_ID:"esp-p4",voiceConfigRef:{current:{}},
        mergeBoardButtonConfig:(_config,_state,_runtime,migrate)=>{ assert.equal(migrate,false); return state; },
        boardButtonConfigMatchesClient:()=>true, saveVoiceConfigToStorage:value=>saved.push(value),
        setVoiceConfig:()=>{},setVoiceConfigDirty:()=>{},setButtonConfigHydratedFor:()=>{},
      };
      await new Function(...Object.keys(deps), `return (async()=>{${body}})()`)(...Object.values(deps));
      assert.deepEqual(reads,[wireless?"readInput":"usb_get_button_config"]);
      assert.deepEqual(saved,stale?[]:[state]);
    }
  }
});
