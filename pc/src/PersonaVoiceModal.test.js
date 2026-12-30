/**
 * [Input] PersonaVoiceModal source and shared stylesheet.
 * [Output] Static coverage for the 人设与声音 modal: persona fields with templates, provider-scoped
 *          voice picker with cloned-speaker override, validation, required (post-creation) mode,
 *          factory reset for the built-in Terrier, and the preview gate.
 * [Pos] test node in ref/src
 * [Sync] If this file changes, update `ref/src/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const srcDir = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(srcDir, "PersonaVoiceModal.jsx"), "utf8");
const css = readFileSync(join(srcDir, "styles.css"), "utf8");

test("a committed global volume can be reverted after the separate persona write fails", async () => {
  const body = source.split("const handleSave = useCallback(async () => {")[1].split("\n  }, [appearance?.id,")[0];
  const save = new Function("ctx", "with(ctx){return (async()=>{" + body + "})()}");
  const writes = [];
  const ctx = {
    saving: false, volumeReady: true, appearance: {id:"test"}, form: {voice:{volume:0.8}},
    savedForm:{voice:{volume:0.5}}, setSavedForm(fn){ ctx.savedForm = fn(ctx.savedForm); },
    validatePersonaVoice: () => ({}), setSaving(){}, cancelPreview(){}, setPreviewing(){},
    setSaveError(message){ ctx.error = message; }, setSavedOnce(){}, onSaved(){}, console: {error(){}},
    async invoke(command, {volume}) {
      assert.equal(command, "save_realtime_voice_volume");
      writes.push(volume);
      return volume;
    },
    async savePersonaVoice(){ throw Error("fixture"); },
  };
  await save(ctx);
  assert.match(ctx.error, /全局音量已保存/);
  assert.equal(ctx.savedForm.voice.volume, 0.8);
  ctx.form = {voice:{volume:0.5}};
  ctx.savePersonaVoice = async () => ({});
  await save(ctx);
  assert.equal(ctx.error, "");
  assert.deepEqual(writes, [0.8, 0.5]);
  assert.equal(ctx.savedForm.voice.volume, 0.5);
});

test("modal edits persona fields and applies templates", () => {
  for (const key of ["display_name", "intro", "style", "address", "language", "forbidden", "greeting"]) {
    assert.match(source, new RegExp(`updatePersona\\("${key}"`), `expected persona field ${key}`);
  }
  assert.match(source, /PERSONA_TEMPLATES\.map/);
  assert.match(source, /applyTemplate\(template\)/);
});

test("Doubao retains the catalog, clone, speed and shared volume controls", () => {
  assert.match(source, /service\?\.provider === "volcengine"/);
  assert.match(source, /DOUBAO_SPEAKERS/);
  assert.match(source, /updateVoice\("clone_speaker_id"/);
  assert.match(source, /updateVoice\("speed"/);
  assert.match(source, /updateVoice\("volume"/);
});

test("required mode blocks closing until saved and validation gates the save", () => {
  assert.match(source, /const canDismiss = !required \|\| savedOnce/);
  assert.match(source, /validatePersonaVoice\(form\)/);
  assert.match(source, /savePersonaVoice\(appearance\.id, form\)/);
  assert.match(source, /保存并继续/);
});

test("built-in Terrier can restore its factory persona and preview stays gated on the voice runtime", () => {
  assert.match(source, /BUILTIN_TERRIER_PERSONA_VOICE/);
  assert.match(source, /恢复出厂人设/);
  assert.match(source, /disabled=\{!previewAvailable \|\| previewing \|\| saving \|\| !volumeReady\}/);
});

test("stylesheet defines the modal grid and the card persona line", () => {
  assert.match(css, /\.persona-voice-modal__grid\s*\{/);
  assert.match(css, /\.appearance-card__persona--missing\s*\{/);
});
