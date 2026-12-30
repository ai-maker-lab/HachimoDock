import test from "node:test";
import assert from "node:assert/strict";
import {createDesktopUpdate} from "./desktop-update.js";

test("the UI sends only a pinned release and coalesces repeated checks and clicks", async () => {
  const release={version:"0.1.329",sha256:"f".repeat(64),notes:"升级测试"};
  const calls=[];
  let progress,stopped=false;
  const service=createDesktopUpdate(async (command,args)=>{
    calls.push([command,args]);
    if(command==="check_desktop_update")return {currentVersion:"0.1.328",release};
    progress({payload:61});progress({payload:12});progress({payload:101});
  }, async (event,cb)=>{assert.equal(event,"desktop-update-progress");progress=cb;return ()=>{stopped=true;};});
  await service.install();
  assert.equal(calls.length,0);
  await Promise.all([service.check(),service.check()]);
  assert.equal(service.getSnapshot().phase,"available");
  await Promise.all([service.install(),service.install()]);
  assert.deepEqual(calls,[["check_desktop_update",undefined],["install_desktop_update",{expected:release}]]);
  assert.equal(service.getSnapshot().percent,61);
  assert.equal(service.getSnapshot().phase,"restarting");
  assert.ok(stopped);
});
test("only an explicit install prompts and a cancellation keeps the update available", async()=>{
  let installs=0;
  const service=createDesktopUpdate(async cmd=>{
    if(cmd==="check_desktop_update")return {currentVersion:"0.1.328",release:{version:"0.1.329"}};
    installs++;throw "已取消更新";
  },async()=>()=>{});
  await service.check(true);
  assert.equal(installs,0);
  await service.install();
  assert.equal(installs,1);
  assert.equal(service.getSnapshot().phase,"available");
});
test("network errors and no release do not permit installation",async()=>{
  let calls=0;
  const service=createDesktopUpdate(async()=>{
    if(++calls===1)throw "更新清单无效";
    return {currentVersion:"0.1.328",release:null};
  });
  await service.check();
  assert.equal(service.getSnapshot().phase,"error");
  await service.install();await service.check();await service.install();
  assert.equal(service.getSnapshot().phase,"latest");
  assert.equal(calls,2);
});

test("a cancellation only applies during download and leaves the offer usable",async()=>{
  let rejectTransfer, cancelCalls=0, notify;
  const started=new Promise(done=>{notify=done;});
  let progress;
  const service=createDesktopUpdate(async cmd=>{
    if(cmd==="check_desktop_update")return {currentVersion:"0.1.329",release:{version:"0.1.330"}};
    if(cmd==="cancel_desktop_update"){cancelCalls++; rejectTransfer("已取消更新");return true;}
    return new Promise((_,reject)=>{rejectTransfer=reject;progress({payload:0});notify();});
  },async(_,fn)=>{progress=fn;return ()=>{};});
  await service.cancel();
  await service.check();
  await service.cancel();
  const task=service.install();
  await started;
  await Promise.all([service.cancel(),service.cancel(),task]);
  assert.equal(cancelCalls,1);
  assert.equal(service.getSnapshot().phase,"available");
});
