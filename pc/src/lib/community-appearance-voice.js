import { DEFAULT_SPEAKER_ID, DOUBAO_SPEAKERS, personaTtsService, scopedPersonaVoice } from "./persona-voice.js";
import { hasMimoVoiceDescription, isMimoVoiceDesignModel, mimoVoicePresets } from "./mimo-tts-voices.js";

const publicSpeaker = id => DOUBAO_SPEAKERS.some(row => row.id === id);
const publicMimo = (model, voice) => isMimoVoiceDesignModel(model)
  ? hasMimoVoiceDescription(voice) : mimoVoicePresets(model).includes(voice);

export function shareVoice(voice = {}, settings) {
  const local = { mode: "local", speed: voice.speed || 1 };
  const service = personaTtsService(settings);
  if (!service || voice.follow_local || voice.clone_speaker_id) return local;
  if (service.provider === "volcengine" && publicSpeaker(voice.speaker)) {
    return { ...local, mode: "volcengine", model: "seed-tts-2.0", voice: voice.speaker };
  }
  if (service.provider === "mimo" && service.scope) {
    const choice = scopedPersonaVoice(voice, service) || service.globalVoice;
    if (publicMimo(service.scope.model, choice)) return { ...local, mode: "mimo", model: service.scope.model, voice: choice };
  }
  return local;
}

export function importVoice(shared, settings) {
  const voice = { speaker: DEFAULT_SPEAKER_ID, speed: shared.speed, follow_local: true };
  const service = personaTtsService(settings);
  if (settings?.ttsConfigured && shared.mode === service?.provider) {
    if (shared.mode === "volcengine" && shared.model === "seed-tts-2.0" && publicSpeaker(shared.voice)) {
      return { ...voice, speaker: shared.voice, follow_local: false };
    }
    if (shared.mode === "mimo" && shared.model === service.scope?.model && publicMimo(shared.model, shared.voice)) {
      return { ...voice, follow_local: false, tts_overrides: { mimo: { model: shared.model, voice: shared.voice } } };
    }
  }
  return voice;
}
