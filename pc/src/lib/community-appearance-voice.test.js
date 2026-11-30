import assert from "node:assert/strict";
import test from "node:test";
import { importVoice, shareVoice } from "./community-appearance-voice.js";
import { DEFAULT_SPEAKER_ID, DOUBAO_SPEAKERS, normalizePersonaVoice, scopedPersonaVoice, personaTtsService } from "./persona-voice.js";

const doubao = {ttsConfigured:true, ttsProvider:"volcengine"};
const mimo = {ttsConfigured:true,ttsProvider:"mimo",ttsModel:"mimo-v2.5-tts",ttsVoice:"茉莉"};
test("private or unrecognised voices follow the recipient without exposing identifiers or endpoints",()=>{
  for (const voice of [{speaker:DEFAULT_SPEAKER_ID,clone_speaker_id:"private-test"}, {speaker:"unknown"}, {speaker:DEFAULT_SPEAKER_ID,follow_local:true}]) {
    const shared = shareVoice(voice,doubao);
    assert.deepEqual(shared,{mode:"local",speed:1});
    const imported = normalizePersonaVoice({voice:importVoice(shared,mimo)}).voice;
    assert.equal(imported.follow_local,true);
    for (const ttsVoice of ["茉莉","白桦"]) {
      const route = personaTtsService({...mimo,ttsVoice});
      assert.equal(scopedPersonaVoice(imported,route)||route.globalVoice,ttsVoice);
    }
  }
  const custom = shareVoice({tts_overrides:{openai:{model:"internal",baseUrl:"http://host.local",voice:"private"}}},{ttsProvider:"openai"});
  assert.equal(custom.mode,"local");
});
test("public voice transfers only when recipient uses a compatible model; persona can install before speech setup",()=>{
  const choice=DOUBAO_SPEAKERS.at(-1).id;
  const shared=shareVoice({speaker:choice,speed:1.1},doubao);
  assert.equal(importVoice(shared,doubao).speaker,choice);
  assert.equal(importVoice(shared,mimo).follow_local,true);
  assert.equal(importVoice(shared,null).follow_local,true);
  const voice=shareVoice({},mimo);
  assert.equal(importVoice(voice,mimo).tts_overrides.mimo.voice,"茉莉");
  assert.equal(importVoice(voice,{...mimo,ttsModel:"another"}).follow_local,true);
});

test("the follow-local marker also clears stale cloned or model-specific settings on disk",()=>{
  const document=normalizePersonaVoice({voice:{follow_local:true,speaker:"legacy",clone_speaker_id:"old",tts_overrides:{mimo:{model:"mimo-v2.5-tts",voice:"Milo"}}}});
  assert.equal(document.voice.speaker,DEFAULT_SPEAKER_ID);
  assert.equal(document.voice.clone_speaker_id,"");
  assert.equal(document.voice.tts_overrides,undefined);
});
