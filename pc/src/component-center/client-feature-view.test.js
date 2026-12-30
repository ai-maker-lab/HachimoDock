import test from "node:test";
import assert from "node:assert/strict";
import {featureView} from "./component-features.js";
import {builtinFeatureManifest} from "./feature-manifest.js";
import samples from "../../skills/petui/contracts/feature-compatibility-cases.json" with {type: "json"};

const base = {id: "meter", label: "本机电平", paths: ["device"], requires: {widgetMicLevel: "level-v1"}};
const manifest = (...features) => ({schemaVersion: 1, runtime: "p4", features});
const project = (item, target) => featureView(manifest(item), target).rows[0];
const caps = {widgetRuntime: "p4", widgetMicLevel: "level-v1"};

test("the card, details and embedded view share a display-only projection for every fixture", () => {
  for (const sample of samples) {
    const profile = builtinFeatureManifest("demo", sample.runtime, sample.app, false);
    const saved = structuredClone(profile);
    for (const {diagnostic, feature, paths} of sample.targets) {
      const view = featureView(profile, diagnostic);
      assert.ok(view.summary.length > 0);
      assert.deepEqual(view.rows.map(item => item.id), sample.ids);
      assert.deepEqual(view.rows.find(item => item.id === feature).paths, paths);
      for (const row of view.rows) {
        const item = profile.features.find(source => source.id === row.id);
        assert.equal(row.label, item.label);
        assert.ok(row.detail.length > 0);
        if (item.grant) assert.ok(row.detail.includes(item.grant));
        for (const key of [...Object.keys(item.requires ?? {}), ...Object.keys(item.pcRequires ?? {})]) {
          assert.ok(row.evidence.includes(key));
        }
      }
    }
    assert.deepEqual(profile, saved);
  }
});

test("stale diagnostics, absent capabilities and explicit mismatches have different meanings", () => {
  for (const diagnostic of [{connected: false, capabilities: caps}, {ok: false, capabilities: caps}, {}, null]) {
    assert.equal(project(base, diagnostic).paths.device, "unconfirmed");
  }
  assert.equal(project(base, {usbCapabilities: caps}).paths.device, "capabilities-match");
  assert.equal(project(base, caps).paths.device, "capabilities-match");
  assert.equal(project(base, {widgetRuntime: "p4"}).paths.device, "unconfirmed");
  assert.equal(project(base, {...caps, widgetMicLevel: false}).paths.device, "unsupported");
  assert.equal(project(base, {...caps, widgetRuntime: "p5"}).paths.device, "unsupported");
  assert.equal(project(base, {...caps, widgetRuntime: "p5", widgetRuntimes: ["p4"]}).paths.device, "capabilities-match");
});

test("device and PC paths use separate capability requirements and handle Wi-Fi state independently", () => {
  const item = {...base, paths: ["device-wifi", "pc-usb", "paired-pc-wifi"], pcRequires: {widgetData: "list"}};
  const matched = {...caps, widgetData: "list"};
  assert.deepEqual(project(item, {capabilities: matched}).paths, {
    "device-wifi": "network-unconfirmed", "pc-usb": "pc-required", "paired-pc-wifi": "pc-required",
  });
  assert.deepEqual(project(item, {capabilities: matched, wifiConnected: false}).paths, {
    "device-wifi": "offline", "pc-usb": "pc-required", "paired-pc-wifi": "offline",
  });
  const noDevice = featureView(manifest(item), {capabilities: {...matched, widgetMicLevel: false}, wifiConnected: true});
  assert.deepEqual(noDevice.modes, ["pc"]);
  assert.equal(noDevice.rows[0].paths["pc-usb"], "pc-required");
  const noPc = featureView(manifest(item), {capabilities: {...matched, widgetData: false}, wifiConnected: true});
  assert.deepEqual(noPc.modes, ["network"]);
  assert.equal(noPc.rows[0].paths["device-wifi"], "capabilities-match");
});

test("the known hardware board takes precedence and program alternatives do not grant execution", () => {
  const item = {...base, deviceBoards: ["wifi6"], requires: {widgetProgram: "program-a"}};
  const firmwareUpdate = {hardwareBoardModel: "pico", boardModel: "wifi6"};
  const matching = {widgetRuntime: "p4", widgetPrograms: ["program-a"]};
  assert.equal(project(item, {...matching, firmwareUpdate}).paths.device, "unsupported");
  assert.equal(project(item, {...matching, firmwareUpdate: {boardModel: "pico"}}).paths.device, "unsupported");
  assert.equal(project(item, matching).paths.device, "capabilities-match");
  assert.equal(project(item, {widgetRuntime: "p4", widgetPrograms: []}).paths.device, "unconfirmed");
});

test("invalid manifests fail closed, future routes stay unknown and view rows never expose diagnostic payloads", () => {
  for (const invalid of [null, {}, {schemaVersion: 2, features: [base]}, manifest(null, {paths: {}})]) {
    const view = featureView(invalid, caps);
    assert.deepEqual(view.modes, ["unknown"]);
    assert.deepEqual(view.rows, []);
  }
  const item = {...base, paths: ["constructor", "__proto__", "future"]};
  const view = featureView(manifest(item), {boardDeviceId: "not-for-display", capabilities: {...caps, widgetMicLevel: "not-for-display"}});
  assert.deepEqual(view.rows[0].paths, {unknown: "unknown"});
  assert.deepEqual(view.modes, ["unknown"]);
  assert.ok(!JSON.stringify(view).includes("not-for-display"));
});
