import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { realtimeStartFailure } from "./realtime-press.js";
import { buildRealtimeChatStartInput, normalizePersonaVoice } from "./persona-voice.js";
import defaults from "./persona-defaults.json" with { type: "json" };

const read = path => readFileSync(new URL("../../src-tauri/src/" + path, import.meta.url), "utf8");

test("start failure belongs to an idle target and never overwrites an active session", () => {
  const current = { active: false, state: "idle" };
  const payload = { boardDeviceId: "p4-0123456789ab", error: "未设置声音" };
  assert.equal(realtimeStartFailure(current, payload, "another"), current);
  assert.equal(realtimeStartFailure(current, {}, ""), current);
  assert.equal(realtimeStartFailure(current, { ...payload, error: "  " }, ""), current);
  const active = { active: true, state: "listening", sessionId: "new" };
  assert.equal(realtimeStartFailure(active, payload, payload.boardDeviceId), active);
  assert.deepEqual(realtimeStartFailure(current, payload, payload.boardDeviceId), { ...current, ...payload });
});

test("editor and native loader share factory persona, voice and language rules", () => {
  const input=buildRealtimeChatStartInput({id:"builtin-terrier",personaVoice:normalizePersonaVoice(null,{isBuiltin:true})},"board");
  assert.equal(input.voice.speaker, defaults.terrier.voice.speaker);
  assert.equal(input.displayName, defaults.terrier.persona.display_name);
  assert.equal(input.greeting, defaults.terrier.persona.greeting);
  assert.ok(input.systemPrompt.endsWith(defaults.language.zh+"\n"+defaults.rules));
  const loader = read("realtime_chat/native_persona.rs");
  assert.match(loader,/include_str!\("\.\.\/\.\.\/\.\.\/src\/lib\/persona-defaults\.json"\)/);
  assert.match(loader,/None if builtin/);
  assert.match(loader,/None => return Err\(UNCONFIGURED/);
});

test("USB and Wi-Fi hardware paths use scoped native observations and consume only matching tokens", () => {
  const rtc = read("realtime_chat.rs"), hardware = read("realtime_chat/hardware.rs"), wifi = read("lan_agent/press.rs");
  assert.doesNotMatch(rtc+hardware+wifi,/realtime-chat-request|lan-realtime-press|lan_realtime_toggle/);
  assert.match(rtc,/hardware::admit_key/);
  assert.match(rtc,/usb_origin\.is_some_and/);
  assert.match(hardware,/usb_query_active_appearance/);
  assert.match(hardware,/lan_query_active_appearance/);
  assert.match(hardware,/native_persona::load/);
  assert.match(wifi,/admission\.claim/);
  assert.match(wifi,/action\.accepts_session/);
  assert.match(wifi,/binding\.exchange\(key.seq\)/);
  assert.match(wifi,/failed_press/);
  assert.match(hardware,/query_realtime_appearance/);
  assert.match(hardware,/send_notice_bound/);
  const fail = read("lan_agent/runtime_events.rs").split("fn failed_press(")[1].split("fn event(")[0];
  assert.match(fail,/confirm\(\)\?/);
  assert.match(fail,/exchange_checked\(1, Some\(&notice\)/);
  assert.doesNotMatch(fail,/exchange\(usb, 2/);
  assert.match(wifi,/stop_wifi_bound/);
});

test("a transcript is sent once, transport progress carries no second copy", () => {
  const lib=read("lib.rs");
  const emit=lib.slice(lib.indexOf("fn emit_device_voice_transcript("),lib.indexOf("fn complete_device_voice_context("));
  assert.equal(emit.match(/emit\("voice-transcript",/g)?.length,1);
  assert.doesNotMatch(emit,/usb-audio-stream/);
  assert.match(lib,/emit_device_voice_transcript\(&context, "finalizing"/);
  assert.match(lib,/finish_device_voice_capture\(&context, completed.total_bytes != 0\)/);
  const relay=read("usb_audio.rs");
  assert.doesNotMatch(relay,/session\.pcm/);
  assert.match(relay,/session\.checksum = fnv1a64_update/);
});
