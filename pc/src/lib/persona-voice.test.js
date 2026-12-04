/**
 * [Input] `lib/persona-voice.js` pure helpers.
 * [Output] Unit coverage for defaults, factory Terrier persona, normalization/configured flag,
 *          validation, speaker labels, realtime system prompt assembly, and the pending-setup marker.
 * [Pos] test node in ref/src/lib
 * [Sync] If this file changes, update `ref/src/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import {
  BUILTIN_TERRIER_PERSONA_VOICE,
  DEFAULT_SPEAKER_ID,
  DOUBAO_SPEAKERS,
  PERSONA_TEMPLATES,
  TTS_PROVIDER_DOUBAO,
  buildRealtimeSystemPrompt,
  clearPersonaSetupPending,
  createDefaultPersonaVoice,
  effectiveSpeakerId,
  listPersonaSetupPending,
  markPersonaSetupPending,
  normalizePersonaVoice,
  renamePersona,
  withAppearancePersona,
  buildRealtimeChatStartInput,
  personaSummaryLabel,
  validatePersonaVoice,
  voiceSpecFor,
} from "./persona-voice.js";

test("built-in Terrier ships Peiqi 2.0 without changing the general voice default", () => {
  const factory = normalizePersonaVoice(null, { name: "西高地小狗", isBuiltin: true });
  assert.equal(factory.configured, true);
  assert.equal(factory.persona.display_name, "小西");
  assert.match(factory.persona.greeting, /汪/);
  assert.equal(factory.voice.provider, TTS_PROVIDER_DOUBAO);
  assert.equal(factory.voice.speaker, "zh_female_peiqi_uranus_bigtts");
  assert.equal(BUILTIN_TERRIER_PERSONA_VOICE.voice.speaker, factory.voice.speaker);
  assert.equal(personaSummaryLabel(factory), "小西");
  assert.equal(personaSummaryLabel(factory, { ttsProvider: "volcengine" }), "小西 · 佩奇猪 2.0");
  assert.equal(DEFAULT_SPEAKER_ID, "zh_female_vv_uranus_bigtts");
  assert.ok(DOUBAO_SPEAKERS.some((speaker) => speaker.id === factory.voice.speaker && speaker.label === "佩奇猪 2.0"));
  assert.ok(DOUBAO_SPEAKERS.some((speaker) => speaker.id === DEFAULT_SPEAKER_ID));
});

test("Terrier preserves saved voices and cloned voices while factory reset uses Peiqi", () => {
  const saved={persona:{display_name:"我的小西",style:"沉稳"},voice:{speaker:DEFAULT_SPEAKER_ID,clone_speaker_id:"S_test_clone",speed:0.8,volume:0.7}};
  const record=normalizePersonaVoice(saved,{isBuiltin:true});
  assert.equal(record.voice.speaker,DEFAULT_SPEAKER_ID);
  assert.equal(effectiveSpeakerId(record.voice),"S_test_clone");
  assert.equal(record.voice.speed,0.8); assert.equal(record.voice.volume,0.7);
  assert.equal(record.persona.display_name,"我的小西");
  const reset=createDefaultPersonaVoice({isBuiltin:true});
  assert.equal(effectiveSpeakerId(reset.voice),"zh_female_peiqi_uranus_bigtts");
  assert.equal(reset.voice.clone_speaker_id,"");
});

test("a custom appearance without a document gets defaults but is reported as not configured", () => {
  const record = normalizePersonaVoice(null, { name: "Apex Nessie", description: "一只好奇又温柔的绿色长颈小水怪。" });
  assert.equal(record.configured, false);
  assert.equal(record.persona.display_name, "Apex Nessie");
  assert.equal(record.persona.intro, "一只好奇又温柔的绿色长颈小水怪。");
  assert.equal(record.persona.style, PERSONA_TEMPLATES[0].style);
  assert.equal(record.voice.speaker, DEFAULT_SPEAKER_ID);
  assert.equal(personaSummaryLabel(record), "未配置人设");
});

test("a saved document is normalized, clamped and reported as configured", () => {
  const record = normalizePersonaVoice(
    {
      persona: { display_name: " Torti ", style: "毒舌", language: "EN", forbidden: "" },
      voice: { provider: "something-else", speaker: "zh_female_gaolengyujie_moon_bigtts", speed: 9, volume: -1 },
    },
    { name: "Torti" },
  );
  assert.equal(record.configured, true);
  assert.equal(record.persona.display_name, "Torti");
  assert.equal(record.persona.language, "en");
  assert.equal(record.persona.forbidden, "");
  assert.equal(record.voice.provider, TTS_PROVIDER_DOUBAO);
  assert.equal(record.voice.speed, 2);
  assert.equal(record.voice.volume, 0.2);
  assert.equal(personaSummaryLabel(record, { ttsProvider: "" }), "Torti · Vivi 2.0");
  assert.match(record.voiceMigrationNotice, /旧版音色/);
});

test("validation requires name, style and a speaker; cloned voice satisfies the speaker rule", () => {
  const empty = validatePersonaVoice({ persona: { display_name: "", style: "" }, voice: { speaker: "" } });
  assert.deepEqual(Object.keys(empty).sort(), ["display_name", "speaker", "style"]);
  const cloned = validatePersonaVoice({ persona: { display_name: "A", style: "B" }, voice: { speaker: "", clone_speaker_id: "S_abc" } });
  assert.deepEqual(cloned, {});
  assert.equal(effectiveSpeakerId({ speaker: "x", clone_speaker_id: "S_abc" }), "S_abc");
  assert.equal(effectiveSpeakerId({ speaker: "x" }), "x");
});

test("realtime system prompt carries persona body, language rule and spoken-style rules", () => {
  const prompt = buildRealtimeSystemPrompt(createDefaultPersonaVoice({ name: "小黑", description: "一只黑猫" }).persona);
  assert.match(prompt, /^你是「小黑」。一只黑猫/);
  assert.match(prompt, /始终用中文回答/);
  assert.match(prompt, /不超过五十个字/);
  assert.match(prompt, /不要输出 Markdown/);
});

test("pending-setup marker is a no-op without localStorage and round-trips with it", () => {
  markPersonaSetupPending("a1");
  assert.deepEqual(listPersonaSetupPending(), []);
  const store = new Map();
  globalThis.localStorage = {
    getItem: (key) => (store.has(key) ? store.get(key) : null),
    setItem: (key, value) => store.set(key, String(value)),
  };
  try {
    markPersonaSetupPending("a1");
    markPersonaSetupPending("a2");
    assert.deepEqual(listPersonaSetupPending(), ["a1", "a2"]);
    clearPersonaSetupPending("a1");
    assert.deepEqual(listPersonaSetupPending(), ["a2"]);
  } finally {
    delete globalThis.localStorage;
  }
});

test("only bounded provider-scoped fields round trip through appearance storage and realtime IPC", () => {
  const raw = { voice: { tts_overrides: {
    mimo: { model: "mimo-v2.5-tts", voice: " 冰糖 ", apiKey: "fixture" },
    openai: { model: "model", voice: "pet", baseUrl: "https://example.test/custom/v1" },
    other: { voice: "ignore" },
  } } };
  const saved = normalizePersonaVoice(raw, { isBuiltin: true });
  const slots = { mimo: { model: "mimo-v2.5-tts", voice: "冰糖" },
    openai: { model: "model", voice: "pet", baseUrl: "https://example.test/custom/v1/audio/speech" } };
  assert.deepEqual(saved.voice.tts_overrides, slots);
  assert.deepEqual(voiceSpecFor(saved).ttsOverrides, slots);
  const settings = { ttsProvider: "openai", ttsModel: "model", ttsBaseUrl: slots.openai.baseUrl, ttsVoice: "global" };
  assert.equal(personaSummaryLabel(saved, settings), "小西 · 自定义 TTS · pet");
  for (const changes of [{ ttsModel: "new" }, { ttsBaseUrl: "https://example.test/custom/v1/chat/completions" },
    { ttsBaseUrl: "https://other.test/custom/v1" }]) {
    assert.equal(personaSummaryLabel(saved, { ...settings, ...changes }), "小西 · 自定义 TTS · 跟随全局（global）");
  }
  assert.equal(personaSummaryLabel(saved, { ttsProvider: "future" }), "小西");
  assert.equal(personaSummaryLabel(saved, { ttsProvider: "mimo", ttsModel: slots.mimo.model }), "小西 · MiMo · 冰糖");
  for (const baseUrl of ["https://example.test/v1?token=fixture", "https://name:key@example.test"]) {
    raw.voice.tts_overrides.openai.baseUrl = baseUrl;
    assert.deepEqual(voiceSpecFor(raw).ttsOverrides, { mimo: slots.mimo });
  }
  raw.voice.tts_overrides.mimo.voice = "中".repeat(342);
  assert.match(validatePersonaVoice(raw).tts_overrides, /1024/);
  assert.equal(voiceSpecFor(raw).ttsOverrides, undefined);
});

test("local community profile is consistent across presentation, greeting, voice preview and the next conversation", () => {
  const record = { communityId: "pet", name: "原名", description: "作品介绍" };
  const defaults = createDefaultPersonaVoice({ name: record.name });
  const renamed = renamePersona(defaults.persona, "小爱");
  assert.equal(renamed.greeting, "嗨，我是小爱，今天想聊点什么？");
  assert.equal(renamePersona({ ...defaults.persona, greeting: "早上好" }, "小爱").greeting, "早上好");
  const persona = { ...renamed, intro: "新介绍", style: "风趣", address: "", forbidden: "", greeting: "", language: "en" };
  const voice = { speaker: DEFAULT_SPEAKER_ID, clone_speaker_id: "S_fixture", speed: 1.2, volume: 0.6 };
  const normalized = normalizePersonaVoice({ persona, voice });
  assert.equal(withAppearancePersona(record, normalized, false).name, "原名");
  const local = withAppearancePersona(record, normalized, true);
  assert.equal(local.name, "小爱"); assert.equal(local.description, "新介绍");
  const input = buildRealtimeChatStartInput(local, "board");
  assert.equal(input.greeting, ""); assert.equal(input.displayName, "小爱");
  assert.match(input.systemPrompt, /新介绍/); assert.match(input.systemPrompt, /风趣/);
  assert.match(input.systemPrompt, /Always answer in English/); assert.doesNotMatch(input.systemPrompt, /称呼：|禁止：/);
  assert.deepEqual(input.voice, voiceSpecFor(normalized));
  assert.equal(input.voice.cloneSpeakerId, "S_fixture"); assert.equal(input.voice.speed, 1.2);
  assert.equal(input.voice.volume, 0.6);
  assert.equal(normalizePersonaVoice({ persona: {...persona, intro:""} }).persona.intro, "");
});

test("saved local names replace generated placeholders on reload and after animation repairs", () => {
  const manifest = { id: "fixture", type: "custom", name: "未命名形象", description: "" };
  const defaults = createDefaultPersonaVoice(manifest);
  const saved = normalizePersonaVoice({ persona: { ...defaults.persona, display_name: "花花" } }, manifest);
  const record = withAppearancePersona(manifest, saved, true);
  assert.equal(record.name, "花花");
  assert.equal(record.personaVoice.persona.intro, "花花，一个住在你桌上的小伙伴。");
  assert.equal(record.personaVoice.persona.greeting, "嗨，我是花花，今天想聊点什么？");
  assert.equal(record.sourceName, "未命名形象");
  assert.deepEqual(withAppearancePersona(record, saved, true), record);
  assert.equal(withAppearancePersona(manifest, saved, false).name, manifest.name);
  assert.equal(withAppearancePersona({ ...manifest, type: "builtin" }, saved, true).name, manifest.name);
  const written = { ...saved.persona, intro: "我喜欢花。", greeting: "欢迎回来！" };
  const updated = renamePersona(written, "小花");
  assert.equal(updated.intro, written.intro);
  assert.equal(updated.greeting, written.greeting);
  assert.equal(renamePersona(record.personaVoice.persona, "小花").intro, "小花，一个住在你桌上的小伙伴。");
});
