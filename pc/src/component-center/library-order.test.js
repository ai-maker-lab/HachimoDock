/**
 * [Input] library-order.js component creation-time helpers.
 * [Output] Node regression coverage for mixed builtin/custom newest-first ordering and stable ties.
 * [Pos] test node in pc/src/component-center
 * [Sync] If this file changes, update `pc/src/component-center/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import {
  componentCreatedAtMs,
  sortComponentsByCreatedAt,
  mergeComponentCatalog,
  isComponentVisible,
  legacyAudioInstallBlockedReason,
  componentInstallBlockedReason,
  isWithdrawnComponent,
  DEFAULT_COMPONENT_ORDER,
  sortComponentsByDefaultOrder,
} from "./library-order.js";
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { readdirSync } from "node:fs";

test('promoted local-delights revisions use builtin placement, not recent-install placement',()=>{
  const center=readFileSync(new URL('../ComponentCenter.jsx',import.meta.url),'utf8');
  for(const id of ['decision-capsule','answer-book','hope-train']) {
    const root=new URL(`../../builtin-clawpkgs/${id}/`,import.meta.url);
    const list=(dir,prefix='')=>readdirSync(dir,{withFileTypes:true}).flatMap(e=>e.isDirectory()?list(new URL(`${e.name}/`,dir),`${prefix}${e.name}/`):[`${prefix}${e.name}`]);
    const hash=createHash('sha256');
    for(const file of list(root).sort()) hash.update(file).update('\0').update(readFileSync(new URL(file,root))).update('\0');
    assert.ok(center.includes(`"${hash.digest('hex').slice(0,16)}"`),`${id}: update the exact promoted revision when changing the builtin`);
  }
});

test("release hides builtin and already-installed music without deleting records", () => {
  const source = [{id:"stock-watchlist"}, {id:"music-player"}, {id:"wooden-fish"}];
  assert.deepEqual(mergeComponentCatalog([], source).map(x => x.id), ["wooden-fish", "stock-watchlist"]);
  assert.deepEqual(mergeComponentCatalog([{id:"music-player"}], source).map(x => x.id), ["wooden-fish", "stock-watchlist"]);
  assert.equal(source.length, 3);
  assert.equal(isComponentVisible({id:"custom-player", mediaSource:"audio.player"}), false);
  const imported = {id:"local_lyrics_player", isLocal:true, mediaSource:"audio.player"};
  assert.equal(isComponentVisible(imported), true);
  assert.ok(mergeComponentCatalog([imported], source).some(item => item.id === imported.id));
  assert.match(legacyAudioInstallBlockedReason(imported), /audio\.player/);
  assert.equal(legacyAudioInstallBlockedReason({id:"bridge-player"}), "");
  assert.equal(isComponentVisible({id:"upcoming-todos"}), false);
  const center=readFileSync(new URL("../ComponentCenter.jsx", import.meta.url),"utf8");
  assert.ok(center.includes("isComponentVisible(activeComponentRecord)"));
  assert.ok(center.includes("isComponentVisible(item) && !catalogIds.has(item.id)"));
});

test("USB preflight checks the declared service requirements against the current board", () => {
  const component = {syncRequirements:{usbCapabilities:{
    widgetServiceBridge:"p4-service-bridge-v1",
    widgetHostCollection:"p4-host-collection-v1",
  }}};
  assert.match(componentInstallBlockedReason(component, {}), /连接 USB/);
  const board = {connected:true, boardDeviceId:"p4-a", capabilities:{widgetServiceBridge:true}};
  assert.match(componentInstallBlockedReason(component, board), /widgetServiceBridge=.*widgetHostCollection=/);
  board.capabilities = {...component.syncRequirements.usbCapabilities};
  assert.equal(componentInstallBlockedReason(component, board), "");
  assert.equal(componentInstallBlockedReason({id:"ordinary"}, {}), "");
});

test("credential packages require their own exact firmware capability and only suggest upgrading", () => {
  const modes = [
    {widgetCredentialStore: "component-vault-v1"},
    {widgetLocalCredentials: "component-credentials-local-v1"},
    {widgetComponentCredentials: "component-credentials-secure-v1"},
    {widgetSessionCredentials: "component-credentials-boot-v1"},
  ];
  for (const mode of modes) {
    const component = {syncRequirements: {usbCapabilities: mode}};
    const check = capabilities => componentInstallBlockedReason(component, {connected:true, boardDeviceId:"p4-a", capabilities});
    const [key] = Object.keys(mode);
    assert.equal(check(mode), "");
    for (const caps of [{}, {[key]: true}, {[key]: "unknown"}, ...modes.filter(other => other !== mode)]) {
      assert.equal(check(caps), "当前固件不支持此组件需要的凭据保存方式，请升级设备固件。");
    }
  }
});

test("PC and firmware share the curated default component order", () => {
  const factory = JSON.parse(readFileSync(new URL("../../../firmware/factory-config.json", import.meta.url)));
  const firstEntries=["city-radio", "inkline-gomoku", "wooden-fish", "stock-watchlist", "wasm-piano", "cozy-pop-stars", "xiangqi", "snake-turn"];
  assert.deepEqual(DEFAULT_COMPONENT_ORDER.slice(0,firstEntries.length),firstEntries);
  assert.deepEqual(factory.components.ids.filter(id => !factory.components.firmwareOnlyIds.includes(id)), DEFAULT_COMPONENT_ORDER);
  assert.deepEqual(factory.components.firmwareOnlyIds, []);
  assert.ok(!DEFAULT_COMPONENT_ORDER.includes('bloomfrog_companion'));
  assert.equal(isComponentVisible({id:'bloomfrog_companion'}), true);
  assert.equal(new Set(DEFAULT_COMPONENT_ORDER).size,27);
  assert.deepEqual(DEFAULT_COMPONENT_ORDER.slice(-3), ['decision-capsule','answer-book','hope-train']);
  assert.equal(factory.components.defaultActiveId,'city-radio');
  for (const id of ['music-player','daily-news','hachimi-travel','hachimi-weather','daily-almanac','hachimi-home','hachimi-garden','hachimi-break']) {
    assert.ok(!factory.components.ids.includes(id), id);
    if (id !== 'music-player') assert.equal(isComponentVisible({id}), true);
  }
  const items=[{id:'custom-b'},...firstEntries.toReversed().map(id=>({id})),{id:'custom-a'}];
  const snapshot=[...items];
  assert.deepEqual(sortComponentsByDefaultOrder(items).map(x=>x.id),[...firstEntries,'custom-b','custom-a']);
  assert.deepEqual(items,snapshot);
  const newerGomoku = {id:'inkline-gomoku', version:'2.0.0'};
  const mixed = mergeComponentCatalog([{id:'custom-b'}, newerGomoku, {id:'custom-a'}], firstEntries.map(id=>({id, version:'1.0.1'})));
  assert.deepEqual(mixed.map(item=>item.id), ['custom-b', 'inkline-gomoku', 'custom-a', ...firstEntries.filter(id=>id!=='inkline-gomoku')]);
  assert.equal(mixed[1].version,'2.0.0');
  assert.equal(mixed[1].sourceAlternatives[0],newerGomoku);
});

test("component library sorts mixed records by creation time newest first", () => {
  const sorted = sortComponentsByCreatedAt([
    { id: "builtin-old", createdAt: "2026-05-24T15:17:05+08:00" },
    { id: "draft-new", createdAtMs: Date.parse("2026-07-28T10:00:00+08:00") },
    { id: "builtin-new", createdAt: "2026-07-23T19:19:17+08:00" },
  ]);

  assert.deepEqual(sorted.map((item) => item.id), [
    "draft-new",
    "builtin-new",
    "builtin-old",
  ]);
});

test("factory copies keep curated order after loading; actual user revisions stay recent",()=>{
  const builtins=[{id:"city-radio",version:"1.0"},{id:"cloud-hop",version:"1.0"},{id:"wooden-fish",version:"1.0"}];
  const locals=[{...builtins[2],isBundledCopy:true},{...builtins[0],isBundledCopy:true},{...builtins[1],isBundledCopy:true}];
  assert.deepEqual(mergeComponentCatalog(locals,builtins).map(v=>v.id),mergeComponentCatalog([],builtins).map(v=>v.id));
  const custom={id:"wooden-fish",version:"2.0",isBundledCopy:false};
  const out=mergeComponentCatalog([custom,...locals.slice(1)],builtins);
  assert.equal(out[0].id,"wooden-fish");assert.equal(out[0].version,"2.0");assert.equal(out[0].sourceAlternatives[0],custom);
});

test("recent installs precede curated defaults without losing custom source revisions", () => {
  const stock = { id: "stock-watchlist", version: "1.1.0" };
  const builtins = [stock, { id: "pong" }, { id: "frog" }];
  const published = [{ id: "custom-new" }, { id: "stock-watchlist", version: "1.0.0" }, { id: "frog", version: "custom" }];
  const result = mergeComponentCatalog(published, builtins);
  assert.deepEqual(result.map((item) => item.id), ["custom-new", "stock-watchlist", "frog", "pong"]);
  assert.equal(result[1].version, stock.version);
  assert.deepEqual(result[1].sourceAlternatives,[published[1],stock]);
  assert.equal(result[2].version, "custom");
  assert.deepEqual(mergeComponentCatalog([], builtins), builtins);
});

test("renamed packages preserve identity and synchronize all display titles", () => {
  for(const [id,name,version]of [['wooden-fish','静心木鱼','1.0.6'],['book-pocket','每天一本书','1.0.3'],['wasm-2046','2048','1.5.0']]){
    const root=new URL(`../../builtin-clawpkgs/${id}/`,import.meta.url);
    const read=file=>JSON.parse(readFileSync(new URL(file,root)));
    assert.deepEqual([read('component.json').id,read('component.json').name,read('component.json').version],[id,name,version]);
    assert.equal(read('runtime/widget.json').dashboard.title,name);
    assert.equal(read('negative-screen.json').dashboard.title,name);
    assert.equal(read('share.json').title,name);
  }
});

test("component library keeps source order for equal or missing creation times", () => {
  const items = [
    { id: "first", createdAtMs: 100 },
    { id: "second", createdAtMs: 100 },
    { id: "missing-a" },
    { id: "missing-b" },
  ];

  assert.deepEqual(
    sortComponentsByCreatedAt(items).map((item) => item.id),
    items.map((item) => item.id),
  );
  assert.equal(componentCreatedAtMs({ createdAt: "not-a-date" }), 0);
});

test("catalog visibility is checked on active, preview, restore and creator UI routes", () => {
  const center=readFileSync(new URL("../ComponentCenter.jsx",import.meta.url),"utf8");
  assert.match(center,/function openComponent\(component\)\s*\{\s*if\s*\(!isComponentVisible\(component\)\)\s*return/);
  assert.match(center,/previewComponent && isComponentVisible\(previewComponent\) &&/);
  assert.match(center,/if \(!component \|\| !isComponentVisible\(component\) \|\| localInstallBlockedReason\(component\)\) return false/);
  assert.match(center,/isComponentVisible\(activeComponentRecord\)/);
  assert.match(center,/isComponentVisible\(item\) && !catalogIds.has\(item.id\)/);
  const removed=readFileSync(new URL("./RemovedComponents.jsx",import.meta.url),"utf8");
  assert.match(removed,/filter\(item=>!isWithdrawnComponent\(item\)\)/);
  const community=readFileSync(new URL("./CommunityCenter.jsx",import.meta.url),"utf8");
  assert.match(community,/items\?\.filter\(work => !isWithdrawnComponent\(work\)\)/);
});


test("current radio catalog stays visible without rewriting saved copies", () => {
  const cached=Object.freeze({id:"city-radio",isLocal:true});
  assert.equal(isComponentVisible(cached),true);
  assert.equal(isWithdrawnComponent(cached),false);
  assert.equal(isWithdrawnComponent({componentId:"city-radio"}),false);
  assert.equal(mergeComponentCatalog([cached],[])[0],cached);
});

test("Wi-Fi checks package byte and memory requirements before transfer", () => {
  const caps = {widgetWasm:"hachi-wasm-v1", widgetWasmMaxBytes:196608, widgetWasmMemoryPages:4};
  const target = {boardDeviceId:"p4-123456789abc", bootId:"1234567890abcdef", association:7, capabilities:caps};
  const wifi = {...target, panelControl:true, controlTrusted:true, wifiConnected:true,
    componentDelivery:true, componentBundle:true, componentTarget:target};
  const game = {syncRequirements:{usbCapabilities:{widgetWasm:"hachi-wasm-v1"},
    minimumLimits:{widgetWasmMaxBytes:191570, widgetWasmMemoryPages:4}}};
  const reason = () => componentInstallBlockedReason(game, {}, wifi, target);
  assert.equal(reason(), "");
  caps.widgetWasmMaxBytes = 65536;
  assert.match(reason(), /191570.*65536/);
  caps.widgetWasmMaxBytes = 196608;
  delete caps.widgetWasmMemoryPages;
  assert.match(reason(), /未报告有效的 widgetWasmMemoryPages/);
});
