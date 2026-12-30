import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {webcrypto} from 'node:crypto';
import {revokePythonForRemoval} from './component-features.js';
import {deviceDeletePolicy} from './component-transfer-policy.js';
import {inventoryTargetKey} from './device-inventory.js';
import {wifiDeviceControl} from '../lib/wifi-device-control.js';
const source=name=>readFileSync(new URL(name,import.meta.url),'utf8');
test('UI confirmations stay inside app and publication sources retain custom variants',()=>{
  const community=source('CommunityCenter.jsx'),center=source('../ComponentCenter.jsx');
  for(const ui of [community,center])assert.doesNotMatch(ui,/\bwindow\s*\.\s*(?:confirm|prompt|alert)\s*\(/);
  assert.match(community,/WorkflowConfirm title="放弃未提交修改/);
  assert.match(center,/WorkflowConfirm title=\{downgradeComponent\.uncertain \? "无法比较设备版本" : "设备版本更高"/);
  assert.match(community,/localItems=\{publicationItems\}/);
  assert.match(community,/setSelectedCovers\(null\);\s*setReadingCovers\(false\);\s*pending\.current=null;\s*dirty\.current=false/);
  const publish=community.slice(community.indexOf('function Publish('),community.indexOf('export default function CommunityCenter('));
  assert.doesNotMatch(publish,/\bset(?:Rights|Privacy|Tested)\b|type=["']checkbox["']/);
  assert.doesNotMatch(publish,/field\(\s*["']license["']/);
  assert.match(publish,/field\("releaseNotes", "本次更新说明（选填）", 2000, true, false\)/);
  assert.match(publish,/license:\s*""/);
  assert.match(publish,/license:\s*old\?\.license\s*\|\|\s*""/);
});

// Execute the actual submit handler against an in-memory boundary only. These
// fixtures never call Tauri, the community service, or real localStorage.
function publicationHarness({license='',canPublish=true}={}){
  const community=source('CommunityCenter.jsx');
  const handler=community.slice(community.indexOf('  async function submit(event)'),community.indexOf('  const field =',community.indexOf('  async function submit(event)')));
  const calls=[],published=[],errors=[],storage=new Map();
  const form={author:'fixture author',description:'fixture description',category:'tool',releaseNotes:'',sourceUrl:''};
  if(license!==undefined)form.license=license;
  const env={
    busy:false,submitting:{current:false},currentPackage:{id:'fixture-component',canPublish,contentHash:'a'.repeat(64)},
    publishBlocker:canPublish?'':'组件文件尚未通过发布检查。',
    path:'/fixture/component',form,selectedCovers:[],covers:['data:image/png;base64,c2NyZWVuc2hvdA=='],pending:{current:null},
    TextEncoder,Uint8Array,crypto:{subtle:webcrypto.subtle,randomUUID:()=> 'fixture-publication-request'},
    localStorage:{getItem:key=>storage.get(key)??null,setItem:(key,value)=>storage.set(key,value),removeItem:key=>storage.delete(key)},
    NAME_KEY:'fixture-author',setBusy:()=>{},setError:value=>errors.push(value),errorText:String,
    request:async(action,input)=>{calls.push({action,input});return {id:'fixture-component',status:'pending'};},
    onPublished:value=>published.push(value),
  };
  const submit=new Function(...Object.keys(env),`${handler};return submit;`)(...Object.values(env));
  return {submit:()=>submit({preventDefault:()=>{}}),calls,published,errors,env};
}

test('publication accepts empty or omitted license without fabricating human acknowledgments',async()=>{
  for(const license of ['',undefined,'legacy owned label']){
    const h=publicationHarness({license});
    if(license===undefined)delete h.env.form.license;
    await h.submit();
    assert.deepEqual(h.errors,['']);
    assert.equal(h.calls.length,1);
    const {action,input}=h.calls[0];
    assert.equal(action,'publish');
    assert.deepEqual(Object.keys(input).sort(),['covers','expectedContentHash','metadata','path','requestId']);
    assert.deepEqual(input.metadata,{...h.env.form,summary:h.env.form.description});
    assert.deepEqual(input.covers,[]);
    assert.equal(input.expectedContentHash,'a'.repeat(64));
    assert.equal(input.requestId,'fixture-publication-request');
    assert.deepEqual(h.published,[{id:'fixture-component',status:'pending'}]);
  }
  const blocked=publicationHarness({canPublish:false});await blocked.submit();
  assert.deepEqual(blocked.calls,[]);assert.deepEqual(blocked.published,[]);
});

test('storage failure before publish prevents a send, but cannot undo a confirmed publication',async()=>{
 const before=publicationHarness();
 before.env.localStorage.setItem=()=>{throw Error('quota')};
 await before.submit();assert.equal(before.calls.length,0);assert.match(before.errors.at(-1),/尚未发布/);
 const after=publicationHarness();
 after.env.localStorage.removeItem=()=>{throw Error('unavailable')};
 await after.submit();assert.equal(after.calls.length,1);assert.equal(after.published.length,1);
 assert.deepEqual(after.errors,['']);
});
test('optional publication license retains screenshot, scan, integrity and moderation gates',()=>{
  const community=source('CommunityCenter.jsx'),native=source('../../src-tauri/src/community.rs');
  const publish=native.slice(native.indexOf('        "publish" => {'),native.indexOf('        "download" => {'));
  assert.match(community,/accept="image\/png,image\/jpeg,image\/webp"/);
  assert.match(community,/files\.length > 2/);
  assert.match(community,/file\.size > 2 \* 1024 \* 1024/);
  assert.match(community,/disabled=\{Boolean\(publishBlocker\)\}/);
  assert.match(community,/新作品和更新均需审核，审核通过后才会公开/);
  const prepare = native.slice(native.indexOf('        "prepare" => {'), native.indexOf('        "publish" => {'));
  assert.match(prepare, /check_server_publication\(home, &prepared\)\?;[\s\S]*"canPublish":true/);
  const serverCheck = native.slice(native.indexOf('fn check_server_publication('), native.indexOf('pub fn execute('));
  assert.match(serverCheck, /"\/api\/v1\/works\/preflight"/);
  assert.match(serverCheck, /result\["id"\] != prepared.entry.id/);
  assert.match(serverCheck, /result\["contentHash"\] != prepared.hash/);
  assert.doesNotMatch(serverCheck, /Ok\(false\)/);
  assert.match(native,/collect\(&canonical, &canonical, [^\n]*FileUse::Publish, &mut files, &mut expanded\)\?/);
  assert.match(native,/sensitive_json\(&value\)/);
  assert.match(native,/text\.is_ok_and\(sensitive_text\)/);
  assert.match(publish,/let prepared = prepare\(home,/);
  assert.match(publish,/input\.expected_content_hash\.as_deref\(\) != Some\(prepared\.hash\.as_str\(\)\)/);
  assert.match(publish,/covers\.len\(\) > 2/);
  assert.match(publish,/if sensitive_json\(&metadata\)/);
  assert.match(publish,/result\["contentHash"\] != prepared\.hash/);
  assert.doesNotMatch(publish,/rights_confirmed|privacy_confirmed|LICENSE\.txt|"(?:rightsConfirmed|privacyConfirmed)":true/);
  assert.doesNotMatch(native,/"canPublish":license|组件缺少 LICENSE\.txt/);
});
test('publication starts with the component cover and preserves the package-check error',async()=>{
  const community=source('CommunityCenter.jsx');
  const start=community.indexOf('  const currentPackage =');
  const end=community.indexOf('  useExitProtection(',start);
  const select=new Function('prepared','sourceKey','selected','selectedCovers','checking','prepareError','readingCovers','stale',
    community.slice(start,end)+'return {covers,publishBlocker};');
  const path='/fixture/component';
  const cover='data:image/png;base64,Y292ZXI=';
  const prepared={sourceKey:path,canPublish:true,coverDataUrl:cover};
  const check=(value,key,extra,checking=false,error='',reading=false)=>
    select(value,key,Boolean(key),extra,checking,error,reading);
  assert.ok(select(prepared,path,true,null,false,'',false,true).publishBlocker);
  const defaults=check(prepared,path,null);
  assert.deepEqual(defaults,{covers:[cover],publishBlocker:''});
  assert.deepEqual(check(prepared,path,['other']).covers,[cover,'other']);
  assert.equal(check({...prepared,coverDataUrl:null},path,null).publishBlocker,'');
  assert.ok(check(prepared,'/new-component',null).publishBlocker);
  assert.equal(check(null,path,['other'],false,'社区拒绝此包').publishBlocker,'社区拒绝此包');
  assert.ok(check(prepared,path,null,false,'',true).publishBlocker);
  const submission=publicationHarness();
  submission.env.selectedCovers.push('data:image/png;base64,b3RoZXI=');
  await submission.submit();
  assert.deepEqual(submission.calls[0].input.covers,['b3RoZXI=']);
});
test('desktop background refresh retains same-identity data but never reuses a different query result',()=>{
  const community=source('CommunityCenter.jsx');
  assert.match(community,/identityDependencies = dependencies/);
  assert.match(community,/data:sameRequest\?old\.data:null/);
});
test('transport cancellation, retries and target changes are guarded before sending',()=>{
  const center=source('../ComponentCenter.jsx');
  assert.match(center,/if\(transferInFlight\.current\)return false/);
  assert.match(center,/finally \{\s*transferInFlight\.current=false/);
  assert.match(center,/连接方式或目标已变化/);
  assert.match(center,/options\.epoch!==installEpoch\.current/);
});

// Execute the real deletion handler with an in-memory native boundary. No GUI,
// device, library mutation or user configuration is involved.
function deletionHarness({revokePython=false,grant={enabled:false},clearSave=true,mode='device-only',reply={ok:true},busy=false,capabilities={widgetDeletePreserveSave:true},target={transport:'usb',boardDeviceId:'fixture-board',connectionId:'101',bootId:'0123456789abcdef'},currentTarget=target}={}){
  const center=source('../ComponentCenter.jsx');
  const handler=center.slice(center.indexOf('  async function confirmComponentAction('),center.indexOf('  function resolveControlOption('));
  const calls=[],prompts=[],errors=[];
  const env={
    revokePython,revokePythonForRemoval,
    pendingComponentAction:{component:{id:'test-component',path:'/fixture/component',versionHash:'revision',
      isLocal:true,pcApplication:{content:[{sources:{feed:{kind:'python'}}}]}},target,installedOnDevice:true,isLocal:true},
    componentActionPending:busy,clearDeviceSave:clearSave,
    setClearSaveConfirmationMode:value=>prompts.push(value),
    setComponentActionPending:()=>{},setComponentActionError:value=>errors.push(value),
    deviceDeletePolicy,usb:{capabilities},wifiDeviceControl,inventoryTargetKey,targetRef:{current:currentTarget},
    invoke:async(command,input)=>{calls.push({command,input});return command==='component_python_request'?grant:reply;},
    invalidateSessionDeviceInventory:()=>{},inventoryRefreshRequestRef:{current:0},
    clearActiveComponentState:()=>{},setDeviceInventory:()=>{},setLocalComponents:()=>{},
    previewComponent:null,setPreviewComponent:()=>{},refreshComponentLibrary:async()=>{},
    push:()=>{},refreshDeviceInventory:async()=>{},setPendingComponentAction:()=>{},
    restoreComponentActionFocus:()=>{},componentActionErrorMessage:error=>String(error),
  };
  const confirm=new Function(...Object.keys(env),`${handler};return confirmComponentAction;`)(...Object.values(env));
  const dialog=center.match(/clearSaveConfirmationMode && <WorkflowConfirm([\s\S]*?)\/>/)[1];
  const cancel=new Function('setClearSaveConfirmationMode',`return ()=>${dialog.match(/onCancel=\{\(\)=>((?:[^\n])+?)\}/)[1]};`)(env.setClearSaveConfirmationMode);
  let submission;
  const acceptClick=new Function('clearSaveConfirmationMode','setClearSaveConfirmationMode','confirmComponentAction',`return ()=>{${dialog.match(/onConfirm=\{\(\)=>\{([^\n]+)\}\}/)[1]}};`)(mode,env.setClearSaveConfirmationMode,(...args)=>{submission=confirm(...args);return submission;});
  const accept=async()=>{acceptClick();await submission;};
  return {confirm,cancel,accept,calls,prompts,errors};
}

test('clearing device saves requires an in-app second confirmation; cancellation sends nothing',async()=>{
  for(const mode of ['device-only','delete-library']){
    const h=deletionHarness({mode});
    await h.confirm(mode);
    assert.deepEqual(h.prompts,[mode]);
    assert.deepEqual(h.calls,[]);
    h.cancel();
    assert.deepEqual(h.prompts,[mode,null]);
    assert.deepEqual(h.calls,[]);
  }
});

test('confirmed save clearing sends exact intent once and archives only after device success',async()=>{
  for(const mode of ['device-only','delete-library']){
    const h=deletionHarness({mode});
    await h.confirm(mode);await h.accept();
    assert.deepEqual(h.calls[0],{command:'remove_widget_from_device',input:{input:{preserveSave:false,clearDeviceSaveConfirmed:true,componentId:'test-component',transport:'usb',boardDeviceId:'fixture-board',connectionId:'101',bootId:'0123456789abcdef',sshHost:''}}});
    assert.deepEqual(h.calls.map(call=>call.command),mode==='device-only'?['remove_widget_from_device']:['remove_widget_from_device','delete_component_from_library']);
    const rejected=deletionHarness({mode,reply:{ok:false,error:'fixture rejection'}});
    await rejected.confirm(mode);await rejected.accept();
    assert.deepEqual(rejected.calls.map(call=>call.command),['remove_widget_from_device']);
    assert.match(rejected.errors.at(-1),/fixture rejection/);
  }
});

test('Python revocation is opt-in, local-only and ordered before trashing after device success',async()=>{
  const run=async (mode,extra={})=>{
    const h=deletionHarness({mode,clearSave:false,revokePython:true,...extra});
    await h.confirm(mode);
    return h.calls.map(c=>c.command);
  };
  const device='remove_widget_from_device', disable='component_python_request', trash='delete_component_from_library';
  assert.deepEqual(await run('device-only'),[device]);
  assert.deepEqual(await run('delete-library',{revokePython:false}),[device,trash]);
  assert.deepEqual(await run('delete-library',{reply:{ok:false}}),[device]);
  assert.deepEqual(await run('delete-library',{grant:null}),[device,disable]);
  assert.deepEqual(await run('delete-library'),[device,disable,trash]);
});

test('ordinary deletion preserves saves and pending or invalid actions cannot submit',async()=>{
  const h=deletionHarness({clearSave:false});await h.confirm('device-only');
  assert.deepEqual(h.prompts,[]);
  assert.equal(h.calls[0].input.input.preserveSave,true);
  assert.equal(h.calls[0].input.input.clearDeviceSaveConfirmed,false);
  for(const [busy,mode] of [[true,'device-only'],[false,'invalid']]){
    const blocked=deletionHarness({busy});await blocked.confirm(mode,true);
    assert.deepEqual(blocked.calls,[]);assert.deepEqual(blocked.prompts,[]);
  }
  const unsupported=deletionHarness({clearSave:false,capabilities:{}});await unsupported.confirm('device-only');
  assert.deepEqual(unsupported.calls,[]);assert.match(unsupported.errors.at(-1),/未删除/);
});


test('wireless removal preserves saves and refuses a different boot before issuing a command', async () => {
  const target = { transport: 'wifi', boardDeviceId: 'fixture-board', bootId: '0123456789abcdef',
    controlTrusted: true, panelControl: true };
  const connected = deletionHarness({ clearSave: false, target });
  await connected.confirm('device-only');
  assert.deepEqual(connected.calls, [{ command: 'lan_panel_control', input: {
    operation: 'removeComponent', boardDeviceId: target.boardDeviceId, expectedBootId: target.bootId,
    removal: { componentId: 'test-component', preserveSave: true, clearDeviceSaveConfirmed: false },
  } }]);
  const restarted = deletionHarness({ clearSave: false, target, currentTarget: { ...target, bootId: 'fedcba9876543210' } });
  await restarted.confirm('device-only');
  assert.equal(restarted.calls.length, 0);
  assert.match(restarted.errors.at(-1), /设备或连接已变化/);
});

test('my creations unlist requires in-app confirmation, stays off public web bridge, and runs single-flight', async () => {
  const community = source('CommunityCenter.jsx');
  const native = source('../../src-tauri/src/community.rs');
  const bridge = source('community-bridge.js');
  const { canUnlistPublication } = await import('./community-model.js');
  assert.doesNotMatch(bridge, /\bunlist\b/);
  assert.match(community, /WorkflowConfirm[\s\S]*title=\{`下架「\$\{unlistTarget\.name\}」？`\}/);
  assert.match(community, /useExitProtection\(unlistingId \?/);
  const unlistArm = native.slice(native.indexOf('        "unlist" => {'), native.indexOf('        _ => Err("未知社区操作"'));
  assert.match(unlistArm, /!safe_id\(id\)/);
  assert.match(unlistArm, /\/api\/v1\/works\/\{id\}\/unlist/);
  assert.match(unlistArm, /apply_unlist_receipt\(&mut local, id, &result\)\?/);

  const start = community.indexOf('  async function confirmUnlist()');
  const end = community.indexOf('  const refreshClock =', start);
  const handler = community.slice(start, end);
  function harness({ target, reply = { id: 'my-work', available: false, cancelledPending: false }, rejectWith = null, busy = false } = {}) {
    const calls = [], notices = [], errors = [];
    let closed = 0, reloaded = 0, activeId = null;
    const env = {
      unlistTarget: target,
      unlistingRef: { current: busy },
      canUnlistPublication,
      setUnlistingId: value => { activeId = value; },
      setUnlistError: value => errors.push(value),
      setUnlistTarget: value => { if (value === null) closed++; },
      setNotice: value => notices.push(value),
      changed: () => { reloaded++; },
      errorText: error => typeof error === 'string' ? error : error?.message || 'failed',
      request: async (action, input) => {
        calls.push({ action, input });
        if (rejectWith) throw rejectWith;
        return reply;
      },
    };
    const confirmUnlist = new Function(...Object.keys(env), `${handler};return confirmUnlist;`)(...Object.values(env));
    return { confirmUnlist, calls, notices, errors, state: () => ({ closed, reloaded, activeId, busy: env.unlistingRef.current }) };
  }

  const live = { id: 'my-work', name: '番茄钟', status: 'approved', published: { version: '1.0.0', available: true } };
  const ok = harness({ target: live });
  await ok.confirmUnlist();
  assert.deepEqual(ok.calls, [{ action: 'unlist', input: { id: 'my-work' } }]);
  assert.equal(ok.state().closed, 1);
  assert.equal(ok.state().reloaded, 1);
  assert.equal(ok.state().busy, false);
  assert.equal(ok.notices[0].tone, 'success');
  assert.match(ok.notices[0].message, /已从社区下架.*提交更高版本重新审核/);

  const withPending = harness({ target: { ...live, status: 'pending' }, reply: { id: 'my-work', available: false, cancelledPending: true } });
  await withPending.confirmUnlist();
  assert.equal(withPending.notices[0].tone, 'success');
  assert.match(withPending.notices[0].message, /待审核更新已一并取消/);

  const conflict = harness({ target: live, rejectWith: new Error('作品已下架') });
  await conflict.confirmUnlist();
  assert.equal(conflict.state().closed, 0);
  assert.equal(conflict.state().reloaded, 1);
  assert.equal(conflict.errors.at(-1), '作品已下架');

  for (const blocked of [
    harness({ target: { ...live, published: { available: false } } }),
    harness({ target: live, busy: true }),
    harness({ target: null }),
  ]) {
    await blocked.confirmUnlist();
    assert.deepEqual(blocked.calls, []);
  }
});

test('USB removal pins the reviewed generation, allowing a missing legacy boot only on an unchanged link', async () => {
  const target = { transport:'usb', boardDeviceId:'fixture-board', connectionId:'18446744073709551614' };
  for (const currentTarget of [{ ...target, connectionId:'101' }, { ...target, bootId:'0123456789abcdef' }]) {
    const h = deletionHarness({ clearSave:false, target, currentTarget });
    await h.confirm('device-only');
    assert.equal(h.calls.length, 0);
    assert.match(h.errors.at(-1), /设备或连接已变化/);
  }
  const absent = deletionHarness({ clearSave:false, target:{ ...target, connectionId:'' } });
  await absent.confirm('device-only');
  assert.equal(absent.calls.length, 0);
  const legacy = deletionHarness({ clearSave:false, target });
  await legacy.confirm('device-only');
  assert.equal(legacy.calls[0].input.input.connectionId, target.connectionId);
  assert.equal(legacy.calls[0].input.input.bootId, '');
});
