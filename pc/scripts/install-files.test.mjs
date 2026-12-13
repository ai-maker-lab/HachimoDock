// Exercise the actual update helper with isolated synthetic payloads, never a Windows installation.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, realpathSync, readFileSync, writeFileSync, mkdtempSync, mkdirSync, rmSync, existsSync, symlinkSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { spawnSync } from 'node:child_process';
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
