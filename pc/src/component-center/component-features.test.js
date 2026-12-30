import test from 'node:test';
import assert from 'node:assert/strict';
import {builtinFeatureManifest} from './feature-manifest.js';
import {componentFeatures,featureView,featureTarget,requiresDetailPermission,revokePythonForRemoval} from './component-features.js';
import cases from '../../skills/petui/contracts/feature-compatibility-cases.json' with {type:'json'};

for (const sample of cases) test('builtin/desktop/public feature contract: '+sample.case,()=>{
  const profile=builtinFeatureManifest('test',sample.runtime,sample.app,false);
  assert.deepEqual(profile.features.map(r=>r.id),sample.ids);
  for (const target of sample.targets) {
    const view=featureView(profile,target.diagnostic);
    assert.deepEqual(view.rows.find(r=>r.id===target.feature).paths,target.paths);
  }
});

test('different-board and stale-boot network status do not follow USB selection',()=>{
  const usb={connected:true,boardDeviceId:'a',bootId:'one',capabilities:{}};
  const wifi={controlTrusted:true,wifiConnected:true,boardDeviceId:'b',bootId:'one'};
  assert.equal(featureTarget(usb,wifi).boardDeviceId, "a");
  assert.equal(featureTarget({connected:false, boardDeviceId:"a"},wifi).boardDeviceId, "b");
  assert.equal(featureTarget(usb,wifi).wifiConnected,undefined);
  assert.equal(featureTarget(usb,{...wifi,boardDeviceId:'a',bootId:'two'}).wifiConnected,undefined);
  assert.equal(featureTarget(usb,{...wifi,boardDeviceId:'a'}).wifiConnected,true);
  assert.equal(featureTarget(null,{...wifi,controlTrusted:false}),null);
});

test('filters expose multiple producers and remove unsupported paths for Pico',()=>{
  const stock=cases.find(c=>c.case==='stock'), manifest=builtinFeatureManifest('stock',stock.runtime);
  assert.deepEqual(featureView(manifest).modes,['network','pc']);
  const d=stock.targets.find(t=>t.diagnostic.capabilities.firmwareUpdate.hardwareBoardModel==='pico').diagnostic;
  assert.deepEqual(featureView(manifest,d).modes,['pc']);
  assert.deepEqual(featureView(null,d).modes,['unknown']);
});

test("optional narration leaves the device operation independent of PC speech", () => {
  const manifest = builtinFeatureManifest("reader", {engine:"p4",local:{engine:"reader"}}, {autoRead:true});
  const view = featureView(manifest);
  assert.deepEqual(view.modes, ["offline"]);
  assert.match(view.summary, /可选朗读/);
  assert.match(view.rows.find(row => row.id === "optional-narration").label, /TTS/);
});

test("permission guidance uses the same detail controls as Python and PC Fetch", () => {
  for (const kind of ["none", "text-file", "https-json"]) {
    const component = {pcApplication:{content:[{sources:{feed:{kind:"python",input:{kind}}}}]}};
    assert.equal(requiresDetailPermission(component), true);
    assert.equal(requiresDetailPermission({...component, isDeviceOnly:true}), false);
    assert.equal(requiresDetailPermission({...component, valid:false}), false);
  }
  assert.equal(requiresDetailPermission({pcApplication:{engine:"pc-fetch-v1"}}), true);
  for (const component of [
    {pcApplication:{autoRead:true}},
    {dataSource:"wifi.feed"},
    {dataSource:"stocks.watchlist"},
    {pcApplication:{content:[{sources:{activity:{kind:"desktop.activity"}}}]}},
    {featureManifest:{features:[{id:"mic-level",grant:"实体按键授权"}]}},
    {desktopInput:1},
  ]) {
    assert.equal(requiresDetailPermission(component), false);
  }
});

test("desktop input preserves the local feature list and checks USB and paired Wi-Fi independently", () => {
  const featureManifest = {schemaVersion:1,runtime:"p4",features:[{id:"base",label:"本地",paths:["device"]}]};
  const item = {featureManifest,desktopInput:1};
  const capabilities = {widgetRuntime:"p4",widgetDesktopInput:"hachi-input-v1"};
  const view = componentFeatures(item,{capabilities,wifiConnected:true});
  assert.deepEqual(view.modes,["offline","pc"]);
  assert.deepEqual(view.rows[1].paths,{"pc-usb":"pc-required","paired-pc-wifi":"pc-required"});
  assert.equal(view.rows[1].label,"按键跟随");
  const label = (desktopInput,desktopKeys) => componentFeatures({...item,desktopInput,desktopKeys},{capabilities}).rows[1].label;
  assert.equal(label(1,true),"按键跟随");
  assert.equal(label(2,false),"发送文字");
  assert.equal(label(3,"true"),"按键跟随与发送文字");
  for (const flags of [2,3]) assert.equal(label(flags,true),"窗口键位联动与发送文字");
  assert.equal(componentFeatures({...item,desktopInput:2},{capabilities,wifiConnected:false}).rows[1].paths["paired-pc-wifi"],"offline");
  assert.equal(componentFeatures(item,{capabilities:{...capabilities,firmwareUpdate:{boardModel:"pico"}}}).rows[1].paths["paired-pc-wifi"],"unsupported");
  assert.equal(componentFeatures({...item,isDeviceOnly:true}).rows.length,0);
  assert.equal(componentFeatures({...item,desktopInput:0}).rows.length,1);
  assert.equal(featureManifest.features.length,1);
});

test("library removal verifies Python revocation against the selected local revision", async () => {
  const local = {id:"demo",versionHash:"rev",isLocal:true,
    pcApplication:{content:[{sources:{feed:{kind:"python"}}}]}};
  const calls = [];
  const invoke = async (...args) => { calls.push(args); return {enabled:false}; };
  for (const invalid of [{isLocal:false},{versionHash:""},{pcApplication:null}]) {
    await assert.rejects(revokePythonForRemoval(invoke,{...local,...invalid}), /无法核对/);
  }
  await revokePythonForRemoval(invoke,local);
  assert.deepEqual(calls,[["component_python_request",{componentId:"demo",versionHash:"rev",operation:"disable"}]]);
  await assert.rejects(revokePythonForRemoval(async()=>({enabled:true}),local),/未确认撤销/);
  await assert.rejects(revokePythonForRemoval(async()=>{throw new Error("更新");},local),/更新/);
});
