// Standalone, isolated WebKit/IndexedDB check. No desktop profile or real network.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { webkit } from "playwright";

const bundle = await build({
  stdin: {
    contents: 'export {getAppearanceDiagnostics, recordInspectionFailure} from "./export-diagnostics.js"; ' +
      'export {inspectVideo, videoInspectionFailure} from "./quality.js";',
    resolveDir: fileURLToPath(new URL(".", import.meta.url)),
  },
  bundle: true, format: "iife", globalName: "diagnostics", write: false,
});
const browser = await webkit.launch({ proxy: { server: "http://127.0.0.1:9" } });
try {
  const page = await browser.newPage({ serviceWorkers: "block" });
  const origin = "http://localhost/inspection-fixture";
  await page.route("**/*", route => route.request().url() === origin
    ? route.fulfill({ contentType: "text/html", body: "<!doctype html>" })
    : route.abort());
  await page.goto(origin);
  await page.addScriptTag({content: bundle.outputFiles[0].text});
  const result = await page.evaluate(async () => {
    const dbName = "pet-avatar-generation";
    const { inspectVideo, videoInspectionFailure, getAppearanceDiagnostics } = diagnostics;
    const empty = await getAppearanceDiagnostics();
    const existing = await indexedDB.databases();
    const db = await new Promise((resolve, reject) => {
      const request = indexedDB.open(dbName, 1);
      request.onupgradeneeded = () => request.result.createObjectStore("jobs");
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
    const basic = {stage:"load", code:"VIDEO_INSPECTION_DECODE_ERROR"};
    const truncated = new Uint8Array([0,0,0,16,102,116,121,112]);
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 5000);
    const live = await inspectVideo(truncated, controller.signal, {family:"done"})
      .then(() => null, error => videoInspectionFailure(error, {details:true}))
      .finally(() => clearTimeout(timer));
    if (live?.code !== basic.code) throw Error("Expected WebKit media error on a truncated MP4");
    await new Promise((resolve, reject) => {
      const tx = db.transaction("jobs", "readwrite");
      const store = tx.objectStore("jobs");
      const ref = tag => ({tag, byteLength:truncated.length});
      const old = {...basic, message:"private", url:"https://example.invalid"};
      store.put({id:"private", createdAt:123, actions:{
        welcome:{inspectionFailure:old, videoRef:ref("failed")},
        working:{videoRef:ref("successful")},
        "touch.what":{inspectionFailure:old, videoRef:{tag:"oversized", byteLength:70 * 1024 * 1024}},
        done:{inspectionFailure:live, videoRef:ref("new")},
      }}, "current");
      store.put(truncated, 'clip:"current":failed');
      store.put(truncated, 'clip:"current":successful');
      store.put(truncated, 'clip:"current":new');
      store.put({actions:{error:{inspectionFailure:old, videoBytes:new TextEncoder().encode("<html>private")}}},
        "archive:legacy");
      store.put({actions:{"idle.playing":{inspectionFailure:old, videoRef:ref("older")},
        "idle.default":{inspectionFailure:old, videoRef:ref("limited")}}}, "archive:selected");
      store.put(truncated, 'clip:"archive:selected":older');
      store.put(truncated, 'clip:"archive:selected":limited');
      store.put({key:"archive:selected", localInspectionNotice:"private"}, "summary:archive:selected");
      store.put({actions:{welcome:{inspectionFailure:old}}}, "archive:unrelated");
      store.put({key:"archive:unrelated", finished:true, localInspectionNotice:""}, "summary:archive:unrelated");
      store.put({videoBytes:truncated, taskId:"private"}, "single:private");
      tx.oncomplete = resolve;
      tx.onabort = () => reject(tx.error);
    });
    db.close();
    const keys = [], modes = [];
    const { get } = IDBObjectStore.prototype;
    const { transaction } = IDBDatabase.prototype;
    IDBObjectStore.prototype.get = function(key) {keys.push(key); return get.apply(this, arguments);};
    IDBDatabase.prototype.transaction = function(...args) {
      const tx = transaction.apply(this, args);
      modes.push(tx.mode);
      return tx;
    };
    const rows = await getAppearanceDiagnostics();
    const firstKeys = keys.slice();
    for (let i = 0; i < 105; i++) {
      diagnostics.recordInspectionFailure({...basic, family:"done", source:"media_error"}, {videoWidth:i}, truncated);
    }
    const full = await getAppearanceDiagnostics();
    return {empty, existing, rows, keys:firstKeys, modes, count:full.length,
      preserved:full.some(row => row.family === "welcome" && row.timestampMs === 0)};
  });
  assert.deepEqual(result.empty, []);
  assert.deepEqual(result.existing, []);
  assert.ok(result.modes.length && result.modes.every(mode => mode === "readonly"));
  assert.deepEqual(result.keys, ["current", 'clip:"current":failed', "archive:selected",
    'clip:"archive:selected":older', 'clip:"archive:selected":limited', "archive:legacy"]);
  const { rows } = result;
  assert.equal(rows.length, 6);
  assert.equal(result.count, 100);
  assert.equal(result.preserved, true);
  assert.equal(rows[0].family, "done");
  assert.ok([3, 4].includes(rows[0].mediaErrorCode));
  assert.equal(rows[0].source, "media_error");
  assert.equal(rows[0].stage, "load");
  assert.equal(rows[0].structure, "truncated");
  assert.ok(rows.slice(1).every(row => row.timestampMs === 0 && row.source === "unknown"));
  assert.equal(rows.find(row => row.family === "welcome").structure, "truncated");
  assert.equal(rows.find(row => row.family === "touch.what").structure, "unknown");
  assert.doesNotMatch(JSON.stringify(rows), /private|example|archive:|clip:|current/);
  console.log("PASS WebKit: fresh origin, read-only legacy/current/archived tasks, bounded clip probes, redaction and deduplication");
  console.log("Synthetic truncated MP4", rows[0]);
} finally {
  await browser.close();
}
