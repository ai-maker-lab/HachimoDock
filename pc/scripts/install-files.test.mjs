// Exercise the actual update helper with isolated synthetic payloads, never a Windows installation.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, realpathSync, readFileSync, writeFileSync, mkdtempSync, mkdirSync, rmSync, existsSync, symlinkSync, copyFileSync, statSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { tmpdir } from 'node:os';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';

const dir=fileURLToPath(new URL('../src-tauri/installer/windows/',import.meta.url));
const ps=process.env.PET_TEST_POWERSHELL || (process.platform==='win32'?'powershell.exe':'pwsh');
test('Windows installers must not recursively remove the selected folder or force a desktop exit',()=>{
  const cross=readFileSync(new URL('./build-windows-nsis-cross.mjs',import.meta.url),'utf8');
  assert.doesNotMatch(cross,/RMDir\s+\/r/i);
  assert.match(cross,/ApplyPackageFiles Install[\s\S]+InstallReceipt[\s\S]+ApplyPackageFiles Uninstall/);
  const stop=readFileSync(join(dir,'stop-owned-runtimes.ps1'),'utf8');
  assert.doesNotMatch(stop,/taskkill|Stop-Process/i);
  assert.equal(stop.match(/Get-CimInstance/g).length,1);
  assert.match(cross,/MUI_FINISHPAGE_RUN_FUNCTION HachiLaunch/);
  const launch=cross.match(/Function HachiLaunch[\s\S]*?FunctionEnd/)[0];
  assert.match(launch,/-Installing -DesktopOnly[\s\S]*?HachiAppOpen[\s\S]*?InstallLocation[\s\S]*?DisplayVersion[\s\S]*?Exec '/);
  assert.doesNotMatch(launch,/\bAbort\b|\bSetErrorLevel\b/);
  assert.match(stop,/Local\\com\.petmanager\.desktop\.show\./);
  assert.doesNotMatch(stop,/\.Set\(|\.WaitOne\(|\.Reset\(/);
});
// Use the real helpers and file locking. Only the process snapshots and time
// are synthetic, even on Windows. A child script's exit sets LASTEXITCODE.
const processFixture=String.raw`
    $ErrorActionPreference = 'Stop'
    $global:queries = 0
    function Start-Sleep { param($Milliseconds, $Seconds) }
    function Get-CimInstance {
      [CmdletBinding()]param([string]$ClassName, $Filter, $Property, $OperationTimeoutSec)
      if ($ClassName -ne 'Win32_Process') { throw 'Unexpected query' }
      $global:queries++
      $desktop = Join-Path $env:TEST_INSTALL 'Hachimodock.exe'
      $bridge = Join-Path $env:TEST_INSTALL 'bridge/runtime/node.exe'
      $paths = switch ($env:TEST_SCENARIO) {
        'foreign' {
          Join-Path $env:TEST_INSTALL 'another/Hachimodock.exe'
          Join-Path $env:TEST_INSTALL 'another/bridge/runtime/node.exe'
          Join-Path $env:TEST_INSTALL 'Hachimodock-x64-setup.exe'
          Join-Path $env:TEST_INSTALL 'Uninstall.exe'
        }
        'desktop' { $desktop.ToUpperInvariant() }
        'legacy' { Join-Path $env:TEST_INSTALL 'Pet Manager.exe' }
        'bridge' { $bridge }
        'both' { $bridge; $desktop }
        'quitting' { if ($global:queries -eq 1) { $desktop; $bridge } }
        'query-error' { throw "Private failure in $env:TEST_INSTALL" }
      }
      [pscustomobject]@{ExecutablePath=$null}
      foreach ($item in $paths) { [pscustomobject]@{ExecutablePath=$item} }
    }
    $held = $null
    if ($env:TEST_SCENARIO -eq 'locked') {
      $held = [IO.File]::Open((Join-Path $env:TEST_INSTALL 'bridge/runtime/node.exe'),'Open','Read','None')
    } elseif ($env:TEST_SCENARIO -eq 'bridge') {
      $held = [IO.File]::Open((Join-Path $env:TEST_INSTALL 'bridge/runtime/node.exe'),'Open','Read','Read')
    }
    try {
      $LASTEXITCODE = 0
      $options = @{InstallDir=$env:TEST_INSTALL}
      if ($env:TEST_OPERATION) {
        $options.Operation = $env:TEST_OPERATION
        $options.CheckRuntime = $true
        $options.Payload = $env:TEST_PAYLOAD
        if ($env:TEST_FALLBACK) { $options.FallbackDir = $env:TEST_FALLBACK }
        if ($env:TEST_DIGEST) { $options.PayloadDigest = $env:TEST_DIGEST }
        if ($env:TEST_RECEIPT) { $options.Registered = $env:TEST_INSTALL }
        if ($env:TEST_REQUESTED) { $options.InstallDir = $env:TEST_REQUESTED }
        if ($env:TEST_RECEIPT -and $env:TEST_RECEIPT -ne 'legacy') { $options.Receipt = $env:TEST_RECEIPT }
      }
      & $env:TEST_HELPER @options
      # Locked files and untrusted install records may redirect before CIM is reached.
      if (!$global:queries -and $env:TEST_SCENARIO -ne 'locked' -and !$env:TEST_FALLBACK) { exit 99 }
      if ($env:TEST_SCENARIO -eq 'quitting' -and $global:queries -lt 2) { exit 99 }
      exit $LASTEXITCODE
    } finally { if ($held) { $held.Dispose() } }
  `;
function invokeRuntime(app,scenario,transaction){
  const result=spawnSync(ps,['-NoLogo','-NoProfile','-NonInteractive','-Command',processFixture],{
    encoding:'utf8',timeout:15000,
    env:{...process.env,TEST_HELPER:join(dir,'stop-owned-runtimes.ps1'),TEST_INSTALL:app,TEST_SCENARIO:scenario,
      USERPROFILE:join(app,'用户 Fixture'),TEST_REQUESTED:'',
      TEST_OPERATION:'',TEST_RECEIPT:'',TEST_FALLBACK:'',TEST_DIGEST:'',...transaction},
  });
  if(result.error)throw result.error;
  return result;
}
function checkRuntime(app,scenario,expected,transaction={}){
  const result=invokeRuntime(app,scenario,transaction);
  assert.equal(result.status,expected,scenario);
  assert.doesNotMatch(result.stdout+result.stderr,/private install|Private failure|CategoryInfo|FullyQualifiedErrorId/i,scenario);
  return result.stdout.trim();
}
test('runtime preflight waits for owned processes, distinguishes locks and keeps diagnostics private',t=>{
  if(spawnSync(ps,['-NoProfile','-Command','exit 0']).error?.code==='ENOENT')return t.skip('PowerShell unavailable');
  const root=mkdtempSync(join(realpathSync(tmpdir()),'hachi preflight '));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const app=join(root,'private install');
  mkdirSync(join(app,'bridge','runtime'),{recursive:true});
  writeFileSync(join(app,'Hachimodock.exe'),'unchanged');
  writeFileSync(join(app,'bridge','runtime','node.exe'),'unchanged');
  for(const [scenario,expected] of Object.entries({
    foreign:0,desktop:10,legacy:10,bridge:11,both:10,quitting:0,locked:12,'query-error':13,
  })){
    checkRuntime(app,scenario,expected);
  }
  for(const path of ['Hachimodock.exe','bridge/runtime/node.exe'])assert.equal(readFileSync(join(app,path),'utf8'),'unchanged');
});
test('registered updates can retain an identical running Bridge without replacing runtime files',t=>{
  if(spawnSync(ps,['-NoProfile','-Command','exit 0']).error?.code==='ENOENT')return t.skip('PowerShell unavailable');
  const root=mkdtempSync(join(realpathSync(tmpdir()),'hachi transaction '));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const app=join(root,'private install'),payload=join(root,'payload');
  const helper=join(root,'install-files.ps1');
  copyFileSync(join(dir,'install-files.ps1'),helper);
  copyFileSync(join(dir,'stop-owned-runtimes.ps1'),join(root,'pet-manager-stop-owned-runtimes.ps1'));
  assert.doesNotMatch(readFileSync(helper,'utf8'),/taskkill|Stop-Process/i);
  const marker='.hachimodock-install.json',node='bridge/runtime/node.exe';
  const runtime=[node,'bridge/service.js','dsh-bridge/windows-acl.exe','tools/ffmpeg.exe','voice-service/index.js'];
  const compiler='authoring-runtime/compiler.exe';
  const stage=version=>{
    rmSync(payload,{recursive:true,force:true});
    for(const name of runtime){
      mkdirSync(dirname(join(payload,name)),{recursive:true});
      writeFileSync(join(payload,name),'runtime');
    }
    mkdirSync(join(payload,'authoring-runtime'));
    for(const file of ['Hachimodock.exe','Uninstall.exe',compiler])writeFileSync(join(payload,file),version);
  };
  const run=(scenario,expected,receipt='',operation='Install')=>{
    const output=checkRuntime(app,scenario,expected,{
      TEST_OPERATION:operation,TEST_HELPER:helper,TEST_PAYLOAD:payload,TEST_RECEIPT:receipt,
    });
    if(expected===0 && operation==='Install')assert.match(output,/^[A-F0-9]{64}$/);
    else assert.equal(output,'');
    assert.equal(existsSync(join(payload,marker)),false);
    return output;
  };
  stage('v1');
  const first=run('foreign',0);
  const inode=path=>statSync(path,{bigint:true}).ino;
  const original=runtime.map(name=>inode(join(app,name)));
  const receiptFile=join(app,marker),receipt=readFileSync(receiptFile);
  stage('v2');
  rmSync(receiptFile);
  run('bridge',11,'legacy');
  writeFileSync(receiptFile,receipt);
  run('both',10,first);
  run('locked',12,first);
  assert.equal(readFileSync(join(app,'Hachimodock.exe'),'utf8'),'v1');
  assert.deepEqual(readFileSync(receiptFile),receipt);
  // Retry without re-extraction once the desktop exits. The Node handle stays open.
  const second=run('bridge',0,first);
  assert.equal(readFileSync(join(app,'Hachimodock.exe'),'utf8'),'v2');
  assert.equal(readFileSync(join(app,compiler),'utf8'),'v2');
  assert.deepEqual(runtime.map(name=>inode(join(app,name))),original);
  for(const name of runtime)assert.equal(readFileSync(join(payload,name),'utf8'),'runtime');

  stage('v3');
  const extra=join(payload,'bridge/extra.js');
  writeFileSync(extra,'new');run('bridge',11,second);rmSync(extra);
  const removed=join(payload,'tools/ffmpeg.exe');
  rmSync(removed);run('bridge',11,second);writeFileSync(removed,'runtime');
  const changed=join(payload,'dsh-bridge/windows-acl.exe');
  writeFileSync(changed,'new acl');run('bridge',11,second);writeFileSync(changed,'runtime');
  writeFileSync(join(payload,node),'next node');
  run('bridge',11,second);
  assert.equal(readFileSync(join(app,node),'utf8'),'runtime');
  assert.equal(readFileSync(join(app,'Hachimodock.exe'),'utf8'),'v2');
  // Retry the same payload with no owned process left. Uninstall always checks Node.
  const third=run('foreign',0,second);
  assert.equal(readFileSync(join(app,node),'utf8'),'next node');
  run('bridge',11,third,'Uninstall');
  assert.equal(readFileSync(join(app,'Hachimodock.exe'),'utf8'),'v3');
  run('foreign',0,third,'Uninstall');
  assert.equal(existsSync(join(app,node)),false);
});
test('package file transactions preserve unrelated and edited data and reject links',t=>{
  const root=mkdtempSync(join(realpathSync(tmpdir()),'hachi file test '));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const app=join(root,'app'),payload=join(root,'payload');
  const run=(operation,receipt='',expect=true)=>{
    const p=spawnSync(ps,['-NoProfile','-NonInteractive','-File',join(dir,'install-files.ps1'),'-InstallDir',app,'-Operation',operation,'-Payload',payload,...receipt==='legacy'?['-Registered',app]:receipt?['-Registered',app,'-Receipt',receipt]:[]],{encoding:'utf8'});
    if(p.error)throw p.error;
    if(expect)assert.equal(p.status,0,p.stderr+p.stdout);else assert.notEqual(p.status,0);
    return p.stdout.trim();
  };
  if(spawnSync(ps,['-NoProfile','-Command','exit 0']).error?.code==='ENOENT')return t.skip('PowerShell unavailable');
  const stage=version=>{
    rmSync(payload,{recursive:true,force:true});
    mkdirSync(join(payload,'bridge/runtime'),{recursive:true});
    for(const f of ['Hachimodock.exe','Uninstall.exe','bridge/runtime/node.exe','help.txt'])writeFileSync(join(payload,f),version);
  };
  stage('v1');
  mkdirSync(app);const user=join(app,'user.txt');
  writeFileSync(user,'keep');run('Install','',false);
  assert.equal(readFileSync(user,'utf8'),'keep');rmSync(user);
  const first=run('Install');assert.match(first,/^[A-F0-9]{64}$/);
  writeFileSync(user,'keep');stage('v2');
  run('Install','not-the-receipt',false);
  if(process.platform!=='win32'){
    symlinkSync(root,join(app,'extra'));
    mkdirSync(join(payload,'extra'));writeFileSync(join(payload,'extra','stray'),'new');
    run('Install',first,false);assert.equal(existsSync(join(root,'stray')),false);
    rmSync(join(app,'extra'));stage('v2');
  }
  // A file blocking the creation of a new subdirectory forces a mid-update failure.
  writeFileSync(join(app,'blocked'),'keep');
  mkdirSync(join(payload,'blocked'));writeFileSync(join(payload,'blocked','a'),'new');
  run('Install',first,false);
  assert.equal(readFileSync(join(app,'Hachimodock.exe'),'utf8'),'v1');
  assert.ok(!readdirSync(app).some(name=>name.startsWith('.rollback-')));
  rmSync(join(payload,'blocked'),{recursive:true});stage('v2');
  const next=run('Install',first);
  assert.equal(readFileSync(join(app,'Hachimodock.exe'),'utf8'),'v2');
  writeFileSync(join(app,'help.txt'),'edited');
  run('Uninstall',next);
  assert.equal(existsSync(join(app,'Hachimodock.exe')),false);
  assert.equal(readFileSync(user,'utf8'),'keep');
  assert.equal(readFileSync(join(app,'help.txt'),'utf8'),'edited');
  assert.equal(readFileSync(join(app,'blocked'),'utf8'),'keep');
  // Simulate an older registered app with no receipt and an edited path.
  mkdirSync(join(app,'bridge/runtime'),{recursive:true});
  for(const f of ['Hachimodock.exe','Uninstall.exe','bridge/runtime/node.exe'])writeFileSync(join(app,f),'v2');
  stage('v3');
  const upgraded=run('Install','legacy');
  const archive=join(app,readdirSync(app).find(n=>n.startsWith('.legacy-backup-')));
  assert.equal(readFileSync(join(app,'Hachimodock.exe'),'utf8'),'v3');
  run('Uninstall',upgraded);
  assert.equal(readFileSync(join(archive,'help.txt'),'utf8'),'edited');
  assert.equal(readFileSync(user,'utf8'),'keep');
});
test('fallback installs a complete independent copy and never overwrites a blocked or unknown installation',t=>{
  if(spawnSync(ps,['-NoProfile','-Command','exit 0']).error?.code==='ENOENT')return t.skip('PowerShell unavailable');
  const root=mkdtempSync(join(realpathSync(tmpdir()),'hachi fallback '));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const helper=join(root,'install-files.ps1'),payload=join(root,'payload'),app=join(root,'private install');
  copyFileSync(join(dir,'install-files.ps1'),helper);
  copyFileSync(join(dir,'stop-owned-runtimes.ps1'),join(root,'pet-manager-stop-owned-runtimes.ps1'));
  const marker='.hachimodock-install.json',node='bridge/runtime/node.exe';
  const sha=data=>createHash('sha256').update(data).digest('hex').toUpperCase();
  const snapshot=folder=>readdirSync(folder,{recursive:true}).sort().map(name=>{
    const file=join(folder,name),stat=statSync(file,{bigint:true});
    return [name,stat.ino,stat.isFile()?sha(readFileSync(file)):null];
  });
  const stage=(version,bridge='v1')=>{
    rmSync(payload,{recursive:true,force:true});
    const files={'Hachimodock.exe':version,'Uninstall.exe':version,[node]:'node',
      'bridge/service.js':bridge,'tools/ffmpeg.exe':'tool','authoring-runtime/compiler.exe':version};
    for(const [name,content] of Object.entries(files)){
      mkdirSync(dirname(join(payload,name)),{recursive:true});
      writeFileSync(join(payload,name),content);
    }
    return files;
  };
  const run=(target,fallback,scenario,receipt='',operation='Install')=>invokeRuntime(target,scenario,{
    TEST_HELPER:helper,TEST_OPERATION:operation,TEST_PAYLOAD:payload,TEST_RECEIPT:receipt,TEST_FALLBACK:fallback,
  });
  const installed=(result,target,files,redirected=false)=>{
    assert.equal(result.status,0,result.stderr);
    assert.equal(result.stderr,'');
    const record=readFileSync(join(target,marker)),digest=sha(record);
    assert.equal(result.stdout,(redirected?'F:':'')+digest);
    const hashes={};
    for(const [name,content] of Object.entries(files)){
      assert.equal(readFileSync(join(target,name),'utf8'),content);
      hashes[name]=sha(content);
    }
    assert.deepEqual(JSON.parse(record).files,hashes);
    return digest;
  };
  const unused=join(root,'unused');
  // A missing or empty destination has no existing application to protect.
  let files=stage('v1');
  const first=installed(run(app,unused,'query-error'),app,files);
  const empty=join(root,'empty');
  mkdirSync(empty);
  files=stage('v1');
  installed(run(empty,unused,'query-error'),empty,files);
  files=stage('v2');
  const receipt=installed(run(app,unused,'foreign',first),app,files);
  assert.equal(existsSync(unused),false);
  writeFileSync(join(app,'user.txt'),'private data');
  const redirect=(target,name,scenario,registration)=>{
    const old=snapshot(target),fallback=join(root,'new '+name);
    const next=stage('v3',scenario==='bridge'?'changed':'v1');
    installed(run(target,fallback,scenario,registration),fallback,next,true);
    assert.deepEqual(snapshot(target),old,name);
    assert.equal(existsSync(join(fallback,'user.txt')),false);
  };
  // A second executable activates the existing tray owner and immediately exits.
  // Even with -FallbackDir enabled this must be Retry/Cancel, never success.
  stage('v3');
  const whileOpen=snapshot(app),chosen=join(root,'chosen separately');
  for(const [scenario,target] of [['desktop',''],['both',''],['legacy',''],['desktop',chosen]]){
    assert.equal(checkRuntime(app,scenario,10,{
      TEST_HELPER:helper,TEST_OPERATION:'Install',TEST_PAYLOAD:payload,
      TEST_RECEIPT:receipt,TEST_FALLBACK:unused,TEST_REQUESTED:target,
    }),'');
    assert.deepEqual(snapshot(app),whileOpen);
    assert.equal(existsSync(unused),false);
    assert.equal(existsSync(chosen),false);
  }
  for(const scenario of ['bridge','locked','query-error'])redirect(app,scenario,scenario,receipt);
  // Fail after moving the originals. A retry needs every extracted byte,
  // including those already copied before the directory conflict.
  const blocked=join(app,'blocked');
  writeFileSync(blocked,'user content');
  const before=snapshot(app),other=join(root,'after rollback');
  const update=stage('v4');
  mkdirSync(join(payload,'blocked'));
  update['blocked/new']='new';
  writeFileSync(join(payload,'blocked/new'),'new');
  const identity=sha(Object.keys(update).filter(k=>k!=='Uninstall.exe').sort()
    .map(k=>sha(update[k])+'  '+k).join('\n'));
  const withDigest=digest=>invokeRuntime(app,'foreign',{
    TEST_HELPER:helper,TEST_OPERATION:'Install',TEST_PAYLOAD:payload,TEST_RECEIPT:receipt,
    TEST_FALLBACK:other,TEST_DIGEST:digest,
  });
  assert.notEqual(withDigest('0'.repeat(64)).status,0);
  assert.equal(existsSync(other),false);
  assert.deepEqual(snapshot(app),before);
  installed(withDigest(identity),other,update,true);
  assert.deepEqual(snapshot(app),before);
  const original=snapshot(app);
  const uninstall=run(app,unused,'desktop',receipt,'Uninstall');
  assert.notEqual(uninstall.status,0);
  assert.equal(existsSync(unused),false);
  assert.deepEqual(snapshot(app),original);

  const occupied=join(root,'occupied'),existing=join(root,'existing'),linked=join(root,'linked');
  mkdirSync(existing);
  mkdirSync(occupied);
  writeFileSync(join(occupied,'user.txt'),'do not replace');
  symlinkSync(occupied,linked,process.platform==='win32'?'junction':'dir');
  const untouched=snapshot(occupied);
  for(const invalid of [existing,occupied,join(app,'nested'),linked,join(linked,'new')]){
    stage('v4');
    const rejected=run(app,invalid,'query-error',receipt);
    assert.notEqual(rejected.status,0,invalid);
    assert.deepEqual(snapshot(app),original);
    assert.deepEqual(snapshot(occupied),untouched);
    assert.deepEqual(readdirSync(existing),[]);
  }
  writeFileSync(join(app,marker),'damaged install record');
  const blockedUpdate=run(app,unused,'desktop',receipt);
  assert.equal(blockedUpdate.status,10);
  assert.equal(existsSync(unused),false);
  redirect(app,'damaged','foreign',receipt);
  redirect(occupied,'unknown','foreign','');
});
test('a tray owner from another installation blocks an empty destination until it exits',t=>{
  if(spawnSync(ps,['-NoProfile','-Command','exit 0']).error?.code==='ENOENT')return t.skip('PowerShell unavailable');
  const root=mkdtempSync(join(realpathSync(tmpdir()),'hachi tray '));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const app=join(root,'app'),payload=join(root,'payload'),fallback=join(root,'fallback');
  const helper=join(root,'install-files.ps1');
  copyFileSync(join(dir,'install-files.ps1'),helper);
  mkdirSync(join(payload,'bridge/runtime'),{recursive:true});
  for(const name of ['Hachimodock.exe','Uninstall.exe','bridge/runtime/node.exe'])writeFileSync(join(payload,name),'new');
  // Only substitute the Windows API on this host. Check the same event name
  // as the Rust single-instance code, without waking a real user session.
  const profile=join(app,'用户 Fixture').toLowerCase();
  const id=createHash('sha256').update(profile).digest('hex');
  const stop=readFileSync(join(dir,'stop-owned-runtimes.ps1'),'utf8')
    .replace('[Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or ','')
    .replace('[Threading.EventWaitHandle]::TryOpenExisting($name,[ref]$signal)',
      "($name -ceq 'Local\\com.petmanager.desktop.show."+id+"' -and $env:TEST_SCENARIO -eq 'tray')");
  writeFileSync(join(root,'pet-manager-stop-owned-runtimes.ps1'),stop);
  const transaction={TEST_HELPER:helper,TEST_OPERATION:'Install',TEST_PAYLOAD:payload,TEST_FALLBACK:fallback};
  checkRuntime(app,'tray',10,transaction);
  assert.equal(existsSync(app),false);
  assert.equal(existsSync(fallback),false);
  checkRuntime(app,'foreign',0,transaction);
  assert.equal(readFileSync(join(app,'Hachimodock.exe'),'utf8'),'new');
});
test('side-by-side installs only retarget owned login commands and preserve the Windows Startup filename',t=>{
  if(spawnSync(ps,['-NoProfile','-Command','exit 0']).error?.code==='ENOENT')return t.skip('PowerShell unavailable');
  const root=mkdtempSync(join(realpathSync(tmpdir()),'hachi login '));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const old=join(root,"旧目录's 100% ! &"), next=join(root,'新目录 %TEST% & !');
  const startup=join(root,'Microsoft','Windows','Start Menu','Programs','Startup','Pet Manager Status Bridge.cmd');
  const launcher=join(root,'.claw-pet','run-status-bridge.ps1');
  const command=(base,name='Hachimodock.exe')=>'@echo off\r\nsetlocal DisableDelayedExpansion\r\nchcp 65001 >nul\r\nstart "" "'+join(base,name).replaceAll('%','%%')+'" --bridge-login\r\n';
  const run=(from=old,to=next,ok=true)=>{
    const p=spawnSync(ps,['-NoLogo','-NoProfile','-NonInteractive','-ExecutionPolicy','Bypass','-File',
      join(dir,'remove-login.ps1'),'-InstallDir',from,...(to?['-ReplacementDir',to]:[])],
      {encoding:'utf8',timeout:15000,env:{...process.env,APPDATA:root,USERPROFILE:root,HOME:root}});
    if(p.error)throw p.error;
    if(ok)assert.equal(p.status,0,p.stderr+p.stdout);else assert.notEqual(p.status,0);
  };
  for(const base of [old,next]){mkdirSync(base);writeFileSync(join(base,'Hachimodock.exe'),'test fixture');}
  run();
  assert.equal(existsSync(dirname(startup)),false);
  mkdirSync(dirname(startup),{recursive:true});
  const contents=()=>readFileSync(startup,'utf8');
  for(const name of ['Hachimodock.exe','HachimiDock.exe','Pet Manager.exe','pet-manager-tauri.exe']){
    writeFileSync(startup,command(old,name));
    run();
    assert.equal(contents(),command(next));
  }
  const original=statSync(startup,{bigint:true});
  run();
  run(next,next);
  run(old,null);
  assert.equal(contents(),command(next));
  assert.equal(statSync(startup,{bigint:true}).ino,original.ino);
  run(next,null);
  assert.equal(existsSync(startup),false);
  const legacy='@echo off\r\nstart "" /min powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "'+launcher+'"\r\n';
  const nodePath="$nodePath = '"+join(old,'bridge','runtime','node.exe').replaceAll("'","''")+"'\r\n";
  const managed="$env:PET_MANAGER_MANAGED_BRIDGE = '1'\r\n";
  mkdirSync(dirname(launcher));
  writeFileSync(startup,legacy);
  for(const partial of [nodePath,managed]){
    writeFileSync(launcher,partial);
    run();assert.equal(contents(),legacy);
  }
  writeFileSync(launcher,nodePath+managed);
  run();assert.equal(contents(),command(next));
  assert.equal(readFileSync(launcher,'utf8'),nodePath+managed);
  writeFileSync(startup,legacy);run(old,null);
  assert.equal(existsSync(startup),false);
  for(const custom of [command(root),command(old)+'rem edited\r\n','\ufeff'+command(old)]){
    writeFileSync(startup,custom);
    run();run(old,null);
    assert.equal(contents(),custom);
  }
  writeFileSync(startup,command(old));
  run(old,join(root,'missing'),false);
  assert.equal(contents(),command(old));
  if(process.platform!=='win32'){
    const other=join(root,'other.cmd');
    writeFileSync(other,command(old));rmSync(startup);symlinkSync(other,startup);
    run();run(old,null);
    assert.equal(contents(),command(old));
    assert.equal(readFileSync(other,'utf8'),command(old));
  }
  assert.deepEqual(readdirSync(dirname(startup)),['Pet Manager Status Bridge.cmd']);
});
