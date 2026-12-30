import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const read = path => readFileSync(new URL(path, import.meta.url), "utf8");

test("setup completes only after successful awaited navigation and remains retryable", async () => {
  const source = read("./DeviceSetup.jsx");
  const body = source.match(/const finish = useCallback\(async \(\) => \{([\s\S]*?)\n  \}, \[onComplete\]\)/)[1];
  const ref = { current: false };
  let attempts = 0;
  const finish = new Function("completedRef", "onComplete", `return async()=>{${body}}`)(ref, async () => {
    if (++attempts === 1) throw Error("read failed");
  });
  await assert.rejects(finish()); assert.equal(ref.current, false);
  await finish(); assert.equal(ref.current, true);
  await finish(); assert.equal(attempts, 2);
  assert.match(read("./App.jsx"), /await handleSetupComplete\(\)/);
  assert.doesNotMatch(read("./App.jsx"), /if \(isSetup\)\s*\{\s*return/);
});

test("page visibility controls component observers without unmounting active work", () => {
  const app = read("./App.jsx"), center = read("./ComponentCenter.jsx");
  assert.match(app, /componentsVisited \|\| view === "components"/);
  assert.match(app, /apiVisited \|\| view === "api"/);
  assert.match(center, /if \(!active\) return;\s*refreshComponentLibrary/);
  assert.match(center, /if \(!active \|\| !componentLibraryPath\)/);
  assert.match(center, /if\(!active \|\| !liveInventoryTarget\)/);
  assert.match(read("./component-center/CommunityCenter.jsx"), /if\(!active \|\| !\[/);
});

test("persona close paths share dirty protection and accessible dialog focus", () => {
  const modal = read("./PersonaVoiceModal.jsx");
  assert.match(modal, /useDialogFocus\(requestClose/);
  assert.match(modal, /role="dialog" aria-modal="true"/);
  assert.match(modal, /JSON.stringify\(form\) !== JSON.stringify\(savedForm\)/);
  assert.doesNotMatch(modal, /onClick=\{onClose\}/);
  assert.match(modal, /全局音量已保存，但人设与音色未完成保存/);
});

test("firmware progress survives expected USB disappearance", () => {
  assert.match(read("./shell/FirmwareUpdateNavItem.jsx"), /pending \|\| \(!showRollback && \(disposition === "update" \|\| wifiUpdate \|\| requiresBoardChoice\)\)/);
  assert.match(read("./shell/FirmwareUpdateNavItem.jsx"), /currentFirmwareCompletion\(usb, completed\)/);
  assert.match(read("./lib/firmware-version.js"), /completed\?\.boardDeviceId === usb.boardDeviceId && completed.connectionId === usb.connectionId/);
  assert.match(read("./shell/FirmwareUpdateNavItem.jsx"), /const pending = Boolean\(progress\)/);
});

test("cancelled native exit never stops background runtimes", () => {
  const native=read("../src-tauri/src/lib.rs");
  const start=native.indexOf("app.run(move |app_handle, event|");
  const exit=native.slice(start,native.indexOf("#[cfg(all(target_os",start));
  assert.match(exit,/RunEvent::ExitRequested[\s\S]*?request_exit\(app_handle\)\{api.prevent_exit\(\);\}/);
  const cancelled=exit.split("match event {")[1].split("RunEvent::Exit =>")[0];
  assert.doesNotMatch(cancelled,/UsbSerialManager>\(\)\.shutdown\(\)|stop_background_runtimes_on_exit|(?:client_activity|realtime_chat_log)::flush|Supervisor>\(\).close\(\)/);
  const committed=exit.split("RunEvent::Exit =>")[1].split("_ =>")[0];
  assert.match(committed,/^\s*\{\s*app_handle.state::<startup_supervision::Supervisor>\(\).close\(\);\s*if owns_runtime.load\(Ordering::Acquire\) \{\s*app_handle\.state::<usb_serial::UsbSerialManager>\(\)\.shutdown\(\);\s*stop_background_runtimes_on_exit\(\);\s*client_activity::native\("desktop", "exit", "info"\);\s*client_activity::flush\(\);\s*\}\s*realtime_chat_log::flush\(\);\s*\},/);
  assert.match(exit,/if cfg!\(feature = "composer-diagnostic"\) \{ return; \}/);
  assert.equal(exit.match(/stop_background_runtimes_on_exit/g).length,1);
});

test("API configured badges count persisted values, not unsaved input", () => {
  const source = read("./ApiSettings.jsx");
  assert.match(source, /providerCredentialsConfigured\(provider.id, savedVideoConfigs\[provider.id\]\)/);
  assert.doesNotMatch(source, /providerCredentialsConfigured\(provider.id, videoConfigs\[provider.id\]\)/);
  assert.ok(source.indexOf('saveProviderConfig(providerId, persistedProviderConfig(config))')
    < source.indexOf('setSavedVideoConfigs(current'));
});

test("async credential persistence cannot admit duplicate single-state generations", () => {
  const source=read("./AppearanceDetail.jsx");
  const claim = source.indexOf("if (!claimAction(job)) return");
  assert.ok(claim > 0 && claim < source.indexOf("await persistSingleStateProviderConfig()"));
  assert.match(source,/finally \{\s*publishAction\(job, outcome [^\n]+\n\s*setExitReason\(exitId, ""\)/);
  const wizard=read("./CustomAvatarWizard.jsx");
  const guard=wizard.indexOf("if (!mountedRef.current || epoch !== submissionEpoch.current)");
  assert.ok(guard > wizard.indexOf("await persistConfig()") && guard < wizard.indexOf("startGenerationTask({"));
});
