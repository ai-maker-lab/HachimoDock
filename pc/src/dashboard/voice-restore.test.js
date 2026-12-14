import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { setImmediate as settle } from "node:timers/promises";
import { createVoiceSignalQueue, waitForVoiceBridge } from "./voice-restore.js";

// Exercise the actual dashboard callbacks, including their AbortController,
// USB/Wi-Fi routing, manual override and result publication. Stub IPC only.
const source = readFileSync(new URL("../DeviceDashboard.jsx", import.meta.url), "utf8");
const rearm = source.indexOf("const rearmDeviceVoice =");
const callbacks =
  source.slice(source.indexOf("const audioSignalQueueRef ="), source.indexOf("  const {\n    usb,", source.indexOf("const audioSignalQueueRef ="))) +
  source.slice(source.lastIndexOf("  useEffect(() => {",rearm),source.indexOf("// This controller stays mounted",rearm)) +
  "\n({toggleAudioBridge,resumeDeviceVoiceAfterCredentialAccess})";

function fixture({wifi=false,check,asr,send,sleep=async()=>{}}={}) {
  const events=[], commands=[], delays=[];
  let attempts=0, reads=0, cleanup, effect;
  const voiceTargetKeyRef={ current:"board:boot:agent" };
  const transmit = async action => {
    commands.push(action);
    return send ? send(action) : {ok:true,usbSent:true};
  };
  const controls=runInNewContext(callbacks,{
    AbortController, createVoiceSignalQueue,
    useRef:current=>({current}), useCallback:fn=>fn, useEffect:fn=>{effect=fn;cleanup=fn();},
    runtimeVoiceEnabled:true, activeVoiceTriggerId:"sw1.hold", p4VoiceRuntime:true,
    usb:{connected:!wifi,boardDeviceId:"board",connectionId:"1"}, usbIsBle:false, isP4Runtime:!wifi,
    voiceOnWifi:wifi, wifiVoiceTarget:wifi?{boardDeviceId:"board"}:null,
    p4TargetBoardDeviceId:"board",buttonConfigHydratedFor:"board",
    voiceTarget:{key:voiceTargetKeyRef.current,kind:wifi?"wifi":"p4"},voiceTargetKeyRef,
    ensureBridgeRuntime:async options=>{attempts++;return check?check(attempts,options):{running:true};},
    waitForVoiceBridge:(probe,current,signal)=>waitForVoiceBridge(probe,current,signal,async(ms,sig)=>{
      delays.push(ms);await sleep(ms,sig);
    }),
    invoke:async(name,args)=>{
      if(name==="audio_bridge_signal")return transmit(args.action);
      assert.equal(name,"ensure_device_voice_runtime");reads++;
      return asr?asr(args):{running:true};
    },
    wifiDeviceControl:(_invoke,_target,name)=>transmit(name),
    voiceDispatch:event=>events.push(event),
  });
  return { ...controls,events,commands,delays,voiceTargetKeyRef,cleanup,effect,
    get checks(){return attempts;},get reads(){return reads;} };
}

for(const wifi of [false,true]) {
  test((wifi?"Wi-Fi":"USB")+" retries only Bridge readiness then sends one microphone start",async()=>{
    const f=fixture({wifi,check:(n,options)=>{
      assert.equal(options.fresh,true);
      if(n===1)throw Error("busy");
      return {running:n>2};
    }});
    await settle();
    assert.deepEqual(f.delays,[500,1500]);
    assert.equal(f.reads,1);
    assert.deepEqual(f.commands,[wifi?"enableMicrophone":"start"]);
    assert.equal(f.events.length,1);
    assert.equal(f.events[0].enabled,true);
    f.cleanup();
    f.effect();
    await settle();
    assert.equal(f.commands.length,1);
  });
}

test("a persistent Bridge error remains visible after a bounded retry window",async()=>{
  const f=fixture({check:async()=>{throw Error("port still busy");}});
  await settle();
  assert.equal(f.checks,5);
  assert.deepEqual(f.delays,[500,1500,3000,5000]);
  assert.equal(f.reads,0);
  assert.deepEqual(f.commands,[]);
  assert.equal(f.events.length,1);
  assert.match(f.events[0].message,/port still busy/);
});

test("neither ASR refusal, credential deferral nor a lost device reply retries device I/O",async()=>{
  for (const step of ["credentials","deferred","device"]){
    const f=fixture({asr:args=>{
      assert.equal(args.input.interactive,false);
      if(step==="credentials")throw Error("permission");
      return step==="deferred"?{deferred:true}:{running:true};
    },send:async()=>{throw Error("lost device reply");}});
    await settle();
    assert.equal(f.checks,1);
    assert.equal(f.reads,1);
    assert.equal(f.events.length,1);
    assert.equal(f.events[0].enabled,false);
    assert.deepEqual(f.commands,step==="device"?["start"]:[]);
    if(step==="deferred")assert.equal(f.events[0].deferred,true);
  }
});

test("a target change, disconnect or manual stop cancels pending retries, including after credentials change",async()=>{
  for(const reason of ["agent","disconnect","stop"]){
    let release;
    const f=fixture({check:()=>({running:false}),sleep:()=>new Promise(resolve=>{release=resolve;})});
    await settle();
    if(reason==="agent")f.voiceTargetKeyRef.current="board:boot:other";
    if(reason==="disconnect")f.cleanup();
    if(reason==="stop"){
      await f.toggleAudioBridge("stop");
      await f.resumeDeviceVoiceAfterCredentialAccess();
      f.effect();
    }
    release();
    await settle();
    assert.equal(f.checks,1);
    assert.equal(f.reads,0);
    assert.deepEqual(f.commands,reason==="stop"?["stop"]:[]);
    assert.equal(f.events.filter(e=>e.enabled||e.ok===false).length,0);
  }
});

test("aborting the actual retry timer immediately cancels a sleeping recovery",async()=>{
  const controller=new AbortController();
  let checks=0;
  const pending=waitForVoiceBridge(async()=>{checks++;throw Error("starting");},()=>true,controller.signal);
  await settle();
  controller.abort();
  await pending;
  assert.equal(checks,1);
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
