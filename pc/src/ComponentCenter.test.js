/**
 * [Input] ComponentCenter.jsx, App.jsx, and fixtures.js component-center source.
 * [Output] Static Node coverage for the type-filtered library + modal layout.
 *          Tests assert CandidateCard / ComponentPreviewModal wiring,
 *          session-scoped device-inventory caching and formal-library file watching, while verifying
 *          first-visit component onboarding,
 *          newest-first user components followed by the factory-ordered builtin catalog,
 *          global SW3 exit plus SW1/joystick gameplay mappings across every builtin,
 *          per-component buttons.json, editable component bindings, explicit component-scope guidance,
 *          P4 button-map downlink, semantic enabled state, repeatable card-owned device sync,
 *          consolidated device/local deletion, exact target identity, focus-safe confirmation,
 *          concise generated-game descriptions, critical install pipelines, and
 *          bridge-authoritative live Agent following plus cross-page contracts remain.
 * [Pos] test node in pc/src
 * [Sync] If this file changes, update `pc/src/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import {COMPONENT_CONTROL_OPTIONS,componentControlOptionAllowed} from "./component-center/button-config.js";
import { wifiDeviceControlReady } from "./lib/wifi-device-control.js";
import { activeComponentTargetKey } from "./lib/active-component-store.js";
import { directWriteTarget, wifiWriteTarget } from "./lib/device-write.js";
import { inventoryTargetKey } from "./component-center/device-inventory.js";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const srcDir = dirname(fileURLToPath(import.meta.url));

function readSource(fileName) {
  return readFileSync(join(srcDir, fileName), "utf8");
}
test('durable workflow actions send unique identity and current host context',()=>{
  const panel=readSource('component-center/ComponentAppPanel.jsx');
  assert.match(panel,/\["pc-app-composition-v2","pc-app-composition-v3","pc-service-bridge-v1"\]\.includes\(component\.pcApplication\.engine\)/);
  assert.match(panel,/eventId:crypto\.randomUUID\(\),context:data\?\.ui\?\.context/);
});

test("stock management lives only in the matching component details", () => {
  const center = readSource("ComponentCenter.jsx");
  const modal = readSource("component-center/ComponentPreviewModal.jsx");
  assert.doesNotMatch(center, /<StockWatchlist/);
  assert.doesNotMatch(center, /stock_widget_add/);
  assert.match(readSource("fixtures.js"), /id: "stock-watchlist"/);
  assert.match(modal, /component\.dataSource === "stocks\.watchlist"/);
  assert.match(modal, /component\.id === "stock-watchlist"/);
  assert.match(modal, /<StockWatchlist key=\{component\.id\} usb=\{usb\}/);
  assert.doesNotMatch(readSource("component-center/StockWatchlist.jsx"), /stock_widget_add/);
});

test("ComponentCenter uses one library and removes the separate board overview", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /id="component-library"/);
  assert.match(component, /组件卡片会显示安装状态/);
  assert.doesNotMatch(component, /component-center-header-tools/);
  assert.match(component, /component-library-filters/);
  assert.match(component, /label: "全部"/);
  assert.match(component, /label: "小游戏"/);
  assert.match(component, /label: "工具"/);
  assert.doesNotMatch(component, /DeviceComponentOverview/);
  assert.doesNotMatch(component, /上方查看板端组件，下方浏览完整组件库/);
  assert.doesNotMatch(component, /component-library-section__header/);
  assert.doesNotMatch(component, /component-library-search/);
  assert.match(component, /libraryQuery/);
  assert.doesNotMatch(component, /内置与正式本地组件/);
  assert.doesNotMatch(component, /正式本地 \{localComponents\.length\}/);
  assert.match(component, /component-library-toolbar/);
});

test("component center exposes a first-visit guide for direct card sync", () => {
  const component = readSource("ComponentCenter.jsx");

  assert.match(component, /usePageOnboarding\(ONBOARDING_PAGE_IDS\.COMPONENT_CENTER\)/);
  assert.match(component, /help=\{onboarding\.show\}/);
  assert.match(component, /<PageOnboardingModal/);
  assert.match(component, /title="添加或创建小组件，只要三步"/);
  assert.match(component, /浏览或创建/);
  assert.match(component, /预览与配置/);
  assert.match(component, /直接同步/);
  assert.match(component, /已同步组件可继续同步更新/);
  assert.match(component, /删除入口可选择仅从设备删除/);
  assert.match(component, /label: "浏览组件库"/);
  assert.match(component, /label: "创建组件"/);
  assert.match(component, /focusComponentLibrary\(\)/);
  assert.match(component, /setCreateDrawerOpen\(true\)/);
});

test("component center keeps the creation workflow in its drawer and hosts community navigation", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /title="组件中心"/);
  assert.match(
    component,
    /subtitle="预览和管理设备组件，也可以从社区发现新玩法。"/,
  );
  assert.match(component, /<CommunityCenter/);
  assert.match(component, /请使用 PetUI.*\$petui/);
  assert.match(component, /expectedBoardDeviceId: boardDeviceId/);
  assert.match(component, /component-install-progress/);
});

test("each component card keeps sync/update repeatable and routes removal through delete", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(readSource("component-center/device-inventory.js"), /invoke\("list_device_widgets"/);
  assert.match(component, /setDeviceInventory\(nextInventory\)/);
  assert.match(component, /onDeviceAction=\{\(\) => \{/);
  assert.match(component, /onDeviceAction=\{\(\) => \{\s*openComponent\(item\)/);
  assert.doesNotMatch(component, /requestRemoveInventoryItem/);
  assert.match(component, /requestComponentDelete\(item, isInstalled\)/);
  assert.match(component, /onInstall=\{[\s\S]*syncSelectedComponent\(previewComponent\)/);
  assert.doesNotMatch(component, /pendingDeviceInstalls|pendingDeviceRemovalIds/);
  assert.doesNotMatch(component, /syncPendingDeviceChanges|discardPendingDeviceChanges/);
});

test("direct sync preflights one component and respects board capacity", () => {
  const component = readSource("ComponentCenter.jsx");
  const syncBody = component.slice(
    component.indexOf("async function syncSelectedComponent"),
    component.indexOf("async function installSelectedComponent"),
  );
  assert.match(syncBody, /localInstallBlockedReason\(component\)/);
  assert.match(syncBody, /componentInstallBlockedReason\(component, usb, wifi, liveInventoryTarget\)/);
  assert.match(syncBody, /deviceInventory\.items\.length >= maxInstalled/);
  assert.match(syncBody, /await installSelectedComponent\(component\)/);
  assert.match(syncBody, /设备组件已满/);
  assert.match(syncBody, /找到你不再使用的已同步组件，点击卡片右下角的「移除」/);
});

test("custom deletion is device-first and keeps the PC source after a failed ACK", () => {
  const component = readSource("ComponentCenter.jsx");
  const actionBody = component.slice(
    component.indexOf("async function confirmComponentAction"),
    component.indexOf("function resolveControlOption"),
  );
  const removeIndex = actionBody.indexOf('invoke("remove_widget_from_device"');
  const deleteIndex = actionBody.indexOf('invoke("delete_component_from_library"');
  assert.ok(removeIndex >= 0);
  assert.ok(deleteIndex > removeIndex);
  assert.match(actionBody.slice(removeIndex, deleteIndex), /deviceResult\.ok === false[\s\S]*throw new Error/);
  assert.match(component, /requestComponentDelete\(item, isInstalled\)/);
});

test("direct install retains per-component OTA progress and errors", () => {
  const component = readSource("ComponentCenter.jsx");
  const installBody = component.slice(
    component.indexOf("async function performOtaInstall"),
    component.indexOf("async function installBuiltinToDevice"),
  );

  assert.match(installBody, /setOtaPhase\("installing"\)/);
  assert.match(installBody, /setOtaPhase\("success"\)/);
  assert.match(installBody, /setOtaPhase\("error"\)/);
  assert.doesNotMatch(installBody, /batchSync/);
});

test("board inventory expires and reconnect revalidates", () => {
  const component = readSource("ComponentCenter.jsx");
  const inventory = readSource("component-center/device-inventory.js");
  assert.match(inventory, /const SESSION_DEVICE_INVENTORY_CACHE = new Map\(\)/);
  assert.match(inventory, /const SESSION_DEVICE_INVENTORY_REQUESTS = new Map\(\)/);
  assert.match(inventory, /function readSessionDeviceInventory\(target\)/);
  assert.match(inventory, /function writeSessionDeviceInventory\(target, inventory\)/);
  assert.match(inventory, /function requestSessionDeviceInventory\(target, invoke\)/);
  assert.match(
    component,
    /useState\(\s*\(\) => readSessionDeviceInventory\(liveInventoryTarget\) \|\| EMPTY_DEVICE_INVENTORY/,
  );
  assert.match(
    component,
    /const cachedInventory = readSessionDeviceInventory\(liveInventoryTarget\);[\s\S]*?setDeviceInventory\(\{\.\.\.cachedInventory,freshness:'stale'\}\);[\s\S]*?refreshDeviceInventory\(\);/,
  );
  const inventoryEffect = component.slice(
    component.indexOf("const cachedInventory = readSessionDeviceInventory"),
    component.indexOf("window.localStorage.setItem", component.indexOf("const cachedInventory")),
  );
  assert.match(inventoryEffect, /setInterval/); assert.match(inventory, /Date.now\(\) - cached.checkedAt < 15000/);
});

test("ComponentCenter renders the component library grid using CandidateCard", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /import\s+CandidateCard/);
  assert.match(component, /component-library-grid/);
  assert.match(component, /<CandidateCard/);
});

test("ComponentCenter opens ComponentPreviewModal on candidate click (transient selection)", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /const ComponentPreviewModal = lazy\(\(\) => import\("\.\/component-center\/ComponentPreviewModal\.jsx"\)\)/);
  assert.match(component, /<Suspense fallback=\{<ComponentPreviewLoading/);
  assert.match(component, /previewComponent/);
  assert.match(component, /<ComponentPreviewModal/);
});

test("device-only inventory packages join the grid as removable read-only cards", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /isDeviceOnly:\s*true/);
  assert.match(component, /本机没有这个组件的安装源/);
  assert.match(
    component,
    /previewComponent\.isDeviceOnly[\s\S]*\? undefined[\s\S]*syncSelectedComponent/,
  );
  assert.match(component, /buildUnknownInventoryComponent/);
  assert.match(component, /return \[\.\.\.catalogItems, \.\.\.deviceOnlyItems\]/);
});

test("preview modal confirms and immediately syncs the selected component", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /currentComponent=\{currentFullComponent\}/);
  assert.match(component, /syncSelectedComponent\(previewComponent\)/);
  assert.doesNotMatch(component, /pendingSync=\{Boolean/);
  assert.doesNotMatch(component, /plannedOverviewItems/);
});

test("active component is persisted only after the package install succeeds", () => {
  const component = readSource("ComponentCenter.jsx");
  const successIndex = component.indexOf("componentPackageInstalled = true");
  const persistIndex = component.indexOf(
    "markComponentInstalled(component, installTarget)",
    successIndex,
  );
  assert.ok(successIndex >= 0);
  assert.ok(persistIndex > successIndex);
  const selectionBody = component.slice(
    component.indexOf("async function installSelectedComponent"),
    component.indexOf("function markComponentInstalled"),
  );
  assert.doesNotMatch(selectionBody, /setActiveNegativeScreenId|localStorage\.setItem/);
  assert.match(component, /组件已安装，本地状态更新失败/);
});

test("per-component button choices persist and the preview editor shows resolved mappings", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /COMPONENT_BUTTON_OVERRIDES_STORAGE_KEY/);
  assert.match(component, /useState\(loadComponentButtonOverrides\)/);
  assert.match(
    component,
    /COMPONENT_BUTTON_OVERRIDES_STORAGE_KEY,[\s\S]*JSON\.stringify\(savedBindingOverrides\)/,
  );
  assert.match(
    component,
    /bindings=\{resolveComponentBindings\(previewComponent\)\}/,
  );
  assert.match(component, /onClick=\{\(\) => openComponent\(item\)\}/);
});

test("component button editor keeps screen gestures configurable independently of readiness", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.doesNotMatch(component, /function deviceTouchReady\(usb\)/);
  assert.doesNotMatch(component, /当前设备未报告触屏可用/);
  assert.match(component, /componentControlOptionAllowed/);
  const gestures=COMPONENT_CONTROL_OPTIONS.filter(option=>option.event.startsWith("screen."));
  assert(gestures.length>0);
  for(const option of gestures)assert.equal(componentControlOptionAllowed(option,{action:"game.tap"},{}),true);
});

test("USB preflight trusts the shared DeviceContext USB state", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /if \(usb\.connected && boardDeviceId\)/);
  assert.match(component, /const deviceConnected = Boolean\(liveInventoryTarget\)/);
  assert.match(component, /if \(!status\?\.connected && !deviceConnected\)/);
});

test("Library merges newest local components and default builtin order while live inventory drives state", () => {
  const component = readSource("ComponentCenter.jsx");
  const catalogBody = component.slice(
    component.indexOf("const catalogItems = useMemo"),
    component.indexOf("const libraryItems = useMemo"),
  );
  assert.match(
    catalogBody,
    /const publishedItems = sortComponentsByCreatedAt[\s\S]*mergeComponentCatalog\(publishedItems, builtins\)/,
  );
  assert.doesNotMatch(catalogBody, /FEATURED_BUILTIN|featuredBuiltins/);
  assert.match(
    component,
    /deviceInventory\.activeWidgetId === item\.id[\s\S]*componentSourceKey\(item\) === enabledComponentSourceKey/,
  );
  assert.match(component, /const isInstalled = deviceInventory\.freshness === "live" && installedIds\.has\(item\.id\)/);
  assert.match(component, /isEnabled=\{isEnabled\}/);
  assert.match(component, /isInstalled=\{isInstalled\}/);
  assert.match(component, /kind=\{resolveComponentKind\(item\.kind, item\.gameType\)\}/);
});

test("formal local cards use manifest descriptions instead of exposing filesystem paths", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /component\.description/);
  assert.match(component, /自定义组件 · 可预览后添加到负一屏/);
  assert.doesNotMatch(component, /goal:\s*`[^`]*\$\{entry\.path/);
});

test("Library exposes kind and name filters", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /component-library/);
  assert.match(component, /setLibraryKind/);
  assert.match(component, /小游戏/);
  assert.match(component, /工具/);
  assert.equal(component.includes('type="search"'), false);
  assert.equal(component.includes("setLibraryQuery"), true);
  assert.equal(component.includes("component-library-search"), false);
});

test("ComponentCenter keeps the 创建组件 actions button + drawer wiring", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /创建组件/);
  assert.match(component, /CreateComponentDrawer/);
  assert.match(component, /setCreateDrawerOpen/);
});

test("ComponentCenter writes target-scoped active state on successful install", () => {
  const component = readSource("ComponentCenter.jsx");
  const store = readSource("lib/active-component-store.js");
  assert.match(component, /writeActiveComponentForTarget\(component, target\)/);
  assert.match(store, /ACTIVE_COMPONENT_STORAGE_KEY = "pet-manager:active-component"/);
  assert.match(store, /activeByTarget/);
  assert.match(component, /new Event\("storage"\)/);
});

test("installing a widget no longer applies a red-button preset", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.doesNotMatch(component, /applyRecommendedButtonConfigForWidget/);
  assert.doesNotMatch(component, /已应用推荐按键/);
  assert.doesNotMatch(component, /顶部红钮交给当前组件/);
});

test("ComponentCenter uses useToast for success/error notifications", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /useToast\(/);
  assert.match(component, /push\(\s*\{[\s\S]*?tone:\s*"success"/);
  assert.match(component, /push\(\s*\{[\s\S]*?tone:\s*"error"/);
});

test("Existing install pipeline preserved (installBuiltinToDevice, installClawpkgFromPath)", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /installBuiltinToDevice/);
  assert.match(component, /installClawpkgFromPath/);
});

test("builtin component install resolves bundled resources instead of requiring ~/.openclaw", () => {
  const component = readSource("ComponentCenter.jsx");

  assert.match(component, /invoke\("resolve_builtin_clawpkg_path"/);
  assert.match(component, /const clawpkgPath = await invoke\("resolve_builtin_clawpkg_path"/);
  assert.doesNotMatch(component, /homeDir\(\)/);
  assert.doesNotMatch(component, /\.openclaw\/builtin-clawpkgs|\.openclaw\\builtin-clawpkgs/);
});

test("Tauri bundle includes built-in clawpkg resources", () => {
  const tauriConfig = JSON.parse(readFileSync(join(srcDir, "../src-tauri/tauri.conf.json"), "utf8"));
  assert.equal(
    tauriConfig.bundle.resources["../builtin-clawpkgs"],
    "builtin-clawpkgs",
  );
});

test("OTA, single-slot replacement guidance, and device-action confirmation remain while prompt modal is removed", () => {
  const component = readSource("ComponentCenter.jsx");
  // The remaining modal sections handle USB OTA progress and draft/remove actions;
  // single-slot replacement is explained in the final preview confirmation.
  // Prompt generation now launches the agent directly without showing a copy-prompt dialog.
  assert.match(component, /ota-modal|otaTargetName/);
  assert.match(component, /pendingComponentAction|componentActionPending/);
  assert.match(component, /previewReplacesSingleSlot/);
  assert.match(component, /singleSlotReplacement=\{previewReplacesSingleSlot\}/);
  assert.match(component, /role="alertdialog"/);
  assert.match(component, /可以只移除设备副本/);
  assert.doesNotMatch(component, /aria-label="生成组件 prompt"/);
  assert.doesNotMatch(component, /component-generated-prompt/);
  assert.doesNotMatch(component, /当前渠道：/);
  assert.doesNotMatch(component, /MagicMirror 模块会先转换成 OpenClaw 组件/);
});

// ── Unchanged structural assertions ───────────────────────────────────────────

test("component center uses PageShell and shell components", () => {
  const component = readSource("ComponentCenter.jsx");
  const app = readSource("App.jsx");

  // Shell consumption
  assert.match(component, /from "\.\/shell\/PageShell\.jsx?"/);
  assert.match(component, /from "\.\/shell\/ToastStack\.jsx?"/);
  assert.match(component, /from "\.\/shell\/DeviceContext\.jsx?"/);
  assert.match(component, /<PageShell\b/);
  assert.match(component, /title="组件中心"/);
  assert.match(component, /useToast\(/);
  assert.match(component, /useDeviceContext\(/);

  // Action buttons in PageShell actions
  assert.match(component, /actions=\{/);
  assert.match(component, /刷新组件库/);
  assert.match(component, /petui publish 发布到本地组件库/);
  assert.match(component, /setCreateDrawerOpen\(true\)/);

  // App.jsx wiring
  assert.match(app, /const ComponentCenter = lazy\(\(\) => import\("\.\/ComponentCenter"\)\)/);
  assert.match(app, /title="组件中心"/);
  assert.match(app, /<ComponentCenter active=\{view === "components"\} onOpenWirelessMaintenance=\{openWirelessMaintenance\} \/>/);
  assert.match(component, /wifi\?\.componentDelivery && !wirelessInventoryReady && onOpenWirelessMaintenance/);
});

test("component center preserves install, formal-library delete, and device-remove pipelines", () => {
  const component = readSource("ComponentCenter.jsx");

  // localStorage cross-page contract
  assert.match(component, /writeActiveComponentForTarget/);
  assert.match(component, /removeActiveComponentForTarget/);
  assert.match(component, /new Event\(\s*"storage"\s*\)/);

  // Toast notifications
  assert.match(component, /push\(\{[\s\S]*tone:\s*"success"/);
  assert.match(component, /push\(\{[\s\S]*tone:\s*"error"/);
  assert.doesNotMatch(component, /setClawpkgImportError\(/);
  assert.doesNotMatch(component, /setSkillInstallError\(/);
  assert.doesNotMatch(component, /component-tool-error/);

  // USB context (no local useState for usb)
  assert.doesNotMatch(component, /const \[usbConnected, setUsbConnected\] = useState/);
  assert.match(component, /usb\.connected/);

  // Core logic functions preserved
  assert.match(component, /function installSelectedComponent/);
  assert.match(component, /installBuiltinToDevice/);
  assert.match(component, /installClawpkgFromPath/);
  assert.match(component, /installDeviceComponent\(/);
  assert.match(component, /target: directWriteTarget\(liveStatus\)/);
  assert.match(component, /target: wifiWriteTarget\(installTarget\)/);
  assert.doesNotMatch(component, /invoke\("(install_clawpkg_over_usb|lan_component_install)"/);
  assert.match(component, /prepare_petui_authoring/);
  assert.match(component, /delete_component_from_library/);
  assert.match(component, /remove_widget_from_device/);

  // Binding resolution preserved
  assert.match(component, /COMPONENT_CONTROL_OPTIONS/);
  assert.match(component, /button-config\.js/);
  assert.match(
    component,
    /const \[bindingOverrides, setBindingOverrides\] = useState\(loadComponentButtonOverrides\)/,
  );
  assert.match(component, /buildBindingOverridesForInstall/);
  assert.match(component, /isRoutedWidgetBinding/);
  assert.doesNotMatch(component, /applyComponentButtonConfig/);
  assert.match(readFileSync(join(srcDir, "component-center/button-config.js"), "utf8"), /componentInputEventSlots/);

  // Formal local library pipeline
  assert.match(component, /localComponents\.map|list_component_library/);
  assert.match(component, /pendingComponentAction/);
  assert.match(component, /confirmComponentAction/);
  assert.match(component, /refreshComponentLibrary/);

  // Modals and explicit single-slot replacement guidance preserved
  assert.match(component, /component-replace-modal/);
  assert.match(component, /previewReplacesSingleSlot/);
  assert.doesNotMatch(component, /showReplaceConfirm/);
  assert.doesNotMatch(component, /component-generated-prompt/);
  assert.match(component, /ota-modal|otaTargetName/);
});

test("library cards expose repeatable sync and consolidated device-first deletion", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /item\.isLocal \|\| isInstalled[\s\S]*requestComponentDelete\(item, isInstalled\)/);
  assert.match(component, /previewComponent\.isLocal \|\| previewIsInstalled[\s\S]*requestComponentDelete\(component, previewIsInstalled\)/);
  assert.match(component, /onDeviceAction=\{\(\) => \{/);
  assert.doesNotMatch(component, /requestRemoveInventoryItem/);
  assert.match(component, /仅从设备删除/);
  assert.match(component, /移除设备并回收本机源/);
  assert.match(component, /type: "delete-options"[\s\S]*installedOnDevice/);
  assert.match(
    component,
    /async function confirmComponentAction[\s\S]*invoke\("remove_widget_from_device"[\s\S]*invoke\("delete_component_from_library"/,
  );
});

test("device removal clears active state only after the backend confirms success", () => {
  const component = readSource("ComponentCenter.jsx");
  const actionBody = component.slice(
    component.indexOf("async function confirmComponentAction"),
    component.indexOf("function resolveControlOption"),
  );
  const invokeIndex = actionBody.indexOf('invoke("remove_widget_from_device"');
  const rejectIndex = actionBody.indexOf("deviceResult.ok === false", invokeIndex);
  const clearIndex = actionBody.indexOf("clearActiveComponentState(target)", invokeIndex);
  assert.ok(invokeIndex >= 0);
  assert.ok(rejectIndex > invokeIndex);
  assert.ok(clearIndex > rejectIndex);
  assert.match(
    actionBody,
    /invoke\("remove_widget_from_device",\s*\{[\s\S]*componentId: component\.id,[\s\S]*transport: target\.transport,[\s\S]*boardDeviceId: target\.boardDeviceId \|\| "",[\s\S]*sshHost: target\.sshHost \|\| ""/,
  );
  assert.doesNotMatch(actionBody, /usb_set_screen_page/);

  const clearBody = component.slice(
    component.indexOf("function clearActiveComponentState"),
    component.indexOf("function clearComponentBindingOverrides"),
  );
  assert.match(clearBody, /setActiveComponentRecord\(null\)/);
  assert.match(clearBody, /removeActiveComponentForTarget\(target\)/);
  assert.match(clearBody, /window\.dispatchEvent\(new Event\("storage"\)\)/);
});

test("recoverable removal preserves mappings for restoration", () => {
  const component = readSource("ComponentCenter.jsx");
  const deletion = component.slice(component.indexOf("async function confirmComponentAction"),component.indexOf("function resolveControlOption"));
  assert.doesNotMatch(deletion, /clearComponentBindingOverrides/);
  assert.match(component, /RemovedComponents/);
  assert.match(deletion, /deviceRemoved/);
});

test("component center derives installed ids from live inventory without mutable duplicate state", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /const installedIds = useMemo/);
  assert.match(component, /new Set\(deviceInventory\.items\.map/);
  assert.doesNotMatch(component, /setInstalledIds|useState\([^)]*installedIds/);
  assert.doesNotMatch(component, /focus-flow/);
  assert.match(component, /useState\(deviceCurrentComponent\)/);
  assert.match(component, /setActiveComponentRecord\(deviceCurrentComponent\)/);
});

test("device removal requires a live exact target and sends its board identity", () => {
  const component = readSource("ComponentCenter.jsx");
  const requestBody = component.slice(
    component.indexOf("function requestComponentDelete"),
    component.indexOf("function restoreComponentActionFocus"),
  );
  assert.match(requestBody, /deviceInventory\.freshness !== "live" \|\| !liveInventoryTarget/);
  assert.match(requestBody, /target: installedOnDevice \? liveInventoryTarget : null/);
  assert.match(component, /boardDeviceId: target\.boardDeviceId \|\| ""/);
  assert.match(component, /sshHost: target\.sshHost \|\| ""/);
});

test("device action confirmation displays its target and manages keyboard focus", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /componentTargetLabel\(pendingComponentAction\.target\)/);
  assert.match(component, /componentActionCancelRef\.current\?\.focus\(\)/);
  assert.match(component, /event\.key === "Escape"/);
  assert.match(component, /event\.key !== "Tab"/);
  assert.match(component, /restoreComponentActionFocus\(\)/);
});

test("formal library refresh ignores stale overlapping responses", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /libraryRefreshRequestRef/);
  assert.match(component, /requestId === libraryRefreshRequestRef\.current/);
  assert.match(component, /watch\([\s\S]*componentLibraryPath/);
  assert.match(component, /setInterval\([\s\S]*document.visibilityState!=='hidden'[\s\S]*refreshComponentLibrary\(\)/);
});

test("component library keeps user components newest-first ahead of default-order builtins", () => {
  const component = readSource("ComponentCenter.jsx");
  const order = readFileSync(join(srcDir, "component-center/library-order.js"), "utf8");

  assert.doesNotMatch(component, /FEATURED_BUILTIN|featuredBuiltins/);
  assert.match(component, /mergeComponentCatalog\(publishedItems, builtins\)/);
  assert.match(order, /const publishedIds = new Set/);
  assert.match(component, /PROMOTED_BUILTIN_SOURCE_HASHES\.has\(entry\.versionHash\)/);
  assert.match(component, /"75b1737728db27be"/);
  assert.match(component, /"b7cd756fc47c42b3"/);
  assert.match(component, /createdAtMs:\s*entry\.createdAtMs \|\| entry\.mtimeMs \|\| 0/);
  assert.match(order, /componentCreatedAtMs\(right\.component\) - componentCreatedAtMs\(left\.component\)/);
});

test("builtin catalog starts with stocks followed by 双键接球 and a sprite-complete 蛙蛙养成", () => {
  const fixtures = readSource("fixtures.js");
  const packageRoot = join(srcDir, "../builtin-clawpkgs/two-key-pong");
  const componentManifest = JSON.parse(readFileSync(join(packageRoot, "component.json"), "utf8"));
  const widget = JSON.parse(readFileSync(join(packageRoot, "runtime/widget.json"), "utf8"));
  const buttons = JSON.parse(readFileSync(join(packageRoot, "buttons.json"), "utf8"));

  assert.match(fixtures, /components:\s*\[\s*\{\s*id: "stock-watchlist"/);
  assert.equal(componentManifest.id, "two-key-pong");
  assert.equal(componentManifest.version, "1.2.4");
  assert.equal(widget.engine, "p4-bounded-runtime-v4");
  assert.equal(widget.surface.scene_view.engine, "p4-scene-surface-v1");
  assert.deepEqual(widget.scene.grid, { width: 16, height: 16 });
  assert.deepEqual(buttons.map((binding) => binding.action), ["start", "shift_left", "shift_right", "session.pause"]);
  assert.equal(widget.lifecycle.record_var,"best");
  assert.ok(widget.persist.vars.includes("best"));

  const frogRoot = join(srcDir, "../optional-clawpkgs/bloomfrog_companion");
  const frogManifest = JSON.parse(readFileSync(join(frogRoot, "component.json"), "utf8"));
  const frogWidget = JSON.parse(readFileSync(join(frogRoot, "runtime/widget.json"), "utf8"));
  assert.equal(frogManifest.name, "蛙蛙养成");
  assert.equal(frogManifest.version, "1.4.3");
  assert.deepEqual(frogWidget.limits.bond,[0,100]);
  const sprite=frogWidget.surface.scene_view.sprites[0];
  assert.equal(frogWidget.surface.images.find(im=>im.id===sprite.image).asset, "assets/bloomfrog.png");
  assert.ok(readFileSync(join(frogRoot, "assets/bloomfrog.png")).length > 0);
});

test("all builtin components omit exit actions, reserve SW3 globally, and use SW1 for primary actions", () => {
  const packageRoot = join(srcDir, "../builtin-clawpkgs");
  const packageIds = [
    "stock-watchlist",
    "two-key-pong",
    "flappy-bird",
    "block-combo",
    "snake-turn",
    "tomato-clock",
    "yuzu-onsen",
    "qiaoqiao-typing-cat",
  ];
  const gameStartActions = {
    "two-key-pong": "start",
    "flappy-bird": "flappy.flap",
    "block-combo": "blocks.start",
    "snake-turn": "snake.start",
  };

  for (const packageId of packageIds) {
    const buttons = JSON.parse(
      readFileSync(join(packageRoot, packageId, "buttons.json"), "utf8"),
    );
    assert.equal(buttons.some((binding) => binding.action.startsWith("page_")), false);
    assert.equal(buttons.some((binding) => binding.event === "button.sw3.short_press"), false);
    assert.equal(
      buttons.filter((binding) => binding.event === "button.sw1.short_press").length,
      1,
    );
    if (gameStartActions[packageId]) {
      assert.equal(
        buttons.find((binding) => binding.action === gameStartActions[packageId])?.event,
        "button.sw1.short_press",
      );
    }
  }

  const blocks = JSON.parse(
    readFileSync(join(packageRoot, "block-combo", "buttons.json"), "utf8"),
  );
  assert.deepEqual(
    Object.fromEntries(blocks.map((binding) => [binding.action, binding.event])),
    {
      "blocks.start": "button.sw1.short_press",
      "blocks.left": "knob.rotate_ccw",
      "blocks.right": "knob.rotate_cw",
      "blocks.rotate": "button.sw2.short_press",
      "blocks.drop": "joystick.up",
      "blocks.soft_drop": "joystick.down",
      "session.pause": "button.encoder.short_press",
    },
  );
});

test("a live USB handshake wins over a remembered SSH target during install", () => {
  const component = readSource("ComponentCenter.jsx");
  const installBody = component.slice(
    component.indexOf("async function performOtaInstall"),
    component.indexOf("async function installBuiltinToDevice"),
  );
  const liveStatusIndex = installBody.indexOf('invoke("usb_get_status")');
  const useSshIndex = installBody.indexOf("const useSsh =", liveStatusIndex);
  assert.ok(liveStatusIndex >= 0);
  assert.ok(useSshIndex > liveStatusIndex);
  assert.match(
    installBody,
    /const useSsh = !useWifi && !options\.forceUsb && !liveUsbConnected && sshHost\.length > 0/,
  );
});

test("a paired device under USB control suspends inventory without choosing a remembered SSH target", () => {
  const source = readSource("ComponentCenter.jsx");
  const selection = source.slice(source.indexOf("const wifiUsbActive ="), source.indexOf("const deviceConnected ="));
  const select = new Function("usb", "wifi", "configuredSshHost", "wifiDeviceControlReady", "useMemo",
    selection + "\nreturn liveInventoryTarget;");
  const wifi = {wifiConnected: true, componentDelivery: true, boardDeviceId: "p4-0123456789ab",
    bootId: "0123456789abcdef", controlTrusted: true, panelControl: true, usbActive: true};
  const choose = (usb, peer) => select(usb, peer, "remembered", wifiDeviceControlReady, fn => fn());
  assert.equal(choose({}, wifi), null);
  assert.equal(choose({}, {...wifi, panelControl: false}), null);
  assert.equal(choose({}, {...wifi, usbActive: false}).transport, "wifi");
  assert.equal(choose({connected: true, boardDeviceId: "local"}, wifi).transport, "usb");
  assert.equal(choose({}, null).transport, "ssh");
});

test("losing the approved SSH target during a USB check never writes to the remembered host", async () => {
  const source = readSource("ComponentCenter.jsx");
  const handler = source.slice(source.indexOf("async function performOtaInstall("), source.indexOf("async function installBuiltinToDevice("));
  const target = {transport:"ssh", sshHost:"remembered"};
  const targetRef = {current:target};
  const calls = [], errors = [];
  const noop = () => {};
  const ctx = {
    targetRef, activeComponentTargetKey, inventoryTargetKey:activeComponentTargetKey,
    readConfiguredComponentSshHost:() => target.sshHost,
    setOtaError:error => errors.push(error), setOtaProgress:noop, setOtaPhase:noop, push:noop,
    componentCommitOutcomeUnknown:() => false, componentTransferError:String, transferInFlight:{current:false},
    invoke:async command => { calls.push(command); targetRef.current = null; return {connected:false}; },
  };
  const run = new Function(...Object.keys(ctx), handler + "\nreturn performOtaInstall;")(...Object.values(ctx));
  assert.equal(await run("component","package",{component:{id:"component"},target}), false);
  assert.deepEqual(calls, ["usb_get_status"]);
  assert.match(errors[0], /目标已变化/);
});

test("a submitted direct install cannot enter automatic USB retry, or follow a different session", async () => {
  const source = readSource("ComponentCenter.jsx");
  const handler = source.slice(source.indexOf("async function performOtaInstall("), source.indexOf("async function installBuiltinToDevice("));
  const target = { transport: "usb", boardDeviceId: "board", connectionId: "9007199254740993", bootId: "1234567890abc123" };
  const live = { ...target, connected: true };
  const writes = [], phases = [], errors = [];
  const noop = () => {};
  const ctx = {
    targetRef: { current: target }, activeComponentTargetKey, inventoryTargetKey,
    readConfiguredComponentSshHost: () => "remembered", USB_HANDSHAKE_PENDING_ERROR: "handshake",
    setOtaError: error => errors.push(error), setOtaProgress: noop, setOtaPhase: phase => phases.push(phase), push: noop,
    componentCommitOutcomeUnknown: () => false, componentTransferError: String, transferInFlight: { current: false },
    invoke: async command => { assert.equal(command, "usb_get_status"); return live; },
    syncAudioPreflight: async () => ({ blocked: false }), setAudioSyncPending: noop,
    directWriteTarget, wifiWriteTarget,
    installDeviceComponent: async input => { writes.push(input); throw Error("USB not connected"); },
  };
  const run = new Function(...Object.keys(ctx), handler + "\nreturn performOtaInstall;")(...Object.values(ctx));
  const options = { component: { id: "test", versionHash: "reviewed" }, target, bindingMap: {}, skipFooterOverride: true };
  assert.equal(await run("test", "package", options), false);
  assert.equal(phases.at(-1), "error");
  assert.match(errors.at(-1), /USB not connected/);
  assert.deepEqual(writes[0].target, target);
  assert.equal(writes[0].expectedVersionHash, "reviewed");
  for (const replacement of [
    { connectionId: "9007199254740992" }, { boardDeviceId: "another" }, { bootId: "0000000000000002" },
  ]) {
    Object.assign(live, target, replacement);
    assert.equal(await run("test", "package", options), false);
    assert.match(errors.at(-1), /连接已更换|目标设备已变化/);
  }
  assert.equal(writes.length, 1);
  assert.ok(!phases.includes("waiting-usb"));
});

test("audio recheck stays on the original board, blocks twice without stopping media, then syncs once", async () => {
  const source = readSource("ComponentCenter.jsx");
  const handler = source.slice(source.indexOf("async function performOtaInstall("), source.indexOf("async function installBuiltinToDevice("));
  const target = {transport:"usb",boardDeviceId:"board",connectionId:"45",bootId:"1234567890abc123"};
  const commands = [], phases = [], pending = [], installed = [];
  const noop = () => {};
  const ctx = {
    targetRef:{current:target}, activeComponentTargetKey, inventoryTargetKey, directWriteTarget,
    readConfiguredComponentSshHost:()=>"", transferInFlight:{current:false},
    setOtaError:noop, setOtaProgress:noop, setOtaPhase:p=>phases.push(p), push:noop,
    componentCommitOutcomeUnknown:()=>false, componentTransferError:String,
    setAudioSyncPending:p=>pending.push(p), setOtaPendingOptions:noop, setOtaResult:noop,
    componentInstalls:{record:id=>installed.push(id)}, invalidateSessionDeviceInventory:noop,
    refreshDeviceInventory:noop, markComponentInstalled:noop, otaTargetName:"test",
    invoke:async cmd=>{ commands.push(cmd); return {...target,connected:true}; },
    syncAudioPreflight:async()=>pending.length ? {blocked:false,reason:"notice"} : {blocked:true,message:"正在录音"},
    installDeviceComponent:async input=>{
      assert.deepEqual(input.target,target);
      commands.push("install");
      return pending.length === 1
        ? {ok:false,transferredBytes:0,syncAudio:{blocked:true,reason:"preparing",message:"正在准备音频"}}
        : {ok:true,manifest:{id:"test"}};
    },
  };
  const run = new Function(...Object.keys(ctx), handler + "\nreturn performOtaInstall;")(...Object.values(ctx));
  const options = {component:{id:"test"}, target, bindingMap:{},skipFooterOverride:true};
  assert.equal(await run("test","package",options),false);
  assert.equal(await run("test","package",pending[0].options),false);
  assert.deepEqual(pending.map(p=>p.message),["正在录音","正在准备音频"]);
  assert.deepEqual(installed,[]);
  assert.equal(await run("test","package",pending[1].options),true);
  assert.deepEqual(installed,["test"]);
  assert.deepEqual(commands,["usb_get_status","usb_get_status","install","usb_get_status","install"]);
  assert.equal(phases.filter(p=>p==="audio-blocked").length,2);
  assert.equal(phases.at(-1),"success");
});

test("audio confirmation ignores rapid repeat clicks and keeps keyboard controls in the shared dialog", async () => {
  const source = readSource("ComponentCenter.jsx");
  const handler = source.slice(source.indexOf("async function retryAudioSync("), source.indexOf("async function startOtaInstall("));
  const states = [], attempts = [];
  let release;
  const ctx = {
    audioSyncPending:{componentId:"test",clawpkgPath:"pkg",options:{target:{bootId:"origin"}}},
    transferInFlight:{current:false}, audioRetryInFlight:{current:false}, setAudioChecking:x=>states.push(x),
    startOtaInstall:(...args)=>new Promise(resolve=>{attempts.push(args);release=resolve;}),
  };
  const run = new Function(...Object.keys(ctx),handler+"\nreturn retryAudioSync;")(...Object.values(ctx));
  const first=run();
  await run();
  assert.deepEqual(attempts,[["test","pkg",{target:{bootId:"origin"},retry:true}]]);
  assert.deepEqual(states,[true]);
  release(false);
  await first;
  assert.deepEqual(states,[true,false]);
  assert.match(source,/showAudioCheck && \(\s*<WorkflowConfirm[\s\S]*?busy=\{audioChecking\}[\s\S]*?onConfirm=\{retryAudioSync\}/);
  assert.doesNotMatch(source,/已停止，重新检查并同步|停止播放后同步|请在电台\/播放器中停止播放/);
});

test("component generation uses the current Agent and the shared PetUI tools", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /请使用 PetUI.*\$petui/);
  assert.match(component, /authoring\.skillPath/);
  assert.match(component, /authoring\.command/);
  assert.match(component, /navigator\.clipboard\.writeText\(invocationExample\)/);
  assert.doesNotMatch(component, /launch_agent_with_prompt|选择创作 Agent/);
});

test("invalid formal local components are blocked before direct device sync", () => {
  const component = readSource("ComponentCenter.jsx");
  const library = readFileSync(join(srcDir, "../src-tauri/src/component_library.rs"), "utf8");

  assert.match(component, /function localInstallBlockedReason/);
  assert.match(component, /正式本地组件暂时不能同步/);
  assert.match(component, /正式本地组件校验失败/);
  assert.match(component, /validationErrors/);
  assert.match(library, /pub valid: bool/);
  assert.match(library, /pub validation_errors: Vec<String>/);
});

test("component center matches formal library paths across Windows and POSIX separators", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /function pathContainsComponentId/);
  assert.match(component, /replaceAll\("\\\\", "\/"\)|replace\(\/\\\\\\\\\/g, "\/"\)/);
  assert.match(component, /function matchesLibraryPath/);
  assert.match(component, /matchesLibraryPath\(component, otaPendingPath\)/);
  assert.match(component, /matchesLibraryPath\(component, clawpkgPath\)/);
  assert.doesNotMatch(component, /includes\(`\/\$\{d\.id\}`\)/);
});

test("tauri no longer exposes a component-generation terminal launcher", () => {
  const tauri = readFileSync(join(srcDir, "../src-tauri/src/lib.rs"), "utf8");
  assert.doesNotMatch(tauri, /async fn launch_agent_with_prompt/);
  assert.doesNotMatch(tauri, /dangerously-bypass-approvals-and-sandbox/);
  assert.match(tauri, /install_widget_skill/);
});

test("petui installer updates every supported Agent from one bundled skill", () => {
  const tauri = readFileSync(join(srcDir, "../src-tauri/src/lib.rs"), "utf8");
  assert.match(tauri, /const SKILL_NAME: &str = "petui"/);
  const installer = readFileSync(join(srcDir, "../src-tauri/src/petui_skill.rs"), "utf8");
  assert.doesNotMatch(installer, /LEGACY_SKILL_NAMES|remove_dir_all\(&legacy/);
  assert.match(installer, /PetuiSkill::managed\(&backup\)/);
  assert.match(tauri, /agent: "ChatGPT（Codex）"/);
  assert.match(tauri, /agent: "Claude"/);
  assert.match(tauri, /agent: "OpenClaw"/);
  assert.match(tauri, /agent: "MiMoCode \/ Agent Skills"/);
  assert.match(tauri, /agent: "Gemini CLI"/);
  assert.match(tauri, /agent: "Cursor"/);
  assert.match(tauri, /home_dir: "\.codex"/);
  assert.match(tauri, /home_dir: "\.claude"/);
  assert.match(tauri, /home_dir: "\.openclaw"/);
  assert.match(tauri, /home_dir: "\.agents"/);
  assert.match(tauri, /home_dir: "\.gemini"/);
  assert.match(tauri, /home_dir: "\.cursor"/);
  assert.match(installer, /skills_root\.join\(SKILL_NAME\)/);
});

test("tauri SSH clawpkg install checks host ssh and tar commands up front", () => {
  const tauri = readFileSync(join(srcDir, "../src-tauri/src/lib.rs"), "utf8");
  assert.match(tauri, /fn require_host_command/);
  assert.match(tauri, /require_host_command\("tar"/);
  assert.match(tauri, /require_host_command\("ssh"/);
  assert.match(tauri, /Command::new\(&tar_bin\)/);
  assert.match(tauri, /Command::new\(&ssh_bin\)/);
});

test("petui routes game/tool requests and publishes only validated formal components", () => {
  const skillRoot = join(srcDir, "../skills/petui");
  const widgetSkill = readFileSync(join(skillRoot, "SKILL.md"), "utf8");
  const contract = readFileSync(join(skillRoot, "references/contract.md"), "utf8");
  const publisher = readFileSync(join(skillRoot, "scripts/publish_generated_widget.py"), "utf8");
  const gameplaySmoke = readFileSync(join(skillRoot, "scripts/smoke_test_widget_game.py"), "utf8");
  assert.match(widgetSkill, /name: petui/);
  assert.match(widgetSkill, /判断需求属于 `game` 还是 `tool`/);
  assert.match(widgetSkill, /不得把不支持的游戏静默替换成 Flappy Bird/);
  assert.match(widgetSkill, /petui validate <component\.hachiapp>/);
  assert.match(widgetSkill, /smoke_test_widget_game\.py/);
  assert.match(widgetSkill, /petui publish <component\.hachiapp>/);
  assert.match(widgetSkill, /素材配额按运行模式区分/);
  assert.match(widgetSkill, /开始、每个玩法动作的即时可见反馈、自动推进、得分或进展、成功\/失败结算和重开/);
  assert.match(widgetSkill, /优化、修复或继续迭代现有组件时[\s\S]*?保留它的 `component\.json\.id`/);
  assert.match(widgetSkill, /打开同一个组件卡片并点击“保存并同步”/);
  assert.match(contract, /`buttons\.json` 最多 8 条/);
  assert.match(contract, /button\.sw1\.short_press/);
  assert.match(contract, /joystick\.up/);
  assert.match(contract, /joystick\.down/);
  assert.match(contract, /左.*`knob\.rotate_ccw`/);
  assert.match(contract, /右.*`knob\.rotate_cw`/);
  assert.match(contract, /SW1.*开始\/重新开始/);
  assert.match(widgetSkill, /游戏优先将方向动作放到四向摇杆/);
  assert.match(widgetSkill, /先完成素材再写 runtime 引用/);
  assert.match(widgetSkill, /不是把 JPEG\/WebP 改扩展名/);
  assert.match(contract, /每个 PNG 必须被 `runtime\/widget\.json scene\.sprites` 精确引用/);
  assert.match(widgetSkill, /`component\.json\.description` 用 1-2 句说明游戏目标、核心规则和结束条件/);
  assert.match(contract, /组件中心会根据 `buttons\.json` 另行展示实际操作方法/);
  assert.match(contract, /新游戏核心元素 PNG 优先/);
  assert.match(contract, /玩法自测发布门槛/);
  assert.match(contract, /knob\.rotate_cw/);
  assert.match(contract, /\.staging.*不是“草稿库”/);
  assert.match(publisher, /os\.replace\(staged_package, destination\)/);
  assert.match(publisher, /smoke_test_game\(staged_package\)/);
  assert.match(gameplaySmoke, /resultReached/);
  assert.match(gameplaySmoke, /restartPath/);
});

test("PetUI preparation is lazy and shared across drawer opens", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /if \(!active \|\| !createDrawerOpen\) return undefined;[\s\S]*?authoringRequest\.current \?\?= invoke\("prepare_petui_authoring"\)[\s\S]*?\}, \[active, createDrawerOpen\]\)/);
  assert.match(component, /正在同步 PetUI 创作技能/);
  assert.doesNotMatch(component, /检查创作环境|handleInstallSkill|invoke\("install_widget_skill"\)/);
});

test("create drawer can build an existing project and open its preview", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /function CreateComponentDrawer\b/);
  assert.match(component, /打开你正在使用的 Agent/);
  assert.match(component, /构建并试玩/);
  assert.match(component, /invoke\("build_petui_project", \{ project \}\)[\s\S]*?openComponent\(buildLibraryComponent\(entry\)\)/);
  assert.match(component, /刷新组件库/);
});

test("component center CSS has new library rules and no old layout rules", () => {
  const styles = readSource("styles.css");
  const component = readSource("ComponentCenter.jsx");

  // New rules must exist
  assert.match(styles, /\.component-library-section\s*\{/);
  assert.match(styles, /\.component-library-grid\s*\{/);
  assert.match(styles, /\.component-center-workspace\s*\{/);
  assert.match(component, /className="component-center-workspace"/);
  assert.doesNotMatch(component, /component-center-pixel|pixel-console/);
  assert.match(styles, /\.component-center-drawer\s*\{/);
  assert.match(styles, /\.component-center-drawer-backdrop\s*\{/);
  assert.doesNotMatch(styles, /device-widget-overview|device-widget-menu|device-widget-browser/);

  // Old Plan 4 layout rules must be gone
  assert.doesNotMatch(styles, /\.component-center-grid-layout\s*\{/);
  assert.doesNotMatch(styles, /\.component-center-preview-aside\s*\{/);
  assert.doesNotMatch(styles, /\.component-center-preview-empty\s*\{/);

  // Current formal-library controls stay styled; obsolete draft hooks stay gone.
  assert.match(styles, /\.candidate-card__actions/);
  assert.match(styles, /\.candidate-card__delete/);
  assert.doesNotMatch(styles, /\.component-library-location|\.component-clawpkg-dropzone/);
  assert.doesNotMatch(styles, /\.component-drafts__refresh/);
  assert.doesNotMatch(styles, /\.component-store-card--draft/);
});

test("library grid ends with a CreateNewCard placeholder tile", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /function CreateNewCard\s*\(/);
  assert.match(component, /candidate-card--create/);
  assert.match(component, /<CreateNewCard/);
  // CreateNewCard must appear after the filtered library map inside component-library-grid
  assert.match(component, /filteredLibraryItems\.map[\s\S]*?<CreateNewCard/);
});

test("CreateNewCard calls setCreateDrawerOpen when clicked", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /CreateNewCard[\s\S]*?onClick.*setCreateDrawerOpen\(true\)/);
});

test("handwritten preview metadata cannot restore retired builtin packages", () => {
  const data = readSource("fixtures.js");
  assert.match(data, /export const BUILTIN_COMPONENT_CENTER/);
  assert.doesNotMatch(data, /drink-reminder|token-usage|hope-train/);
  assert.match(data, /completeBuiltinCatalog\(BUILTIN_COMPONENT_CENTER.components\)/);
  assert.match(data, /two-key-pong/);
  assert.match(data, /block-combo/);
  assert.match(data, /snake-turn/);
  assert.match(data, /flappy-bird/);
  assert.match(data, /tomato-clock/);
  assert.match(data, /像素方块/);
  assert.match(data, /像素贪吃蛇/);
  assert.match(data, /Flappy Bird/);
  assert.match(data, /双键接球/);
  assert.doesNotMatch(data, /蛙蛙养成/);
  assert.doesNotMatch(data, /falling-catch|接住星星|catch\.left|catch\.right|catch\.start/);
  assert.doesNotMatch(data, /ten-second-tap|5秒连点|10秒连点/);
  assert.equal((data.match(/createdAt:/g) || []).length, 5);
  assert.doesNotMatch(data, /mediaSource: musicWidget.media.source/); // retired package is not bundled
  assert.match(data, /gameType: "blocks"/);
  assert.match(data, /gameType: "snake"/);
  assert.match(data, /gameType: "flappy"/);
  assert.match(data, /番茄钟/);
  assert.doesNotMatch(data, /slack-off-countdown/);
  assert.doesNotMatch(data, /摸鱼倒计时/);
  assert.equal((data.match(/kind: "game"/g) || []).length, 4);
  // The catalog discovers 想法与待办 from its bundle. Wooden-fish is a native instrument.
  assert.equal((data.match(/kind: "tool"/g) || []).length, 4); // Retired packages are excluded.
  assert.match(data, /instrumentSource: woodenFishWidget.instrument.source/);
  assert.match(data, /computerManifest, computerWidget, computerBindings/);
  assert.doesNotMatch(data, /builtin-clawpkgs\/upcoming-todos/);
  assert.ok(data.indexOf("...localDataComponents[0]") > data.indexOf('id: "stock-watchlist"'));
  assert.equal((data.match(/visualStyle: "pixel"/g) || []).length, 5);
  assert.equal((data.match(/visualLayout: "tool"/g) || []).length, 1);
  assert.match(data, /event: "button\.sw1\.short_press"/);
  assert.match(data, /button\.sw2\.short_press/);
  assert.doesNotMatch(data, /event: "button\.sw3\.short_press"/);
  assert.match(data, /joystick\.up/);
  assert.match(data, /joystick\.down/);
  assert.match(data, /shift_left/);
  assert.match(data, /shift_right/);
  assert.match(data, /flappy\.flap/);
  assert.match(data, /tomato\.start_pause/);
  assert.match(data, /knob\.rotate_ccw/);
  assert.match(data, /P4 通用组件运行时/);
  assert.doesNotMatch(data, /promptBuilder|componentGenerator|replacementPreview/);
});

test("Flappy Bird is shipped as a complete installable builtin template", () => {
  const packageRoot = join(srcDir, "../builtin-clawpkgs/flappy-bird");
  const manifest = JSON.parse(readFileSync(join(packageRoot, "component.json"), "utf8"));
  const negativeScreen = JSON.parse(
    readFileSync(join(packageRoot, "negative-screen.json"), "utf8"),
  );
  const buttons = JSON.parse(readFileSync(join(packageRoot, "buttons.json"), "utf8"));
  const runtime = JSON.parse(readFileSync(join(packageRoot, "runtime/widget.json"), "utf8"));
  const share = JSON.parse(readFileSync(join(packageRoot, "share.json"), "utf8"));

  assert.equal(manifest.id, "flappy-bird");
  assert.equal(manifest.name, "像素飞鸟");
  assert.equal(manifest.kind, "game");
  assert.equal(negativeScreen.dashboard.visualSprite, "flappy");
  assert.equal(runtime.game.type, "flappy");
  assert.deepEqual(runtime.game.actions, { flap: "flappy.flap" });
  assert.deepEqual(
    buttons.map((binding) => binding.action),
    ["flappy.flap", "session.pause"],
  );
  assert.match(share.summary, /拍翅.*穿过管道.*结束/);
});

test("tauri formal-library delete wiring is guarded by the component library module", () => {
  const tauri = readFileSync(join(srcDir, "../src-tauri/src/lib.rs"), "utf8");
  const library = readFileSync(join(srcDir, "../src-tauri/src/component_library.rs"), "utf8");
  assert.match(tauri, /async fn delete_component_from_library/);
  assert.match(tauri, /delete_component_from_library,/);
  assert.match(library, /component_root\.parent\(\) != Some\(root\.as_path\(\)\)/);
  assert.match(library, /拒绝删除正式组件库之外的路径/);
  assert.match(tauri, /"屏幕点击"\s*=>\s*\("屏幕区域",\s*"screen\.region\.tap"\)/);
});

test("tauri formal-library listing exposes preview and source metadata", () => {
  const library = readFileSync(join(srcDir, "../src-tauri/src/component_library.rs"), "utf8");
  assert.match(library, /pub struct ComponentLibraryEntry/);
  assert.match(library, /pub description:\s*String/);
  assert.match(library, /pub buttons:\s*Vec<serde_json::Value>/);
  assert.match(library, /pub version_hash:\s*String/);
  assert.match(library, /pub struct ComponentLibrarySnapshot/);
  assert.match(library, /pub library_path:\s*String/);
});

test("component center omits the manual formal-library import flow", () => {
  const component = readSource("ComponentCenter.jsx");
  const tauri = readFileSync(join(srcDir, "../src-tauri/src/lib.rs"), "utf8");
  assert.doesNotMatch(component, /function importClawpkgToLibrary/);
  assert.doesNotMatch(component, /invoke\("import_component_to_library"/);
  assert.doesNotMatch(component, /openDialog|handleClawpkgDrop|handleClawpkgFilePick/);
  assert.doesNotMatch(tauri, /import_component_to_library/);
  assert.match(component, /async function installClawpkgFromPath/);
});

test("component install keeps its button map package-owned without replacing device navigation", () => {
  const component = readSource("ComponentCenter.jsx");
  const tauri = readFileSync(join(srcDir, "../src-tauri/src/lib.rs"), "utf8");
  const firmware = readFileSync(join(srcDir, "../../firmware/main/pet_p4_input.c"), "utf8");
  const miniapp = readFileSync(join(srcDir, "../../firmware/main/pet_p4_miniapp.c"), "utf8");
  const bindingLabels = readFileSync(join(srcDir, "component-center/binding-labels.js"), "utf8");
  const widgetTransaction = readFileSync(join(srcDir, "../src-tauri/src/usb_serial/widget_transaction.rs"), "utf8");
  assert.doesNotMatch(component, /buildComponentButtonConfigBindings/);
  assert.doesNotMatch(component, /invoke\("button_config_signal"/);
  assert.doesNotMatch(component, /applyComponentButtonConfig/);
  assert.doesNotMatch(component, /DEVICE_BUTTON_CONFIG_STORAGE_KEY/);
  assert.match(component, /globalExitBinding\.status === "loading"/);
  assert.match(component, /globalExitBinding\.status === "error"/);
  assert.match(component, /bindingOverrides: options.bindingMap \|\| buildBindingOverridesForInstall\(component\)/);
  assert.match(firmware, /dispatch_component_binding_event/);
  assert.match(firmware, /active_global_priority_binding/);
  assert.match(firmware, /if \(component_system_action\(component_action\)\) return false/);
  assert.match(bindingLabels, /COMPONENT_SYSTEM_ACTIONS/);
  assert.match(widgetTransaction, /bindings\.retain/);
  assert.match(firmware, /strcmp\(state->screen_page, "app"\) != 0/);
  assert.match(firmware, /pet_p4_miniapp_resolve_input/);
  assert.match(firmware, /strcmp\(binding->action, "miniapp_action"\)/);
  assert.match(miniapp, /bool pet_p4_miniapp_resolve_input/);
  const removeBody = tauri.slice(
    tauri.indexOf("async fn remove_widget_from_device"),
    tauri.indexOf("fn canonical_binding_for_control"),
  );
  assert.doesNotMatch(removeBody, /reset_input_config/);
});

test("waiting-usb auto-retry waits for the USB handshake and reconciles against the live board", () => {
  const component = readSource("ComponentCenter.jsx");
  const poll = component.slice(
    component.indexOf("otaPendingOptionsRef.current = otaPendingOptions;"),
    component.indexOf("async function checkUnconfirmedInstall"),
  );
  const installBody = component.slice(
    component.indexOf("async function performOtaInstall"),
    component.indexOf("async function installBuiltinToDevice"),
  );

  assert.match(poll, /const ok = Boolean\(status\?\.connected && liveBoardDeviceId\);/);
  assert.match(poll, /localComponentsRef\.current\.find\(/);
  assert.match(poll, /const pendingOptions = otaPendingOptionsRef\.current;/);
  assert.match(poll, /reconcileUsbTarget: true/);
  assert.match(poll, /await performOtaInstallRef\.current\(/);
  assert.doesNotMatch(poll, /eslint-disable-next-line react-hooks\/exhaustive-deps/);
  assert.match(installBody, /if\(options\.target&&!reconcileUsbTarget&&inventoryTargetKey\(options\.target\)!==inventoryTargetKey\(targetRef\.current\)\)/);
  assert.match(installBody, /throw new Error\(USB_HANDSHAKE_PENDING_ERROR\)/);
  assert.match(installBody, /msg\.includes\(USB_HANDSHAKE_PENDING_ERROR\)\)\s*\) \{\s*setOtaPhase\("waiting-usb"\)/);
});

test("Wi-Fi component install modal shows Wi-Fi copy and omits empty byte count when transferredBytes is absent", () => {
  const component = readSource("ComponentCenter.jsx");
  assert.match(component, /const isWifiInstall = otaPendingOptions\?\.target\?\.transport === "wifi";/);
  const modal = component.slice(
    component.indexOf('<section className="ota-modal">'),
    component.indexOf("</section>", component.indexOf('<section className="ota-modal">')),
  );
  assert.match(modal, /isWifiInstall\s*\?\s*"Wi-Fi 组件安装"\s*:\s*"USB OTA 安装"/);
  assert.match(modal, /isWifiInstall\s*\?\s*"正在校验资源包并连接设备，请保持 Wi-Fi 连接…"\s*:\s*"正在校验资源包并连接设备，请保持 USB 连接…"/);
  assert.match(modal, /otaResult\.transferredBytes != null \? \(\s*<>已推送 <strong>\{otaResult\.transferredBytes\}<\/strong> bytes 到设备负一屏。<\/\>[\s\S]*?组件已推送到设备负一屏。/);
  assert.match(component, /setOtaProgress\(null\);\s*setOtaPhase\("installing"\);/);
});
