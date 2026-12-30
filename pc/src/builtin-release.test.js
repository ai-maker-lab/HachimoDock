import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';

// All inputs are isolated synthetic files; no installed app or user data is read.
function fixture(run) {
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'builtin-release-test-'));
  const write=(file,value)=>{
    fs.mkdirSync(path.dirname(file),{recursive:true});
    fs.writeFileSync(file,typeof value==='string'||Buffer.isBuffer(value)?value:JSON.stringify(value));
  };
  const ids=['yuzu-onsen','decision-capsule','answer-book'];
  const source=path.join(root,'source'),resources=path.join(root,'resources');
  const script=path.join(source,'pc/scripts/verify-builtin-release.mjs');
  for(const name of ['verify-builtin-release','desktop-component-catalog','desktop-firmware-batch','sync-local-delights-builtins']){
    write(path.join(source,`pc/scripts/${name}.mjs`),fs.readFileSync(new URL(`../scripts/${name}.mjs`,import.meta.url)));
  }
  write(path.join(source,'pc/package.json'),{version:'0.0.0'});
  write(path.join(source,'firmware/factory-config.json'),{components:{ids:[...ids,'factory-only'],firmwareOnlyIds:['factory-only']}});
  for(const id of ids)for(const prefix of [path.join(source,'pc'),resources]){
    write(path.join(prefix,'builtin-clawpkgs',id,'component.json'),{id,version:'1.0.0'});
    write(path.join(prefix,'builtin-clawpkgs',id,'runtime/widget.json'),{});
    write(path.join(prefix,'builtin-clawpkgs',id,'assets/.keep'),'');
  }
  for(const prefix of [path.join(source,'pc'),resources])
    write(path.join(prefix,'skills/petui/SKILL.md'),'Synthetic fixture only.');
  const profiles=[], images=[];
  for(const board of ['wifi6','pico'])for(const chip of ['v1','v3']){
    const version=`0.7.152-p4-r362-${board}`;
    const file=board==='pico'?`firmware-pico-${chip}.bin`:chip==='v1'?'firmware.bin':'firmware-v3.bin';
    profiles.push(`[env:esp32_p4_${board==='pico'?'pico':'wifi6_system_settings'}_${chip}]\ncustom_p4_project_version = ${version}`);
    const bytes=Buffer.alloc(400);
    bytes[0]=0xe9;
    bytes.writeUInt16LE(18,12);
    bytes.writeUInt16LE(chip==='v1'?1:300,15);
    bytes.writeUInt16LE(chip==='v1'?199:399,17);
    bytes.writeUInt32LE(0xabcd5432,32);
    bytes.write(version,48);
    bytes.write('pet_manager_p4_runtime',80);
    bytes.write(version+'+123456789abc',200);
    images.push({file,version,bytes});
  }
  write(path.join(source,'firmware/platformio.ini'),profiles.join('\n'));
  function stage(){
    const receipt=images.map(({file,version,bytes})=>{
      for(const prefix of [path.join(source,'pc/src-tauri'),resources])
        write(path.join(prefix,'firmware/esp32-p4',file),bytes);
      return {file,version,bytes:bytes.length,sha256:createHash('sha256').update(bytes).digest('hex')};
    });
    write(path.join(source,'pc/src-tauri/firmware/esp32-p4-manifest.json'),receipt);
  }
  stage();
  const output=path.join(root,'report.json');
  const env={...process.env};
  delete env.PET_MANAGER_OTA_MANIFEST;
  const verify=()=>spawnSync(process.execPath,[script,'--resources',resources,'--output',output],{encoding:'utf8',env});
  try {run({root,resources,write,verify,images,stage,output});} finally {fs.rmSync(root,{recursive:true,force:true});}
}

test('release verifier uses canonical desktop order and validates the four OTA images',()=>fixture(({verify,output,images})=>{
  const result=verify();assert.equal(result.status,0,result.stderr);
  assert.match(result.stdout,/Verified 3 complete components/);
  const report=JSON.parse(fs.readFileSync(output));
  assert.deepEqual(report.components.map(x=>x.id),['yuzu-onsen','decision-capsule','answer-book']);
  assert.deepEqual(report.firmware.map(x=>[x.file,x.version]),images.map(x=>[x.file,x.version]));
}));
test('release verifier rejects wrong board, revision and stale versions even with matching file hashes',()=>fixture(({verify,images,stage})=>{
  const original=images[3].bytes;
  for(const [bytes,error] of [[images[1].bytes,/固件版本/],[images[2].bytes,/芯片范围/]]){
    images[3].bytes=bytes;stage();
    const result=verify();assert.notEqual(result.status,0);assert.match(result.stderr,error);
  }
  images[3].bytes=original;
  original.write('0.7.151-p4-r361-pico',48);
  original.write(images[3].version,320);
  stage();
  const result=verify();assert.notEqual(result.status,0);assert.match(result.stderr,/固件版本/);
}));
test('local-delights sync leaves optional components out of the built-in tree',()=>fixture(({root,write})=>{
  const pc=path.join(root,'source/pc');
  for(const id of ['answer-book','decision-capsule','hope-train']){
    const src=path.join(pc,'community-components/local-delights',id);
    write(path.join(src,'component.json'),{id,version:'1.0.0'});
    write(path.join(src,'runtime/widget.json'),{});
    write(path.join(src,'assets/.keep'),'');
  }
  const optional=path.join(pc,'optional-clawpkgs/hope-train/component.json');
  write(optional,'optional copy');
  const sync=(...args)=>spawnSync(process.execPath,[path.join(pc,'scripts/sync-local-delights-builtins.mjs'),...args],{encoding:'utf8'});
  const run=sync();assert.equal(run.status,0,run.stderr);
  assert.equal(fs.readFileSync(optional,'utf8'),'optional copy');
  assert.equal(fs.existsSync(path.join(pc,'builtin-clawpkgs/hope-train')),false);
  write(path.join(pc,'builtin-clawpkgs/hope-train/component.json'),{id:'hope-train'});
  const stale=sync('--check');assert.notEqual(stale.status,0);assert.match(stale.stderr,/bundled component list differs/);
}));
test('release verifier rejects an extra bundled component',()=>fixture(({resources,write,verify})=>{
  write(path.join(resources,'builtin-clawpkgs','unexpected','component.json'),{});
  const result=verify();assert.notEqual(result.status,0);assert.match(result.stderr,/bundled component list differs/);
}));
test('release verifier rejects loose files in the component root',()=>fixture(({resources,write,verify})=>{
  write(path.join(resources,'builtin-clawpkgs','unexpected.txt'),'fixture');
  const result=verify();assert.notEqual(result.status,0);assert.match(result.stderr,/unexpected file or symlink/);
}));
test('release verifier rejects a missing packaged component',()=>fixture(({resources,verify})=>{
  fs.rmSync(path.join(resources,'builtin-clawpkgs','answer-book'),{recursive:true});
  const result=verify();assert.notEqual(result.status,0);assert.match(result.stderr,/bundled component list differs/);
}));
test('release verifier names the component whose assets directory is empty or missing',()=>fixture(({root,resources,verify})=>{
  const sourceAssets=path.join(root,'source','pc','builtin-clawpkgs','answer-book','assets');
  const packagedAssets=path.join(resources,'builtin-clawpkgs','answer-book','assets');
  fs.unlinkSync(path.join(sourceAssets,'.keep'));
  fs.unlinkSync(path.join(packagedAssets,'.keep'));
  let result=verify();
  assert.notEqual(result.status,0);
  assert.match(result.stderr,/empty source component directory: answer-book\/assets\//);
  fs.writeFileSync(path.join(sourceAssets,'.keep'),'');
  fs.rmdirSync(packagedAssets);
  result=verify();
  assert.notEqual(result.status,0);
  assert.match(result.stderr,/missing installer component directory: answer-book\/assets\//);
}));
