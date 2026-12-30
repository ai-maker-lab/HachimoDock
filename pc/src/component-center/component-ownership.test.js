/** Exercise actual component-center callbacks with controlled completion order. */
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import * as inventory from "./device-inventory.js";
import { deviceDeletePolicy } from "./component-transfer-policy.js";

const center = readFileSync(new URL("../ComponentCenter.jsx", import.meta.url), "utf8");
function body(begin, end) {
  const start = center.indexOf(begin);
  const stop = center.indexOf(end, start + begin.length);
  assert.ok(start >= 0 && stop > start, begin);
  return center.slice(start, stop);
}
const noop = () => {};
const board = id => ({ transport:"usb", boardDeviceId:id, connectionId:1 });
const scope = inventory.inventoryTargetKey;
const live = (target, items) => ({ freshness:"live", scope:scope(target), items, activeWidgetId:items.find(w => w.active)?.id || "" });

test("a delayed community receipt never overrides or installs a changed local selection", async () => {
  const target = board("community");
  const old = { id:"demo", versionHash:"first", libraryPath:"/demo/first" };
  const latest = { ...old, versionHash:"second", libraryPath:"/demo/second" };
  const events = [];
  const env = {
    ...inventory, active:true, installEpoch:{current:0}, previewComponent:null, projectBuilding:false,
    syncInFlight:{current:false}, transferInFlight:{current:false}, localComponentsRef:{current:[latest]},
    liveInventoryTarget:target, targetRef:{current:target}, deviceInventory:live(target, []),
    usb:{connected:true}, wifi:{}, buildLibraryComponent:item=>item, isComponentVisible:()=>true,
    bindingConflictForComponent:noop, localInstallBlockedReason:noop, componentInstallBlockedReason:noop,
    refreshComponentLibrary:async()=>env.localComponentsRef.current, setPreviewComponent:noop,
    devicePackageState:()=>({key:"new"}), installedIds:new Set(), setReviewingInstall:noop,
    installClawpkgFromPath:path=>events.push(path), bindingOverrides:{}, buildBindingOverridesForInstall:noop,
    push:notice=>events.push(notice.title),
  };
  const imported = vm.runInNewContext(body("async function handleCommunityImport", "async function repairThumbnail")
    + body("async function syncSelectedComponent", "function markComponentInstalled")
    + "\nhandleCommunityImport", env);
  await imported(old, scope(target), {preserveView:true});
  assert.deepEqual(events, ["组件选择已变化或尚未确认"]);
  events.length = 0;
  await imported(latest, scope(target), {preserveView:true});
  assert.deepEqual(events, [latest.libraryPath]);
});

test("a board switch hides the previous live list before reconciliation effects run", () => {
  const previous = live(board("A"), [{id:"timer", active:true}]);
  const read = liveInventoryTarget => vm.runInNewContext(
    body("const deviceInventory = inventorySnapshot.scope", "const [inventoryLoading") + "\ndeviceInventory",
    {...inventory, inventorySnapshot:previous, liveInventoryTarget});
  assert.equal(read(board("A")), previous);
  for (const other of [board("B"), {...board("A"),connectionId:2}, {...board("A"),bootId:"new"}, null]) {
    assert.equal(read(other), inventory.EMPTY_DEVICE_INVENTORY);
  }
});

function handlers(target, invoke) {
  const item = {id:"timer"};
  let shown = live(target, [item]);
  const targetRef = {current:target};
  const env = {
    ...inventory, deviceDeletePolicy, invoke, targetRef, inventoryRefreshRequestRef:{current:0},
    useCallback:f=>f, setInventoryLoading:noop, componentActionPending:false,
    setDeviceInventory:value=>{ shown = typeof value === "function" ? value(shown) : value; },
    pendingComponentAction:{target,component:item,installedOnDevice:true},
    setComponentActionPending:noop, setComponentActionError:text=>assert.equal(text, ""),
    clearDeviceSave:false, usb:{capabilities:{widgetDeletePreserveSave:true}}, setPreviewComponent:noop,
    setPendingComponentAction:noop, restoreComponentActionFocus:noop, push:noop, componentActionErrorMessage:String,
  };
  const refresh = liveInventoryTarget => vm.runInNewContext(
    body("const refreshDeviceInventory = useCallback", "  useEffect(") + "\nrefreshDeviceInventory",
    {...env, liveInventoryTarget});
  const remove = vm.runInNewContext(body("async function confirmComponentAction", "function resolveControlOption")
    + "\nconfirmComponentAction", {...env, refreshDeviceInventory:refresh(target)});
  return {refresh, remove:()=>remove("device-only"), targetRef, read:()=>shown};
}

test("a late removal for A cannot supersede a newer inventory request for B", async () => {
  const a = board("old"), b = board("current");
  const removal = Promise.withResolvers(), readB = Promise.withResolvers();
  const calls = [];
  const app = handlers(a, async (command,{input}) => {
    calls.push([command,input.boardDeviceId]);
    return command === "remove_widget_from_device" ? removal.promise : readB.promise;
  });
  const deleting = app.remove();
  app.targetRef.current = b;
  const reading = app.refresh(b)();
  removal.resolve({ok:true});
  await deleting;
  readB.resolve(live(b, [{id:"clock"}]));
  await reading;
  assert.deepEqual(calls, [["remove_widget_from_device","old"],["list_device_widgets","current"]]);
  assert.equal(app.read().scope, scope(b));
  assert.equal(app.read().items[0].id, "clock");
});

test("successful removal forces a post-commit read and retires the pending pre-commit list", async () => {
  const target = board("remove");
  const prior = Promise.withResolvers();
  let reads = 0;
  const app = handlers(target, async command => {
    if (command === "remove_widget_from_device") return {ok:true};
    assert.equal(command, "list_device_widgets");
    return ++reads === 1 ? prior.promise : live(target, []);
  });
  const polling = app.refresh(target)();
  const deleting = app.remove();
  await new Promise(setImmediate);
  prior.resolve(live(target, [{id:"timer"}]));
  await Promise.all([polling, deleting]);
  assert.equal(reads, 2);
  assert.equal(app.read().freshness, "live");
  assert.deepEqual(app.read().items, []);
  const cached = inventory.readSessionDeviceInventory(target);
  assert.equal(cached.freshness, "stale");
  assert.deepEqual(cached.items, []);
});

test("late install and removal callbacks cannot change persistent records for a newer session of the same board", () => {
  const old = { ...board("same"), bootId: "0123456789abcdef" };
  const writes = [], targetRef = { current: old };
  const handlers = vm.runInNewContext(body("function markComponentInstalled", "function requestComponentDelete")
    + body("function clearActiveComponentState", "function clearComponentBindingOverrides")
    + "\n({markComponentInstalled,clearActiveComponentState})", {
      ...inventory, targetRef,
      setActiveComponentRecord: () => writes.push("view"),
      writeActiveComponentForTarget: () => writes.push("store"),
      removeActiveComponentForTarget: () => writes.push("remove"),
      window: { dispatchEvent: () => writes.push("notify") }, Event,
    });
  for (const target of [null, { ...old, connectionId: 2 }, { ...old, bootId: "fedcba9876543210" },
    { transport: "wifi", boardDeviceId: old.boardDeviceId, bootId: old.bootId }]) {
    targetRef.current = target;
    handlers.markComponentInstalled({ id: "old" }, old);
    handlers.clearActiveComponentState(old);
    assert.deepEqual(writes, []);
  }
  targetRef.current = { ...old };
  handlers.markComponentInstalled({ id: "current" }, old);
  handlers.clearActiveComponentState(old);
  assert.deepEqual(writes, ["store", "view", "notify", "view", "remove", "notify"]);
});
