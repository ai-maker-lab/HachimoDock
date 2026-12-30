import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { setImmediate as settle } from "node:timers/promises";
import { createVoiceSignalQueue, legacyVoiceBinding, requestVoiceControl } from "./voice-restore.js";
import { voiceRuntimeTarget } from "./voice-runtime-target.js";

// Run the real dashboard callbacks. The native owner alone can start the
// bridge, query a device and issue the microphone command.
const source = readFileSync(new URL("../DeviceDashboard.jsx", import.meta.url), "utf8");
const rearm = source.indexOf("const rearmDeviceVoice =");
const callbacks = source.slice(rearm, source.indexOf("// This controller stays mounted", rearm))
  + "\n({resumeDeviceVoiceAfterCredentialAccess})";

function fixture({ wifi = false, usbActive = false, send, transport, firmwareUpdating = false } = {}) {
  const events = [], calls = [];
  let cleanup, effect;
  const peer = { boardDeviceId: "p4-0123456789ab", bootId: "0123456789abcdef", wifiConnected: true,
    controlTrusted: true, wirelessVoiceInput: true, panelControl: true, usbActive };
  const usb = wifi ? {} : { connected: true, runtime: "esp-p4", boardDeviceId: peer.boardDeviceId,
    connectionId: "9007199254740993", bootId: peer.bootId, transport };
  const voiceTarget = voiceRuntimeTarget(usb, "codex", wifi ? peer : null);
  const voiceTargetKeyRef = { current: voiceTarget.key };
  const controls = runInNewContext(callbacks, {
    AbortController, requestVoiceControl, voiceTargetKeyRef, voiceTarget,
    useCallback: fn => fn, useEffect: fn => { effect = fn; cleanup = fn(); },
    selectedAgentId: "codex", usb, usbIsBle: transport === "ble", firmwareUpdating,
    voiceOnWifi: voiceTarget.kind === "wifi", wifiVoiceTarget: wifi ? peer : null,
    voiceRestoreRef: { current: null }, voiceMapRevision: 0, voiceDispatch: event => events.push(event),
    invoke: async (cmd, payload) => {
      calls.push({ cmd, ...payload.input });
      return send ? send() : { ok: true, running: true, voiceButton: "sw2.hold" };
    },
  });
  return { events, calls, voiceTargetKeyRef, controls, cleanup, remount: effect };
}

for (const wifi of [false, true]) {
  const kind = wifi ? "Wi-Fi" : "USB";
  test(kind + " restore uses the physical key without reading or rewriting a local draft", async () => {
    const { events, calls, remount, cleanup, controls } = fixture({ wifi });
    await settle();
    assert.equal(calls.length, 1);
    assert.equal(calls[0].cmd, "ensure_device_voice_runtime");
    assert.equal(calls[0].interactive, false);
    assert.deepEqual(calls[0].control, { action: "restore", voiceButton: "", agentId: "codex",
      boardDeviceId: "p4-0123456789ab", bootId: "0123456789abcdef", connectionId: wifi ? "" : "9007199254740993" });
    assert.equal(events.at(-1).enabled, true);
    assert.equal(events.at(-1).button, "sw2.hold");
    cleanup();
    remount();
    await settle();
    await controls.resumeDeviceVoiceAfterCredentialAccess();
    assert.deepEqual(calls.map(item => item.control.action), ["restore", "restore", "retry"]);
    assert.ok(calls.every(item => !item.control.voiceButton && !item.interactive));
  });

  test(kind + " unmapped, deferred, failed or ambiguous responses never report readiness", async () => {
    for (const reply of [
      { ok: true, running: true, unmapped: true },
      { ok: true, running: true, deferred: true, message: "请配置语音识别" },
      { ok: false, message: "未送达" },
      { ok: true, running: true },
      { ok: true, running: true, voiceButton: "sw4.hold" },
      { ok: false, running: false, message: "请补充语音识别凭据", voiceButton: "sw3.hold" },
    ]) {
      const { calls, events } = fixture({ wifi, send: () => reply });
      await settle();
      const event = events.at(-1);
      assert.equal(event.enabled, false);
      if (reply.unmapped) assert.equal(event.unmapped, true);
      if (reply.deferred) assert.equal(event.deferred, true);
      if (reply.message) assert.match(event.message, new RegExp(reply.message));
      if (reply.voiceButton === "sw3.hold") assert.equal(event.button, "sw3.hold");
      assert.equal(calls.length, 1);
    }
  });
}

test("a USB takeover, BLE-only link or firmware update blocks voice control", async () => {
  for (const options of [{ wifi: true, usbActive: true }, { transport: "ble" }, { firmwareUpdating: true }]) {
    const { calls, controls } = fixture(options);
    await controls.resumeDeviceVoiceAfterCredentialAccess();
    assert.equal(calls.length, 0);
  }
});

test("late acknowledgement is discarded after target change or unmount", async () => {
  for (const unmount of [true, false]) {
    let complete;
    const { cleanup, voiceTargetKeyRef, events } = fixture({ send: () => new Promise(resolve => { complete = resolve; }) });
    if (unmount) cleanup();
    else voiceTargetKeyRef.current = "another board or agent";
    complete({ ok: true, running: true, voiceButton: "sw1.hold" });
    await settle();
    assert.ok(events.every(event => event.type !== "set_audio_bridge_state"));
  }
});

test("legacy relay start requires one unambiguous encoder mapping on the same board", () => {
  const event = "button.encoder.long_press";
  const reply = { ok: true, boardDeviceId: "original", config: { bindings: [{ event, action: "voice_ptt" }] } };
  const read = value => legacyVoiceBinding(value, "original", "connection");
  assert.deepEqual(read(reply), { scope: "connection", mapped: true });
  assert.equal(read({ ...reply, ok: false }), null);
  assert.equal(read({ ...reply, boardDeviceId: "other" }), null);
  assert.equal(read({ ...reply, config: { bindings: [] } }), null);
  reply.config.bindings[0].action = "disabled";
  assert.deepEqual(read(reply), { scope: "connection", mapped: false });
  reply.config.bindings.push({ event, action: "voice_ptt" });
  assert.equal(read(reply), null);
});

test("ASR configured is not microphone readiness, and a later live unmap clears the key", () => {
  const reducer = source.slice(source.indexOf("const VOICE_INITIAL_STATE"),source.indexOf("function useVoiceBusStatus"));
  const { initial, reduce } = runInNewContext(reducer + "\n({initial:VOICE_INITIAL_STATE,reduce:voiceReducer})");
  const snapshot = (state, value) => reduce(state, { type: "set_voice_runtime", value: { running:true, ...value } });
  const waiting = snapshot(initial, { armed: false, voiceMessage: "等待连接" });
  assert.equal(waiting.audioBridgeEnabled, false);
  assert.equal(waiting.audioBridgeError, "等待连接");
  const ready = snapshot(waiting, { armed:true, voiceButton:"sw2.hold" });
  assert.equal(ready.audioBridgeEnabled, true);
  assert.equal(ready.audioBridgeButton, "sw2.hold");
  assert.equal(ready.audioBridgeError, "");
  const removed = snapshot(ready, { armed:false, voiceButton:"", unmapped:true });
  assert.equal(removed.audioBridgeUnmapped, true);
  assert.equal(removed.audioBridgeEnabled, false);
  assert.equal(removed.audioBridgeButton, "");
});

test("queued stale starts are skipped, and an issued start is followed by the requested stop",async()=>{
  let release;
  const queue=createVoiceSignalQueue();
  const commands=[];
  const pending=queue("board1",()=>true,()=>new Promise(resolve=>{commands.push("start");release=resolve;}));
  await settle();
  let active=true;
  const stale=queue("board2",()=>active,()=>commands.push("stale"));
  active=false;
  const stop=queue(null,()=>false,()=>commands.push("stop"));
  assert.deepEqual(commands,["start"]);
  release({usbSent:true});
  await Promise.all([pending,stale,stop]);
  await queue("board1",()=>true,()=>commands.push("restart"));
  assert.deepEqual(commands,["start","stop","restart"]);
});

test("concurrent start callers share a lost reply without repeating the signal",async()=>{
  const queue=createVoiceSignalQueue();
  let calls=0, reject;
  const send=()=>new Promise((_,fail)=>{calls++;reject=fail;});
  const first=queue("board",()=>true,send);
  await settle();
  const second=queue("board",()=>true,send);
  assert.equal(first,second);
  reject(Error("lost reply"));
  await assert.rejects(first,/lost reply/);
  assert.equal(calls,1);
  await queue("board",()=>true,()=>{calls++;return {ok:true};});
  assert.equal(calls,2);
});
