import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import { legacyAudioInstallBlockedReason, componentInstallBlockedReason } from "./library-order.js";
import { inventoryTargetKey, normalizeDeviceInventory, inventoryFailure } from "./device-inventory.js";
import { COMPONENT_CONTROL_OPTIONS, componentControlOptionAllowed, componentInputEventSlots, resolveGlobalExitEvents } from "./button-config.js";
import { parseSync } from "@babel/core";
import traverseModule from "@babel/traverse";
const source = readFileSync(new URL("../ComponentCenter.jsx", import.meta.url), "utf8");
const ast = parseSync(source, { sourceType: "module", parserOpts: { plugins: ["jsx"] } });
const traverse = traverseModule.default || traverseModule;
function actual(name, context={}) {
 let declaration;
 traverse(ast,{ FunctionDeclaration(path){if(path.node.id?.name===name)declaration=path.node;} });
 assert.ok(declaration,name);
 return vm.runInNewContext(`(${source.slice(declaration.start,declaration.end)})`,context);
}
const optionalDeclarations=[
 {appRuntime:{host_context:{}}},{appRuntime:{navigation:{}}},{appRuntime:{form:{engine:"p4-form-v3"}}},
 {pcExtension:{discovery:{autoPlayOnEnter:true}}},{inputPolicy:{engine:"p4-input-v1"}},
 {appRuntime:{lifecycle:{pause_action:"pause"}}},{appRuntime:{surface:{canvas:{engine:"p4-canvas-v2"}}}},
 {mediaSurface:{viewport:{}}},{mediaSurface:{viewports:{}}},{mediaSurface:{fonts:[{cell:[32,48]}]}},
 {mediaSurface:{input:"p4-media-touch-v1"}},{mediaSurface:{images:[{frame_width:480}]}},
 {appRuntime:{game:{vertical_speed_percent:50}}},{mediaSurface:{game_view:{}}},{mediaSurface:{scene_view:{}}},
 {mediaSurface:{data_view:{}}},{mediaSurface:{engine:"p4-app-surface-v1",graphics:"p4-app-graphics-v1"}},
 {mediaSurface:{bindings:{}}},{appRuntime:{scene:{engine:"p4-side-scene-v1"}}},
 {mediaSurface:{typography:{},interaction:{}}},{appRuntime:{persist:{},host:{}}},
 {instrumentSource:"wood"},{defaultBindings:[{action:"media.lyrics"}]},{pcExtension:{}},{mediaSource:"audio.player"},{dataSource:"generic"},
 {runtimeEngine:"p4-bounded-runtime-v4",sceneEngine:"p4-scene-v1",gamePreset:"legacy"},
];
test("optional declarations do not block the actual install handler",async()=>{
 for(const declaration of optionalDeclarations.filter(item=>item.mediaSource!=="audio.player")){
  const f=syncFixture();
  await f.run({id:"synthetic-component",...declaration});
  assert.equal(f.installs(),1);
  assert.equal(f.events.length,0);
 }
});
function syncFixture(overrides={}) {
 const events=[],syncInFlight={current:false};let installs=0;
 const ctx={
  syncInFlight, setReviewingInstall:()=>{},inventoryTargetKey:()=> "test", wifi:null, transferInFlight:{current:false}, usb:{connected:true,capabilities:{touchInput:{ready:false}}},
  bindingConflictForComponent:()=>"",localInstallBlockedReason:actual("localInstallBlockedReason",{legacyAudioInstallBlockedReason}),componentInstallBlockedReason,
  liveInventoryTarget:{transport:"usb",boardDeviceId:"synthetic-board"},
  push:e=>events.push(e),devicePackageState:()=>({key:"current"}),setDowngradeComponent:()=>events.push({downgrade:true}),
  deviceInventory:{freshness:"live",supportsMultiple:true,maxInstalled:33,items:[]},installedIds:new Set(),
  installSelectedComponent:async()=>{installs++;},invoke:()=>{throw Error("unexpected touch query");},...overrides,
 };
 ctx.deviceInventory.scope ??= "test";
 return {events,syncInFlight,run:actual("syncSelectedComponent",ctx),installs:()=>installs};
}
test("a downgrade confirmation is tied to target, session, package and freshly read version",async()=>{
 const component={id:"synthetic-component",version:"1.0.0"};
 const target={transport:"usb",boardDeviceId:"A",connectionId:1};
 const key=inventoryTargetKey;
 const inventory={scope:key(target),freshness:"live",items:[{id:component.id,version:"2.0.0"}]};
 const targetRef={current:target};
 let approval,readback=inventory;
 const f=syncFixture({liveInventoryTarget:target,inventoryTargetKey:key,targetRef,
   deviceInventory:inventory,devicePackageState:()=>({key:"newer"}),
   setDowngradeComponent:value=>approval=value,invalidateSessionDeviceInventory:()=>{},
   refreshDeviceInventory:async()=>readback});
 await f.run(component);assert.equal(f.installs(),0);assert.equal(approval.version,"2.0.0");
 targetRef.current={...target,boardDeviceId:"B"};
 await f.run(component,approval);assert.equal(f.installs(),0);
 targetRef.current={...target,connectionId:2};
 await f.run(component,approval);assert.equal(f.installs(),0);
 targetRef.current=target;
 readback={...inventory,items:[{id:component.id,version:"3.0.0"}]};
 await f.run(component,approval);assert.equal(f.installs(),0);
 readback=inventory;
 await f.run({...component},approval);assert.equal(f.installs(),0);
 await f.run(component,approval);assert.equal(f.installs(),1);
});
test("a delayed retry re-reads the original device before audio preflight or writes",async()=>{
 const phases=[],errors=[],commands=[];
 const target={transport:"usb",boardDeviceId:"A"};
 const run=actual("performOtaInstall",{
   transferInFlight:{current:false},installEpoch:{current:1},setOtaProgress:()=>{},setOtaPhase:p=>phases.push(p),
   readConfiguredComponentSshHost:()=>"",targetRef:{current:target},inventoryTargetKey:t=>t.boardDeviceId,
   invalidateSessionDeviceInventory:()=>{},refreshDeviceInventory:async()=>({scope:"A",freshness:"live",items:[{id:"x",version:"3"}]}),
   invoke:async command=>commands.push(command),componentTransferError:String,componentCommitOutcomeUnknown:()=>false,
   USB_HANDSHAKE_PENDING_ERROR:"no-id",setOtaError:e=>errors.push(e),push:()=>{}
 });
 await run("x","/fixture",{epoch:1,retry:true,target,component:{id:"x"},reviewed:{scope:"A",freshness:"live",version:"2"}});
 assert.deepEqual(commands,[]);assert.deepEqual(phases,["installing","error"]);assert.match(errors[0],/版本已变化/);
});
test("malformed inventory and USB timeout cannot impersonate a legacy device",()=>{
 const normalize=normalizeDeviceInventory;
 assert.throws(()=>normalize({freshness:"live"}),/有效/);
 assert.throws(()=>normalize({freshness:"live",items:[{id:"a"},{id:"a"}]}),/重复/);
 assert.equal(normalize({}).freshness,"error");
 const failure=inventoryFailure;
 assert.equal(failure("widgetInventory timed out",{transport:"usb"}).freshness,"error");
 assert.equal(failure("未声明组件清单能力",{transport:"usb"}).freshness,"unsupported");
});
test("failed or stale inventory never writes; unknown versions and legacy boards require explicit review",async()=>{
 const component={id:"test"};
 for(const freshness of ["error","stale","unsupported","live"]){
   const f=syncFixture({deviceInventory:{freshness,items:[{id:"test",version:""}]},devicePackageState:()=>({key:"unknown"})});
   await f.run(component);assert.equal(f.installs(),0);
   assert.equal(Boolean(f.events[0].downgrade),["unsupported","live"].includes(freshness));
 }
 const declared=syncFixture({usb:{connected:true,capabilities:{widgetInventory:true}},deviceInventory:{freshness:"unsupported",items:[]}});
 await declared.run(component);assert.equal(declared.installs(),0);assert.equal(declared.events[0].tone,"warning");
});
test("actual install entry reaches one native install despite absent readiness, with no touch query",async()=>{
 const f=syncFixture();await f.run({id:"synthetic-component",scene:{engine:"p4-touch-slice-v1"}});assert.equal(f.installs(),1);assert.equal(f.events.length,0);assert.equal(f.syncInFlight.current,false);
});
test("actual install entry preserves local package validation",async()=>{
 const f=syncFixture();await f.run({id:"synthetic-component",valid:false,validationErrors:["invalid schema"]});assert.equal(f.installs(),0);assert.match(f.events[0].message,/invalid schema/);
});
test("actual install entry preserves connection boundary",async()=>{
 const f=syncFixture({liveInventoryTarget:null});await f.run({id:"synthetic-component"});assert.equal(f.installs(),0);assert.match(f.events[0].title,/尚未连接/);
});
test("actual install entry preserves capacity boundary",async()=>{
 const f=syncFixture({deviceInventory:{freshness:"live",supportsMultiple:true,maxInstalled:1,items:[{}]}});await f.run({id:"synthetic-component"});assert.equal(f.installs(),0);assert.match(f.events[0].title,/已满/);
});
test("actual install entry preserves pending-transfer boundary",async()=>{
 for(const pending of [{syncInFlight:{current:true}},{transferInFlight:{current:true}}]){
  const f=syncFixture(pending);await f.run({id:"synthetic-component"});assert.equal(f.installs(),0);
 }
});
test("actual install failure is reported once without automatic retry",async()=>{
 let calls=0;const f=syncFixture({installSelectedComponent:async()=>{calls++;throw Error("synthetic transport unknown");}});await f.run({id:"synthetic-component"});assert.equal(calls,1);assert.equal(f.syncInFlight.current,false);assert.match(f.events[0].message,/transport unknown/);
});
function conflict(bindings,exitEvents=[]){return actual("bindingConflictForComponent",{
 readsGlobalButtons:true,
 liveInventoryTarget:{transport:"usb",boardDeviceId:"synthetic-board"},
 inventoryTargetKey:target=>`usb:${target.boardDeviceId}`,
 globalExitBinding:{scope:"usb:synthetic-board",status:"ready"},globalExitEvents:exitEvents,
 resolveComponentBindings:()=>bindings,componentInputEventSlots,
})({});}
test("actual screen binding is not refused due to readiness",()=>{assert.equal(conflict([{label:"action",event:"screen.tap",controlLabel:"touch"}]),"");});
test("actual global exit and duplicate binding conflicts are retained",()=>{
 const b={label:"action",event:"screen.tap",controlLabel:"touch"};assert.match(conflict([b],["screen.tap"]),/全局退出/);assert.match(conflict([b,{...b,label:"other"}]),/都绑定/);
});
test("pet-home chat shortcuts leave legal component controls available, including lyrics", () => {
  const chatEvents = ["button.sw1.short_press", "button.sw1.long_press", "button.sw2.short_press", "joystick.up"];
  const back = "button.encoder.long_press";
  const bindings = [...chatEvents.map(event => ({event, action: "realtime_chat"})), {event: back, action: "page_back"}];
  const globalExitEvents = resolveGlobalExitEvents({config: {bindings}});
  assert.deepEqual(globalExitEvents, [back]);
  const options = actual("controlOptionsForBinding", {
    COMPONENT_CONTROL_OPTIONS, componentControlOptionAllowed, componentInputEventSlots, globalExitEvents,
    resolveControlOption: binding => binding,
    resolveComponentBindings: () => [{action: "other", event: "knob.rotate_cw"}],
  });
  const available = options({action: "instrument.strike", event: "button.sw1.short_press"}, {});
  const lyrics = options({action: "media.lyrics", event: "button.sw1.long_press"}, {mediaSource: "audio.player"});
  for (const event of chatEvents) {
    const choices = event === "button.sw1.long_press" ? lyrics : available;
    assert.equal(choices.find(option => option.event === event)?.disabled, false, event);
    assert.equal(conflict([{event, label: "action"}], globalExitEvents), "");
  }
  assert.ok(!available.some(option => option.event === "button.sw1.long_press"));
  assert.ok(!lyrics.some(option => option.event === "button.sw2.long_press" || option.event.endsWith(".hold")));
  assert.equal(available.find(option => option.event === back)?.disabled, true);
  assert.equal(available.find(option => option.event === "knob.rotate_cw / knob.rotate_ccw")?.disabled, true);
  assert.match(source, /reservedEvents=\{globalExitEvents\}/);
});
test("no implicit touch-refresh hook or forced query remains in component installation UI",()=>{
 assert.equal(source.includes("touchRefresh: true"),false);assert.equal(source.includes("previewTouchCheck"),false);assert.equal(source.includes("deviceTouchReady"),false);
});
test("ComponentCenter has no unresolved references across function scopes",()=>{
 const globals=new Set([...Object.getOwnPropertyNames(globalThis),"window","document","navigator","localStorage"]);const unknown=new Set();
 traverse(ast,{ReferencedIdentifier(path){if(!path.scope.hasBinding(path.node.name)&&!globals.has(path.node.name))unknown.add(path.node.name);}});assert.deepEqual([...unknown],[]);
});
test("the app isolates ComponentCenter itself, including modal prop evaluation",()=>{
 const app=readFileSync(new URL("../App.jsx",import.meta.url),"utf8");assert.match(app,/<ComponentCenterBoundary>\s*<ComponentCenter\b[^>]*\/>\s*<\/ComponentCenterBoundary>/);
});

test("online Wi-Fi install checks the bound capability report for the selected target", async () => {
  const identity = {boardDeviceId:"p4-0123456789ab",bootId:"0123456789abcdef",association:7};
  const capabilities = {widgetWasm:"hachi-wasm-v1",widgetWasmCanvas:"640x480-v1",widgetWasmAudio:"hachi-audio-v2"};
  const component = {id:"game",syncRequirements:{usbCapabilities:capabilities}};
  const wifi = {...identity,panelControl:true,wifiConnected:true,controlTrusted:true,componentDelivery:true,
    componentBundle:true,componentTarget:{...identity,capabilities}};
  const target = {transport:"wifi",...identity};
  const run = async (radio,selected) => {
    const f=syncFixture({wifi:radio,usb:{connected:false},liveInventoryTarget:selected});
    await f.run(component);
    return [f.installs(),f.events[0]?.message];
  };
  assert.deepEqual(await run(wifi,target),[1,undefined]);
  for(const [radio,selected,reason] of [
    [{...wifi,wifiConnected:false},target,/未在线/],
    [{...wifi,controlTrusted:false},target,/授权/],
    [{...wifi,componentBundle:false},target,/分段/],
    [wifi,{...target,association:8},/当前设备/],
    [wifi,{...target,bootId:"0000000000000001"},/当前设备/],
    [wifi,{...target,boardDeviceId:"p4-abcdef123456"},/当前设备/],
    [{...wifi,componentTarget:{...identity,capabilities:{...capabilities,widgetWasmAudio:null}}},target,/widgetWasmAudio/],
    [null,{transport:"ssh"},/SSH/],
  ]) {
    const [count,message]=await run(radio,selected);
    assert.equal(count,0);
    assert.match(message,reason);
  }
});

test("inventory timeout keeps state unknown and points to the non-destructive refresh", () => {
  const result = inventoryFailure("device response timed out for widget/list", {transport:"usb"});
  assert.equal(result.freshness, "error");
  assert.match(result.warnings[0], /清单超时.*刷新组件库/);
  assert.doesNotMatch(result.warnings[0], /widget\/list/);
  assert.match(inventoryFailure("设备拒绝", {transport:"usb"}).warnings[0], /设备拒绝/);
});
