// Compare distributable resources against reviewed sources; do not touch user data.
import {readFileSync,readdirSync,writeFileSync,existsSync,lstatSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {join,resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import assert from 'node:assert/strict';
import {checkDesktopComponents, desktopComponentIds} from './desktop-component-catalog.mjs';
import {validateBundledP4Firmware} from './desktop-firmware-batch.mjs';
const pc=fileURLToPath(new URL('../',import.meta.url));
const args=process.argv.slice(2);
const option=name=>args[args.indexOf(name)+1];
assert.ok(args.includes('--resources')&&args.includes('--output'),'supply --resources and --output');
const resources=resolve(option('--resources'));
const repositoryRoot=resolve(pc,'..');
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');
function files(dir,prefix='') {
  return readdirSync(dir,{withFileTypes:true}).flatMap(e=>{
    assert.ok(!e.isSymbolicLink(),`unexpected resource symlink: ${prefix}${e.name}`);
    return e.isDirectory()?files(join(dir,e.name),`${prefix}${e.name}/`):[prefix+e.name];
  }).sort();
}
function exactTree(source,dest) {
  assert.ok(existsSync(dest),`missing ${dest}`);
  const names=files(source);assert.deepEqual(files(dest),names,'resource file list differs');
  for(const name of names) assert.equal(sha(readFileSync(join(dest,name))),sha(readFileSync(join(source,name))),`resource differs: ${name}`);
  return names.length;
}
const report={version:JSON.parse(readFileSync(join(pc,'package.json'))).version,components:[],petuiFiles:0,firmware:[],privateFiles:[]};
const desktopIds=desktopComponentIds(repositoryRoot);
checkDesktopComponents(join(resources,'builtin-clawpkgs'), desktopIds);
for(const id of desktopIds) {
  const src=join(pc,'builtin-clawpkgs',id),dst=join(resources,'builtin-clawpkgs',id);
  for(const [location,root] of [['source',src],['installer',dst]]) {
    for(const dir of ['runtime','assets']) {
      const directory=join(root,dir);
      assert.ok(lstatSync(directory,{throwIfNoEntry:false})?.isDirectory(),`missing ${location} component directory: ${id}/${dir}/`);
      assert.ok(files(directory).length,`empty ${location} component directory: ${id}/${dir}/`);
    }
  }
  report.components.push({id,version:JSON.parse(readFileSync(join(src,'component.json'))).version,files:exactTree(src,dst)});
}
assert.equal(report.components.length,desktopIds.length);
report.petuiFiles=exactTree(join(pc,'skills/petui'),join(resources,'skills/petui'));
report.firmware=validateBundledP4Firmware(repositoryRoot,join(resources,'firmware/esp32-p4'),{
  manifest:process.env.PET_MANAGER_OTA_MANIFEST,
  development:args.includes('--development-firmware'),
});
for(const {file,sha256} of report.firmware) {
  assert.equal(sha256,sha(readFileSync(join(pc,'src-tauri/firmware/esp32-p4',file))),`staged firmware differs: ${file}`);
}
for(const name of files(resources)) {
  if(/(^|\/)(\.env($|\.)|id_rsa|id_ed25519|\.internal-build-secrets\.json|__pycache__|\.DS_Store)(\/|$)|\.(p12|pfx|key|pyc)$/i.test(name)) report.privateFiles.push(name);
}
assert.deepEqual(report.privateFiles,[],'unwanted private/build files in package');
report.status='passed';
writeFileSync(resolve(option('--output')),JSON.stringify(report,null,2)+'\n');
console.log(`Verified ${report.components.length} complete components, ${report.petuiFiles} PetUI files and four firmware images.`);
