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
const usb = { ...wifi, connected: true, connectionId: "17", transport: "usb", runtime: "esp-p4" };
const old = { selectedAgentId:"codex", enabledAgents:["codex", "claude-code"] };
const committed = { ...old, selectedAgentId:"claude-code" };
const pending = { ...old, pendingFollow:{ agent:"claude-code" } };
const noop = () => {};
function usbIntent() {
  const observedAt = Date.now();
  return { origin:"codex", transport:"usb", connection:usb.connectionId, board:usb.boardDeviceId,
    boot:usb.bootId, direction:1, observedAt, expiresAt:observedAt + 8000 };
}

function fixture(link, native, overrides={}) {
  const calls = [];
  const warnings = [];
  const sourceRoute = { current:{ checkSwitch:async()=>{}, dismissedBySource:{}, usb:link === usb ? usb : {connected:false},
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
  await f.change("select", "", usbIntent());
  assert.equal(f.calls.length, before);
  await f.change("select", "codex");
  assert.equal(f.calls.at(-1).params.input.targetSource, "codex");
  assert.ok(!f.currentSources.current.pendingFollow);
});

test("a rebuilt USB navigation follows the existing serialized selection path exactly once", async () => {
  const f = fixture(usb, name => name === "dispatch_remote_cli_binding"
    ? { ok:true, usbSent:true, targetSource:"claude-code", profileSaved:true } : old);
  const intent = usbIntent();
  await Promise.all([f.change("select", "", intent), f.change("select", "", intent)]);
  assert.deepEqual(f.calls.map(call => call.name),
    ["get_or_create_desktop_device_id", "load_bridge_profile", "dispatch_remote_cli_binding"]);
  const binding = f.calls.at(-1).params.input;
  assert.equal(binding.previousSource, "codex");
  assert.equal(binding.expectedConnectionId, usb.connectionId);
  assert.equal(binding.expectedBootId, usb.bootId);
  assert.equal(f.currentSources.current.activeAgentId, "claude-code");
});

test("USB navigation rechecks the route, profile and lifetime after the last asynchronous read", async () => {
  for (const change of ["expired", "left-main", "realtime", "wedged", "reconnected", "pending", "different", "reordered"]) {
    const intent = usbIntent();
    const f = fixture(usb, name => {
      if (name !== "load_bridge_profile") throw Error("unexpected device write");
      if (change === "expired") intent.expiresAt = 0;
      if (change === "left-main") intent.onMainScreen = () => false;
      if (change === "realtime") f.sourceRoute.current.realtimeActive = true;
      if (change === "wedged") f.sourceRoute.current.usb = { ...usb, boardWedged:true };
      if (change === "reconnected") f.sourceRoute.current.usb = { ...usb, connectionId:"18" };
      if (change === "pending") return pending;
      if (change === "different") return committed;
      if (change === "reordered") return { ...old, enabledAgents:[...old.enabledAgents].reverse() };
      return old;
    });
    await f.change("select", "", intent);
    assert.deepEqual(f.calls.map(call => call.name), ["get_or_create_desktop_device_id", "load_bridge_profile"]);
    assert.equal(f.currentSources.current.activeAgentId, "codex");
  }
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

test("first addition, active removal and explicit selection all reuse a healthy bridge", async () => {
  for (const [operation, id] of [["enable", "claude-code"], ["remove", "codex"], ["select", "claude-code"]]) {
    let probes = 0;
    const f = fixture(wifi, null, {
      fetchAgentBusStatus: async () => { probes++; return { ok: true }; },
      ensureBridgeRuntime: () => assert.fail("the existing bridge is healthy"),
    });
    if (operation === "enable") f.currentSources.current = { activeAgentId: "", enabledAgents: new Set() };
    await f.change(operation, id);
    assert.equal(f.currentSources.current.activeAgentId, "claude-code");
    assert.deepEqual(f.calls.map(row => row.name), ["lan_follow_agent"]);
    assert.equal(probes, 1);
    assert.deepEqual(f.warnings, []);
  }
});

test("editing other members during voice only updates the queue for the original target", async () => {
  for (const link of [usb, wifi, null]) {
    for (const realtimeActive of [false, true]) {
      const unexpected = () => assert.fail("a queue-only edit must not touch the voice route or bridge");
      const f = fixture(link, (name, { input }) => {
        assert.equal(name, "save_agent_selection");
        assert.equal(input.selectedAgentId, "codex");
        assert.equal(input.membershipOnly, true);
        return input;
      }, {
        ensureBridgeRuntime: unexpected, fetchAgentSessions: unexpected,
        fetchAgentBusStatus: unexpected, setActiveAgentId: unexpected,
      });
      f.sourceRoute.current.realtimeActive = realtimeActive;
      await Promise.all([f.change("enable", "workbuddy"), f.change("remove", "claude-code")]);
      assert.equal(f.currentSources.current.activeAgentId, "codex");
      assert.deepEqual(f.calls.map(row => [...row.params.input.enabledAgents]), [
        ["codex", "claude-code", "workbuddy"], ["codex", "workbuddy"],
      ]);
      assert.deepEqual(f.calls.map(row => [...row.params.input.expectedEnabledAgents]), [
        ["codex", "claude-code"], ["codex", "claude-code", "workbuddy"],
      ]);
      assert.deepEqual(f.warnings, []);
    }
  }
});

test("a pending switch or a rejected queue edit cannot overwrite the selected Agent", async () => {
  const f = fixture(usb, () => { throw new Error("目标已变化"); });
  f.currentSources.current.pendingFollow = pending.pendingFollow;
  await assert.rejects(f.change("enable", "workbuddy"), /待确认/);
  assert.equal(f.calls.length, 0);
  assert.equal(f.currentSources.current.pendingFollow, pending.pendingFollow);
  f.currentSources.current.pendingFollow = null;
  await assert.rejects(f.change("remove", "claude-code"), /目标已变化/);
  assert.deepEqual([...f.currentSources.current.enabledAgents], old.enabledAgents);
  assert.equal(f.currentSources.current.activeAgentId, "codex");
});

test("native refusal during capture or recognition leaves selection and active membership intact", async () => {
  for (const [operation, id] of [["select", "claude-code"], ["remove", "codex"]]) {
    for (const link of [usb, wifi]) {
      const f = fixture(link, name => {
        if (name === "load_bridge_profile") return old;
        throw new Error("正在录音或识别");
      });
      await assert.rejects(f.change(operation, id), /录音或识别/);
      assert.equal(f.currentSources.current.activeAgentId, "codex");
      assert.deepEqual([...f.currentSources.current.enabledAgents], old.enabledAgents);
      assert.equal(f.calls.filter(({name}) => ["lan_follow_agent", "dispatch_remote_cli_binding"].includes(name)).length, 1);
      assert.ok(!f.calls.some(({name}) => name === "save_agent_selection"));
    }
  }
});

test("WorkBuddy recovery runs on explicit selection and never on adding or removing an inactive member", async () => {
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
  await f.change("enable","workbuddy");
  assert.deepEqual(checks, []);
  await assert.rejects(f.change("select","workbuddy"),/Bridge busy/);
  assert.equal(f.calls.length,1);
  assert.equal(f.currentSources.current.activeAgentId,"codex");
  unavailable=false;
  await f.change("select","workbuddy");
  assert.equal(f.currentSources.current.activeAgentId,"workbuddy");
  await f.change("select","codex");
  await f.change("remove","workbuddy");
  assert.deepEqual(checks,[{fresh:true}]);
  assert.deepEqual(f.calls.map(x=>x.name),["save_agent_selection","lan_follow_agent","lan_follow_agent","save_agent_selection"]);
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

test("capture and recognition deny a switch before discovery or profile mutation", async () => {
  for (const link of [usb, wifi]) {
    for (const reason of ["正在录音", "正在识别"]) {
      let checks = 0;
      const f = fixture(link, null, { fetchAgentSessions:async()=>assert.fail("looked up sessions") });
      f.sourceRoute.current.checkSwitch = async () => { checks++; throw Error(reason); };
      for (const [op,id] of [["select","claude-code"], ["remove","codex"]]) {
        await assert.rejects(f.change(op, id), new RegExp(reason));
      }
      assert.equal(f.calls.length,0);
      assert.equal(f.currentSources.current.activeAgentId,"codex");
      assert.deepEqual([...f.currentSources.current.enabledAgents],old.enabledAgents);
      await f.change("remove","claude-code");
      assert.equal(checks,2);
      assert.deepEqual(f.calls.map(row=>row.name),["save_agent_selection"]);
    }
  }
});

test("one Wi-Fi joystick action stays consumed across renderer recreation and explicit switch-back", async () => {
  let taken = false;
  const dispatch = [];
  const native = (name, params) => {
    if (name === "take_wifi_navigation") {
      if (taken) return null;
      taken = true;
      assert.equal(params.sequence, 8);
      return { observedAt: Date.now(), expiresAt: Date.now() + 7990 };
    }
    if (name === "lan_follow_agent") dispatch.push([params.agentId, params.navigationSequence]);
    return old;
  };
  const mount = () => {
    const f = fixture(wifi, native);
    f.sourceRoute.current.wifi = { ...wifi, selectionSequence: 8 };
    return f;
  };
  const intent = { transport: "wifi", board: wifi.boardDeviceId, boot: wifi.bootId,
    sequence: 8, origin: "codex", direction: 1 };
  const first = mount();
  await first.change("select", "", intent);
  await first.change("select", "codex");
  await mount().change("select", "", intent);
  assert.deepEqual(dispatch, [["claude-code", 8], ["codex", undefined]]);
});

test("a stale or superseded Wi-Fi event never submits a follow command", async () => {
  for (const stale of [false, true]) {
    const now = Date.now() - (stale ? 9000 : 0);
    const f = fixture(wifi, () => ({ observedAt: now, expiresAt: now + 8000 }), {
      fetchAgentSessions: async () => {
        f.sourceRoute.current.wifi.selectionSequence++;
        return [];
      },
    });
    f.sourceRoute.current.wifi = { ...wifi, selectionSequence: 8 };
    await f.change("select", "", { transport: "wifi", board: wifi.boardDeviceId, boot: wifi.bootId,
      sequence: 8, origin: "codex", direction: 1 });
    assert.deepEqual(f.calls.map(call => call.name), ["take_wifi_navigation"]);
  }
});
