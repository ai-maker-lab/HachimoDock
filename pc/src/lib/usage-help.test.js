import test from "node:test";
import assert from "node:assert/strict";
import { buildUsageHelp, friendlyControlLabel, realtimeReadiness } from "./usage-help.js";

const rows = [
  { id: "one", label: "SW1 长按", defaultAction: "voice_ptt" },
  { id: "two", label: "SW2 长按", defaultAction: "realtime_chat" },
  { id: "confirm", label: "SW1 短按", defaultAction: "page_enter" },
  { id: "back", label: "SW3 短按", defaultAction: "page_back" },
  { id: "pages", label: "SW2 短按", defaultAction: "component_center" },
];
test("instructions follow current keys, including unbound actions and multiple bindings", () => {
  const defaults = buildUsageHelp(rows);
  assert.match(defaults.voice, /仅在设备宠物主页.*按住 1 键说话/);
  assert.match(defaults.confirm, /短按 1 键确认发送/);
  assert.match(defaults.chat, /仅在设备宠物主页.*长按 2 键开始聊天.*短按 3 键结束/);
  assert.match(defaults.back, /短按 3 键/);
  const swapped = buildUsageHelp(rows, { one: "realtime_chat", two: "voice_ptt", confirm: "page_back", back: "page_enter" }, true, true);
  assert.match(swapped.voice, /仅在设备宠物主页.*按住 2 键/);
  assert.match(swapped.confirm, /短按 3 键/);
  assert.match(swapped.chat, /仅在设备宠物主页.*长按 1 键.*短按 1 键结束/);
  assert.match(buildUsageHelp(rows, { back: "disabled" }).chat, /再次执行相同操作结束/);
  assert.equal(swapped.pending, true);
  assert.match(buildUsageHelp(rows, { two: "disabled" }).chat, /尚未设置快捷键/);
  assert.match(buildUsageHelp(rows, {}, false).voice, /键盘配置 → 按钮配置/);
  assert.match(buildUsageHelp(rows, { confirm: "disabled" }).confirm, /手动发送/);
  assert.match(buildUsageHelp(rows, { one: "realtime_chat" }).chat, /长按 1 键或长按 2 键/);
  assert.match(buildUsageHelp().voice, /连接设备后.*键盘配置 → 按钮配置/);
  assert.doesNotMatch(buildUsageHelp(rows, {}, false).voice, /开启|启用/);
  assert.equal(friendlyControlLabel("摇杆中按短按"), "按下摇杆");
});

test("chat prerequisites give an actionable next step without claiming a cloud test passed", () => {
  const ready = { deviceOnline: true, appearance: {}, personaReady: true, settings: { ttsConfigured: true, asrConfigured: true, llmConfigured: true } };
  assert.equal(realtimeReadiness(ready), null);
  assert.match(realtimeReadiness({ ...ready, deviceOnline: false }).message, /连接设备/);
  assert.equal(realtimeReadiness({ ...ready, appearance: null }).action, "appearance");
  assert.equal(realtimeReadiness({ ...ready, personaReady: false }).action, "persona");
  assert.equal(realtimeReadiness({ ...ready, settings: {} }).action, "api");
  assert.match(realtimeReadiness({ ...ready, settings: { ttsConfigured: true, asrConfigured: true } }).message, /对话大模型/);
  for (const [configured, missing] of [["asrConfigured", "语音合成（TTS）"], ["ttsConfigured", "语音识别（ASR）"]]) {
    const settings = {llmConfigured: true, [configured]: true};
    assert.equal(realtimeReadiness({ ...ready, settings }).message, `请先配置${missing}。`);
  }
  assert.match(realtimeReadiness({ ...ready, loading: true }).message, /正在检查/);
  assert.equal(realtimeReadiness({ ...ready, failed: true }).action, "retry");
});
