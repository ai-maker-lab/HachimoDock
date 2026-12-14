import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";
import * as queue from "../lib/follow-queue.js";

const text = readFileSync(new URL("./DeviceContext.jsx", import.meta.url), "utf8");
function section(from, to) {
  const a = text.indexOf(from), b = text.indexOf(to, a);
  assert.ok(a >= 0 && b > a);
  return text.slice(a, b);
}
const callbacks = section("function bridgeEnabledAgents", "export function DeviceContextProvider")
  + section("const readBridgeSelection =", "const refreshAgents =")
  + section("const changeSources =", "const lastNavigation =");
const wifi = { boardDeviceId: "p4-a", bootId: "0123456789abcdef" };
const usb = { ...wifi, connected: true, connectionId: "17" };
const old = { selectedAgentId:"codex", enabledAgents:["codex", "claude-code"] };
const committed = { ...old, selectedAgentId:"claude-code" };
const pending = { ...old, pendingFollow:{ agent:"claude-code" } };
const noop = () => {};

function fixture(link, native, overrides={}) {
  const calls = [];
  const warnings = [];
  const sourceRoute = { current:{ dismissedBySource:{}, usb:link === usb ? usb : {connected:false},
    wifi:link === wifi ? wifi : null, realtimeActive:false } };
  const currentSources = { current:{ activeAgentId:old.selectedAgentId, enabledAgents:new Set(old.enabledAgents) } };
  const change = runInNewContext('"use strict";\n' + callbacks + '\nchangeSources', {
    ...queue, currentSources, confirmAppearance:noop, readActiveAppearanceId:()=>true,
    profileWrites:{ current:Promise.resolve() }, useCallback:fn=>fn,
    sourceRoute, pushToast:row=>warnings.push(row),
    setPendingFollow:noop, setActiveAgentId:noop, setEnabledAgents:noop, saveEnabledAgents:noop,
    fetchAgentBusStatus:async()=>({ok:true}), fetchAgentSessions:async()=>null,
    ...overrides, invoke:async (name, params)=>{
      calls.push({name, params});
      if (name === "get_or_create_desktop_device_id") return "desktop-A";
      return native?.(name, params, calls) ?? old;
    },
  });
  return { calls, currentSources, change, sourceRoute, warnings };
}

test("connected USB and Wi-Fi switches commit queue and device together without a second save", async () => {
  for (const link of [usb, wifi]) {
    const f = fixture(link, name => name === "dispatch_remote_cli_binding"
      ? {ok:true, usbSent:true, targetSource:"claude-code", profileSaved:true} : old);
    await f.change("select", "claude-code");
    assert.equal(f.currentSources.current.activeAgentId, "claude-code");
    assert.equal(f.calls.some(row=>row.name === "save_agent_selection"), false);
    const {name, params} = f.calls.at(-1);
    assert.equal(name, link === usb ? "dispatch_remote_cli_binding" : "lan_follow_agent");
    const body = params.input ?? params;
    assert.deepEqual([...body.enabledAgents], old.enabledAgents);
    assert.equal(body.expectedBootId ?? body.bootId, wifi.bootId);
    if (link === usb) assert.equal(body.expectedConnectionId, usb.connectionId);
  }
});

test("lost reply recovers committed queue before a queued selection can start", async () => {
  const f = fixture(wifi, name => {
    if (name === "lan_follow_agent") throw new Error("receipt lost");
    if (name === "load_bridge_profile") return committed;
  });
  await Promise.all([f.change("select", "claude-code"), f.change("select", "claude-code")]);
  assert.deepEqual(f.calls.map(x=>x.name), ["lan_follow_agent", "load_bridge_profile"]);
  assert.equal(f.currentSources.current.activeAgentId, "claude-code");
});

test("unresolved switch blocks joystick replay and allows explicit return to last saved target", async () => {
  const f = fixture(usb, (name, params, calls) => {
    if (name === "dispatch_remote_cli_binding") {
      const targetSource = params.input.targetSource;
      return {ok:true, usbSent:true, targetSource, profileSaved:targetSource === "codex"};
    }
    return calls.length > 2 ? pending : old;
  });
  await assert.rejects(f.change("select", "claude-code"), /待核对/);
  assert.equal(f.currentSources.current.activeAgentId, "codex");
  assert.equal(f.currentSources.current.pendingFollow.agent, "claude-code");
  const before = f.calls.length;
  await f.change("select", "", {origin:"codex", transport:"usb", connection:usb.connectionId,
    board:usb.boardDeviceId, boot:usb.bootId, direction:1});
  assert.equal(f.calls.length, before);
  await f.change("select", "codex");
  assert.equal(f.calls.at(-1).params.input.targetSource, "codex");
  assert.ok(!f.currentSources.current.pendingFollow);
});

test("a partial or reordered profile is not proof of a recovered switch", async () => {
  const f = fixture(wifi, name => {
    if (name === "lan_follow_agent") throw new Error("lost");
    return {...committed, enabledAgents:["claude-code","codex"]};
  });
  await assert.rejects(f.change("select", "claude-code"), /lost/);
});

test("offline selection writes only local preferences", async () => {
  const f = fixture(null);
  await f.change("select", "claude-code");
  assert.deepEqual(f.calls.map(x=>x.name), ["save_agent_selection"]);
});

test("a post-commit Bridge failure warns without replaying or rejecting the confirmed selection", async () => {
  const checks=[];
  const f=fixture(wifi,null,{
    fetchAgentBusStatus:async()=>{throw Error("stale");},
    ensureBridgeRuntime:async options=>{checks.push({...options});throw Error("unavailable");},
  });
  await f.change("select","claude-code");
  await f.change("select","claude-code");
  assert.deepEqual(f.calls.map(x=>x.name),["lan_follow_agent"]);
  assert.deepEqual(checks,[{forceRestart:false,fresh:true}]);
  assert.equal(f.currentSources.current.activeAgentId,"claude-code");
  assert.match(f.warnings[0].title,/跟随已保存/);
  assert.equal(f.warnings[0].message,"unavailable");
});

test("WorkBuddy recovery must succeed before the hardware switch, and each membership change reloads monitors", async () => {
  const checks=[];
  let unavailable=true;
  const f=fixture(wifi,null,{
    fetchAgentSessions:async()=>{ if(unavailable)throw Error("offline");return []; },
    ensureBridgeRuntime:async options=>{
      checks.push({...options});
      if(unavailable)throw Error("Bridge busy");
      return {running:true};
    },
  });
  await assert.rejects(f.change("enable","workbuddy"),/Bridge busy/);
  assert.equal(f.calls.length,0);
  assert.equal(f.currentSources.current.activeAgentId,"codex");
  unavailable=false;
  await f.change("enable","workbuddy");
  await f.change("remove","workbuddy");
  assert.deepEqual(checks,[{fresh:true},{forceRestart:true,fresh:true},{forceRestart:true,fresh:true}]);
  assert.deepEqual(f.calls.map(x=>x.name),["lan_follow_agent","lan_follow_agent"]);
});

test("a delayed switch never writes to a new connection or after a realtime call started", async () => {
  for(const change of ["queued","disconnected","realtime"]){
    const f=fixture(usb,null,{fetchAgentSessions:async()=>{
      if(change==="realtime")f.sourceRoute.current.realtimeActive=true;
      else f.sourceRoute.current.usb={connected:false};
      return [];
    }});
    const pendingChange=f.change("select","claude-code");
    if(change==="queued")f.sourceRoute.current.usb={...usb,connectionId:"99"};
    await assert.rejects(pendingChange,/设备连接已变化|实时对话/);
    assert.equal(f.calls.length,0);
    assert.equal(f.currentSources.current.activeAgentId,"codex");
  }
});
