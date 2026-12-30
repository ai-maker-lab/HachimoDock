// Local-only WebKit integration, with all native commands replaced at bundle time.
// Run from pc with node tests/device-settings-drafts.mjs.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { webkit } from "playwright";

const bundle = await build({
  stdin: {
    resolveDir: fileURLToPath(new URL("../src/", import.meta.url)), loader: "jsx",
    contents: `
      import React from "react";
      import {createRoot} from "react-dom/client";
      import {flushSync} from "react-dom";
      import Boot from "./dashboard/BootTargetPanel.jsx";
      import Sleep from "./dashboard/SleepSchedulePanel.jsx";
      const root = createRoot(document.getElementById("root"));
      window.render = ({usb, wifi, widgets, snapshot}) => {
        const link = wifi || usb;
        const route = {transport: wifi ? "wifi" : "usb", boardDeviceId:link.boardDeviceId,
          bootId:link.bootId, connectionId:link.connectionId || ""};
        window.snapshot = snapshot || {direct:usb, route, lan: {status:wifi}};
        window.widgets = widgets;
        flushSync(() => root.render(<><Boot active usb={usb} wifi={wifi}/><Sleep usb={usb} wifi={wifi}/></>));
      };
    `,
  },
  write:false, bundle:true, format:"iife", loader:{".css":"empty"},
  plugins:[{name:"settings-mocks",setup(builder){
    builder.onResolve({filter:/^@tauri-apps\/api\/core$/},()=>({path:"mock", namespace:"mock"}));
    builder.onLoad({filter:/.*/,namespace:"mock"},()=>({contents:`
      window.calls = [];
      window.writes = [];
      window.hold = [];
      export async function invoke(command, args) {
        window.calls.push([command,args]);
        if (command === "device_connection_snapshot") {
          const result = structuredClone(window.snapshot);
          if (window.pauseReads) await new Promise(resolve => window.hold.push(resolve));
          return result;
        }
        if (command === "list_device_widgets") return {freshness:"live", transport:"usb", items:window.widgets};
        if (command === "lan_panel_control" && args.operation === "readComponents") {
          return {complete:true,items:window.widgets};
        }
        window.writes.push([command,args]);
        if (command === "usb_wake_sleeping_device" || command === "usb_wake_and_set_sleep_schedule") {
          if (window.pauseWake) await new Promise(resolve => window.hold.push(resolve));
          if (window.rejectWake) throw Error("设备正忙，定时休眠设置未更改。");
          return command === "usb_wake_sleeping_device" ? true : args;
        }
        if (command === "usb_set_boot_target" || command === "usb_set_sleep_schedule") return args;
        if (command === "lan_panel_control" && ["setBootTarget", "setSleepSchedule"].includes(args.operation)) {
          return {...args, bootId:args.expectedBootId, ok:true, persisted:true};
        }
        throw Error("unexpected command: "+command);
      }
    `}));
  }}],
});

const identity = {boardDeviceId:"p4-abcdef123456",bootId:"1234567812345678"};
const schedule = { enabled:true, repeat:"daily", wakeMinute:540, sleepMinute:1140 };
const capabilities = { bootTarget:"p4-boot-target-v1", bootTargetValue:{componentId:""},
  sleepSchedule:"p4-sleep-schedule-v1", sleepScheduleValue:schedule };
const wired = (id, patch={}) => ({connected:true,transport:"usb",...identity,connectionId:String(id),capabilities,...patch});
const wireless = association => ({...identity,wifiConnected:true,panelControl:true,controlTrusted:true,
  componentBundle:true,componentDelivery:true,componentTarget:{...identity,association,capabilities}});
const widgets = [{id:"timer", name:"Timer", version:"1", manifestState:"valid"},
  {id:"clock", name:"Clock", version:"1", manifestState:"valid"}];
const offline = {connected:false};
const browser = await webkit.launch({headless:true});
try {
  const page = await browser.newPage({offline:true});
  const errors = [];
  page.on("pageerror",err=>errors.push(err.message));
  page.setDefaultTimeout(4000);
  await page.setContent('<div id="root"></div>');
  await page.addScriptTag({content:bundle.outputFiles[0].text});
  const wake = page.getByLabel("开启时间（下一天）",{exact:true});
  const sleep = page.getByLabel("休眠时间（上一天）",{exact:true});
  const boot = page.getByLabel("开机进入",{exact:true});
  const save = panel => page.locator("#device-settings-"+panel).getByRole("button",{name:"保存到设备",exact:true});
  const undo = panel => page.locator("#device-settings-"+panel).getByText("撤销",{exact:true});
  const writes = () => page.evaluate(()=>window.writes);
  const render = (usb, wifi=null, options={}) => page.evaluate(args=>window.render(args),{usb,wifi,widgets,...options});
  const settle = async () => {
    await page.waitForFunction(()=>!document.body.innerText.includes("正在核对") &&
      !document.body.innerText.includes("正在读取设备") && !document.body.innerText.includes("正在等待设备确认"));
    assert.deepEqual(errors, []);
  };
  async function expectState(label, time, id, dirty) {
    await settle();
    const actual = [await wake.inputValue(), await boot.inputValue(), await page.getByText("撤销",{exact:true}).count()];
    assert.deepEqual(actual, [time,id,dirty], label);
    console.log("PASS",label,actual);
  }
  const edit = async (time="0830",id="timer") => {
    await wake.fill(time);
    await boot.selectOption(id);
  };

  async function expectOffline() {
    await page.getByText("未读取到设备的定时休眠设置，无法确认是否已关闭。").waitFor();
    await settle();
    assert.equal(await page.locator("#device-settings-sleep input, #device-settings-sleep button").count(),0);
    assert.equal(await page.getByText("默认时间预览").count(),0);
    assert.equal(await boot.inputValue(),"");
    assert.equal(await page.getByText("撤销",{exact:true}).count(),0);
    console.log("PASS unavailable plan does not present fallback values or controls");
  }

  await render(wired(5));
  await edit();
  await expectState("drafts","08:30","timer",2);
  await render(wired(5));
  await expectState("heartbeat","08:30","timer",2);
  assert.deepEqual(await page.evaluate(()=>window.calls.map(([name])=>name)),["list_device_widgets"]);
  await render(offline);
  await expectOffline();
  await render(wired(6));
  await expectState("same boot USB reconnect","08:30","timer",2);
  assert.equal(await page.evaluate(()=>window.calls.filter(([name])=>name==="device_connection_snapshot").length),1);
  await wake.fill("083");
  await render(offline,wireless(1));
  await expectState("USB to Wi-Fi including incomplete time","083","timer",2);
  assert.equal(await save("sleep").isDisabled(), true);
  await wake.fill("0830");
  await render(offline,wireless(2));
  await expectState("new Wi-Fi association","08:30","timer",2);
  await render(wired(7,{boardDeviceId:"p4-111111111111"}));
  await expectState("different board","09:00","",0);
  await render(wired(8));
  await expectState("return to original board","08:30","timer",2);

  await render(wired(9),null,{snapshot:{direct:wired(8),route:{...wired(8)}}});
  await settle();
  assert.equal(await page.getByText("重新核对",{exact:true}).count(),2);
  assert.equal(await save("boot").isDisabled(),true);
  assert.equal(await save("sleep").isDisabled(),true);
  await render(wired(9));
  await page.locator("#device-settings-sleep").getByText("重新核对").click();
  await page.locator("#device-settings-boot").getByText("重新核对").click();
  await expectState("stale read rejected, explicit recheck succeeds","08:30","timer",2);

  await page.evaluate(()=>{window.pauseReads=true;});
  await render(wired(10));
  await page.waitForFunction(()=>window.hold.length>=1);
  await page.evaluate(()=>{window.pauseReads=false;});
  const changed = {...capabilities, sleepScheduleValue:{...schedule,wakeMinute:420},
    bootTargetValue:{componentId:"clock"}};
  await render(wired(11,{capabilities:changed}));
  await page.evaluate(()=>window.hold.splice(0).forEach(resolve=>resolve()));
  await expectState("late status cannot override new setting conflicts","07:00","clock",2);
  assert.equal(await save("boot").isDisabled(),true);
  assert.equal(await save("sleep").isDisabled(),true);
  assert.match(await page.locator("#device-settings-sleep").innerText(),/草稿.*08:30/);
  assert.match(await page.locator("#device-settings-boot").innerText(),/Clock.*Timer/);
  await page.getByRole("button",{name:"继续编辑草稿",exact:true}).click();
  await boot.selectOption("timer");
  await expectState("explicit comparison keeps both edits","08:30","timer",2);
  await render(wired(12,{capabilities:changed}),null,{widgets:[{...widgets[0],version:"2"},widgets[1]]});
  await expectState("installed version conflict","08:30","clock",2);
  assert.match(await page.locator("#device-settings-boot").innerText(),/组件列表已变化/);
  await render(wired(13,{capabilities:changed}),null,{widgets:[widgets[1]]});
  await expectState("removed component","08:30","clock",2);
  assert.equal(await save("boot").isDisabled(),true);
  await undo("boot").click();
  await undo("sleep").click();
  await render(wired(14,{capabilities:changed}));
  await expectState("undo survives reconnect","07:00","clock",0);

  await edit();
  await render(wired(15,{bootId:"abcdef0123456789"}));
  await expectState("new boot","09:00","",0);
  await render(wired(16));
  await expectState("retired boot cannot resurrect","09:00","",0);
  await render({...offline,scanState:"sleeping",sleepWake:{...identity,connectionId:"16",...schedule,
    canWake:false,wakeUtcMs:Date.now()+3600000,wakeMinute:480,sleepMinute:990}});
  assert.equal(await wake.inputValue(),"08:00");
  assert.equal(await sleep.inputValue(),"16:30");
  assert.equal(await page.getByText("默认时间预览").count(),0);
  assert.match(await page.locator("#device-settings-sleep").innerText(),/设备休眠前的计划[\s\S]*不能唤醒/);
  console.log("PASS sleeping plan is distinct from defaults and does not imply remote wake");
  assert.deepEqual(await writes(),[]);

  // Hold the connection check while the selected component is replaced by a
  // newer install with the same name/id. A concurrent schedule edit also wins.
  await render(wired(17));
  await edit();
  await page.evaluate(()=>{window.pauseReads=true;});
  await save("boot").click();
  await page.waitForFunction(()=>window.hold.length===1);
  await page.evaluate(()=>{
    window.widgets[0].version="2";
    window.snapshot.direct.capabilities.sleepScheduleValue.wakeMinute=390;
    window.pauseReads=false;
    window.hold.splice(0).forEach(resolve=>resolve());
  });
  await page.getByText(/组件列表已变化/).waitFor();
  await save("sleep").click();
  await expectState("replacement during save and simultaneous schedule change","06:30","",2);
  assert.equal(await save("sleep").isDisabled(),true);
  assert.equal(await save("boot").isDisabled(),true);
  assert.deepEqual(await writes(),[]);
  await undo("boot").click();
  await undo("sleep").click();
  await render(wired(177));
  await edit();
  await page.evaluate(()=>{window.pauseReads=true;});
  await save("boot").click();
  await save("sleep").click();
  await page.waitForFunction(()=>window.hold.length===2);
  await page.evaluate(()=>{window.pauseReads=false;});
  await render(offline);
  await expectOffline();
  await render(wired(18));
  await page.evaluate(()=>window.hold.splice(0).forEach(resolve=>resolve()));
  await expectState("interrupted save preflight never writes on reconnect","08:30","timer",2);
  assert.deepEqual(await writes(),[]);
  await save("boot").click();
  await settle();
  await save("sleep").click();
  await expectState("explicit saves","08:30","timer",0);
  const issued = await writes();
  assert.deepEqual(issued.map(([name])=>name),["usb_set_boot_target","usb_set_sleep_schedule"]);
  for (const [,args] of issued) {
    assert.equal(args.expectedConnectionId,"18");
    assert.equal(args.expectedBoardDeviceId,identity.boardDeviceId);
    assert.equal(args.expectedBootId,identity.bootId);
  }
  assert.equal(issued[0][1].componentId,"timer");
  assert.equal(issued[1][1].wakeMinute,510);
  await render(offline,wireless(3));
  await expectState("successful save cleared drafts","09:00","",0);
  await edit();
  await save("sleep").click();
  await settle();
  await save("boot").click();
  await expectState("explicit Wi-Fi saves","08:30","timer",0);
  const wifiWrites=(await writes()).slice(2);
  assert.deepEqual(wifiWrites.map(([,args])=>args.operation),["setSleepSchedule","setBootTarget"]);
  for (const [,args] of wifiWrites) {
    assert.equal(args.boardDeviceId,identity.boardDeviceId);
    assert.equal(args.expectedBootId,identity.bootId);
  }
  console.log("PASS zero unrequested writes, four explicit simulated writes to matching targets");
  // A sleeping notice has no live route. Only the two pinned USB commands
  // below may wake it, even if another paired Wi-Fi target is available.
  const asleep = { ...offline, scanState:"sleeping", sleepWake:{...identity, connectionId:"23", ...schedule,
    canWake:true, wakeUtcMs:Date.now()+3600000} };
  const expected = {expectedConnectionId:"23",expectedBoardDeviceId:identity.boardDeviceId,
    expectedBootId:identity.bootId};
  const temporary = page.getByRole("button",{name:"临时唤醒",exact:true});
  const releaseWake = () => page.evaluate(()=>{
    window.pauseWake=false;
    window.hold.splice(0).forEach(resolve=>resolve());
  });
  await render(asleep, wireless(4));
  await wake.fill("0810");
  assert.equal(await temporary.count(),0);
  await undo("sleep").click();
  await page.evaluate(()=>{window.pauseWake=true;});
  await temporary.click();
  await page.waitForFunction(()=>window.hold.length===1);
  await render(offline);
  assert.equal(await wake.inputValue(),"09:00");
  assert.equal(await wake.isDisabled(),true);
  const nextBoot = wired(24,{bootId:"abcdef0123456789"});
  await render(nextBoot);
  assert.equal(await wake.isDisabled(),true);
  await releaseWake();
  await page.getByText(/设备已临时唤醒/).waitFor();
  assert.deepEqual((await writes()).slice(4),[["usb_wake_sleeping_device",expected]]);
  console.log("PASS temporary wake locks the original notice across reconnect without writing a schedule");

  const asleepAgain = {...asleep, sleepWake:{...asleep.sleepWake,connectionId:"24",bootId:nextBoot.bootId}};
  const thirdBoot = wired(25,{bootId:"1234567890abcdef"});
  await render(asleepAgain);
  await wake.fill("0820");
  await render(asleepAgain);
  assert.equal(await wake.inputValue(),"08:20");
  await page.evaluate(()=>{window.pauseWake=true;window.rejectWake=true;});
  await save("sleep").click();
  await page.waitForFunction(()=>window.hold.length===1);
  await render(thirdBoot);
  await releaseWake();
  await page.getByText(/设备正忙，定时休眠设置未更改/).waitFor();
  const write = ["usb_wake_and_set_sleep_schedule",{...expected,expectedConnectionId:"24",expectedBootId:nextBoot.bootId,...schedule,wakeMinute:500}];
  assert.deepEqual((await writes()).slice(5),[write]);
  await render(thirdBoot);
  assert.equal(await wake.inputValue(),"08:20");
  assert.deepEqual((await writes()).slice(5),[write]);
  await page.getByRole("button",{name:"重新保存",exact:true}).click();
  await expectState("explicit retry after wake","08:20","",0);
  assert.deepEqual((await writes()).slice(5),[write,["usb_set_sleep_schedule",
    {...write[1],expectedBootId:thirdBoot.bootId,expectedConnectionId:"25"}]]);
  console.log("PASS failed wake preserves unsaved draft on the same board without automatic replay");
} finally {
  await browser.close();
}
