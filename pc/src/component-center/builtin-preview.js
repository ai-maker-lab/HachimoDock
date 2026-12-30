// Only build-owned resource declarations; never user's runtime data or private saves.
// The cover and installation payload now share the same source of truth.
import {initialApp,appDashboard} from './app-runtime.js';
import {COMPONENT_AUTHORS} from './component-authors.js';
import {DEFAULT_COMPONENT_ORDER} from './library-order.js';
import {keyframeImageEntries} from './keyframe-background.js';
import {builtinFeatureManifest} from './feature-manifest.js';
const manifests=import.meta.glob('../../builtin-clawpkgs/*/component.json',{eager:true,import:'default'});
const runtimes=import.meta.glob('../../builtin-clawpkgs/*/runtime/widget.json',{eager:true,import:'default'});
const bindings=import.meta.glob('../../builtin-clawpkgs/*/buttons.json',{eager:true,import:'default'});
const previews=import.meta.glob('../../builtin-clawpkgs/*/negative-screen.json',{eager:true,import:'default'});
const applications=import.meta.glob('../../builtin-clawpkgs/*/pc/application.json',{eager:true,query:'?component-ui',import:'default'});
const extensions=import.meta.glob('../../builtin-clawpkgs/*/pc/extension.json',{eager:true,import:'default'});
const wasmModules=import.meta.glob('../../builtin-clawpkgs/*/runtime/app.wasm',{query:'?url&no-inline',import:'default'});
const wasmAudio=import.meta.glob('../../builtin-clawpkgs/*/assets/speech.hab',{query:'?url&no-inline',import:'default'});
const covers=import.meta.glob('../../builtin-clawpkgs/*/pc/cover.png',{eager:true,query:'?url',import:'default'});
const images=import.meta.glob('../../builtin-clawpkgs/*/assets/*.png',{eager:true,query:'?url',import:'default'});
export function latestBuiltinPreview(component){
  const root=`../../builtin-clawpkgs/${component.id}`,manifest=manifests[`${root}/component.json`],runtime=runtimes[`${root}/runtime/widget.json`];
  if(!manifest||!runtime)return component;
  const declarations=runtime.surface?.images||runtime.scene?.sprites||[];
  return {...component,
    featureManifest:builtinFeatureManifest(component.id,runtime,applications[`${root}/pc/application.json`],extensions[`${root}/pc/extension.json`]),
    builtin:true,author:COMPONENT_AUTHORS[component.id]||manifest.author||'哈基米',
    wasmPreview:runtime.hachiWasm?{
      sha256:runtime.hachiWasm,canvas:runtime.hachiCanvas,host:runtime.hachiHost,credentials:runtime.hachiCredentials,
      resolveUrl:wasmModules[`${root}/runtime/app.wasm`],
      audioSha256:runtime.hachiAudioSha256,resolveAudioUrl:wasmAudio[`${root}/assets/speech.hab`],
    }:null,
    coverDataUrl:covers[`${root}/pc/cover.png`]||null,
    pcApplication:applications[`${root}/pc/application.json`]||null,
    wasmConfig:runtime.wasmConfig||null,
    pcExtension:extensions[`${root}/pc/extension.json`]||null,
    name:manifest.name,version:manifest.version,kind:manifest.kind,goal:manifest.description,
    runtimeEngine:runtime.engine,gameType:runtime.game?.type||'',scene:runtime.scene||null,
    dataSource:runtime.data?.source||'',mediaSource:runtime.media?.source||'',instrumentSource:runtime.instrument?.source||'',
    mediaSurface:runtime.surface||null,appRuntime:runtime.surface?runtime:null,
    dashboard:runtime.surface?.engine==='p4-app-surface-v1'?appDashboard(runtime,initialApp(runtime)):previews[`${root}/negative-screen.json`]?.dashboard||component.dashboard,
    defaultBindings:bindings[`${root}/buttons.json`]||[],
    sceneSprites:[...declarations.map(im=>({...im,frameWidth:im.frame_width,frameHeight:im.frame_height,dataUrl:images[`${root}/${im.asset}`]})),...(runtime.surface?keyframeImageEntries(runtime.surface.images||[],asset=>images[`${root}/${asset}`]):[])],
  };
}
export function completeBuiltinCatalog(existing) {
  // Only the shared catalog can add a card. UI metadata may outlive a package.
  const descriptions=new Map(existing.map(component=>[component.id,component]));
  return DEFAULT_COMPONENT_ORDER.map(id=>{
    const root='../../builtin-clawpkgs/'+id;
    const manifest=manifests[root+'/component.json'];
    const component=descriptions.get(id) || {
      id,name:manifest?.name || id,kind:manifest?.kind,status:'ready',builtin:true,
      category:id.startsWith('hachimi-')?'哈基米专属':manifest?.kind==='game'?'小游戏':'实用工具',
    };
    if (manifest?.id!==id || !runtimes[root+'/runtime/widget.json'])
      return {...component,valid:false,validationErrors:['内置组件资源不完整，请重新安装客户端。']};
    try{return latestBuiltinPreview(component);}
    catch{return {id:component.id,name:component.name||component.id,kind:component.kind,valid:false,validationErrors:['内置组件预览结构无效，请更新客户端或选择其他来源。'],dashboard:{title:'组件资源待修复'},defaultBindings:[]};}
  });
}
