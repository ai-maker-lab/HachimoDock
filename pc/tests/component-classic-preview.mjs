// Bundle the real details dialog and WASM in memory. No server, device or IPC.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {fileURLToPath} from "node:url";
import {build} from "esbuild";
import {webkit} from "playwright";

const src = fileURLToPath(new URL("../src", import.meta.url));
const bundle = await build({
  stdin:{resolveDir:src, loader:"jsx", contents:
    "import React from 'react'; import {createRoot} from 'react-dom/client';" +
    "import Modal from './component-center/ComponentPreviewModal.jsx'; import './styles.css';" +
    "const root = createRoot(document.getElementById('root'));" +
    "window.openGame = (props) => root.render(<Modal {...props} onClose={() => root.render(null)}/>);"},
  external:["virtual:p4-wasm-font"], bundle:true, format:"iife", write:false, outdir:"test-dist",
  loader:{".wasm":"dataurl",".svg":"dataurl",".png":"dataurl",".woff2":"dataurl",".webp":"dataurl"},
  define:{"import.meta.env.DEV":"false"},
});
const browser = await webkit.launch({headless:true});
try {
  const page = await browser.newPage({offline:true,viewport:{width:1050,height:800}});
  page.setDefaultTimeout(10000);
  const errors = [];
  page.on("pageerror", error => {errors.push(error.message);console.error(error.message);});
  await page.setContent('<div id="root"></div>',{waitUntil:"domcontentloaded",timeout:20000});
  for(const file of bundle.outputFiles) {
    if(file.path.endsWith(".css")) await page.addStyleTag({content:file.text});
    else await page.addScriptTag({content:file.text});
  }
  const read = (name,id="inkline-gomoku") => JSON.parse(readFileSync(new URL("../builtin-clawpkgs/"+id+"/"+name,import.meta.url)));
  const runtime = read("runtime/widget.json");
  const bindings = read("buttons.json");
  const component = {id:"preview-fixture",name:"试玩",kind:"game",mediaSurface:runtime.surface,
    appRuntime:runtime,defaultBindings:bindings,sceneSprites:[]};
  const open = async (props={}) => {
    await page.evaluate(p => window.openGame(p), {component,kind:"game",bindings,...props});
    await page.locator(".classic-preview__screen[tabindex='0']").waitFor();
  };
  const board = page.locator(".classic-preview__screen");
  const controls = page.locator(".classic-preview__controls button");
  const cursor = board.locator('[data-content-view="game"] rect[stroke]');
  const stones = board.locator('[data-content-view="game"] circle');
  const labels = () => board.locator("[data-label]").evaluateAll(nodes=>nodes.map(n=>n.dataset.label));
  await open();
  assert.equal(await controls.count(),bindings.length);
  const initial = await labels();
  await page.keyboard.press("z");
  assert.deepEqual(await labels(),initial);
  await controls.filter({hasText:"开局"}).click();
  assert.notDeepEqual(await labels(),initial);
  await board.click({position:{x:45,y:95}});
  assert(await board.evaluate(e=>e===document.activeElement));
  const x = await cursor.getAttribute("x");
  await page.keyboard.press("Meta+ArrowLeft");
  assert.equal(await cursor.getAttribute("x"),x);
  await page.keyboard.press("ArrowLeft");
  assert.notEqual(await cursor.getAttribute("x"),x);
  await page.keyboard.press("Space");
  await stones.nth(5).waitFor();
  await controls.filter({hasText:"撤回"}).click();
  assert.equal(await stones.count(),0);
  await page.keyboard.press("Escape");
  await board.waitFor({state:"detached"});
  await open({bindings:bindings.map(b=>b.event==="button.sw1.short_press"?{...b,event:"button.sw3.short_press"}:b),
              reservedEvents:["button.sw2.short_press"]});
  const reset = initial.map(label=>label==="SW1"?"SW3":label);
  assert.deepEqual(await labels(),reset);
  assert.equal(await controls.count(),bindings.length-1);
  await board.focus();
  await page.keyboard.press("z");
  assert.deepEqual(await labels(),reset);
  await page.keyboard.press("c");
  assert.notDeepEqual(await labels(),reset);
  for(const id of ["snake-turn","block-combo","flappy-bird"]) {
    await page.keyboard.press("Escape");
    await board.waitFor({state:"detached"});
    const appRuntime = read("runtime/widget.json",id);
    const buttons = read("buttons.json",id);
    await open({component:{...component, appRuntime, mediaSurface:appRuntime.surface,defaultBindings:buttons},bindings:buttons});
    assert.equal(await controls.count(),buttons.length);
    const before = await labels();
    await board.focus();
    await page.keyboard.press("z");
    assert.notDeepEqual(await labels(),before);
    console.log("PASS",id,"declared controls",buttons.length,"and start");
  }
  assert.deepEqual(errors,[]);
  console.log("PASS WebKit details → six controls → focus/shortcut guards → move → place → response → undo → Escape → fresh game → remapped and reserved events");
} finally {
  await browser.close();
}
