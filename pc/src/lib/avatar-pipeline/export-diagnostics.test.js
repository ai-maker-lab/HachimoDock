import test from "node:test";
import assert from "node:assert/strict";

const basic = { stage: "load", code: "VIDEO_INSPECTION_DECODE_ERROR", family: "welcome", source: "media_error" };
const payload = new TextEncoder().encode("<html>private provider error</html>");

async function fixture(t, storage, indexedDB) {
  for (const [key, value] of Object.entries({localStorage: storage, indexedDB})) {
    const previous = Object.getOwnPropertyDescriptor(globalThis, key);
    Object.defineProperty(globalThis, key, { value, configurable: true });
    t.after(() => {
      if (previous) Object.defineProperty(globalThis, key, previous);
      else delete globalThis[key];
    });
  }
  return import("./export-diagnostics.js?test=" + encodeURIComponent(t.name));
}

test("fresh installations export without opening a journal or creating any storage", async t => {
  let opens = 0, writes = 0;
  const diagnostics = await fixture(t, {getItem(){return null;}, setItem(){writes++;}},
    {databases: async () => [], open(){opens++; throw Error("unexpected open");}});
  assert.deepEqual(await diagnostics.getAppearanceDiagnostics(), []);
  assert.equal(opens, 0);
  assert.equal(writes, 0);
});

test("old untrusted caches are filtered on read and deduplicated without any identifiers", async t => {
  const unsafe = {
    ...basic, timestampMs: "private", family: "private", bytes: 104857601, readyState: -1,
    mediaErrorCode: 5, networkState: 4, durationMs: 86400001, width: "123", height: 65536,
    container: "private", structure: "private", codec: "private", source: "private",
    url: "https://example.invalid", taskId: "private", message: "private",
  };
  const stored = JSON.stringify([null, unsafe, unsafe, {...basic, stage: "private"}, {...basic, code: "private"},
    {...basic, code: "VIDEO_INSPECTION_ABORTED"}, {...basic, code: "VIDEO_INSPECTION_LOCAL_ERROR", timestampMs: 17}]);
  const diagnostics = await fixture(t, {getItem: () => stored});
  const rows = await diagnostics.getAppearanceDiagnostics();
  assert.equal(rows.length, 2);
  assert.equal(rows[0].timestampMs, 17);
  assert.deepEqual(rows[1], {
    timestampMs: 0, family: "unknown", stage: "load", code: "VIDEO_INSPECTION_DECODE_ERROR",
    source: "unknown", container: "unknown", structure: "unknown", codec: "unknown",
    mediaErrorCode: null, readyState: null, networkState: null, bytes: null,
    durationMs: null, width: null, height: null,
  });
  assert.doesNotMatch(JSON.stringify(rows), /private|example|taskId|message/);
});

test("blocked storage and throwing media getters retain in-memory evidence but no raw error", async t => {
  const denied = () => { throw new Error("private storage error"); };
  const diagnostics = await fixture(t, {getItem: denied, setItem: denied}, {open: denied});
  const video = {
    get duration() { return denied(); }, videoWidth: 640, videoHeight: 480,
    readyState: 0, networkState: 3, error: {code: 4, message: "private"},
  };
  const row = diagnostics.recordInspectionFailure(basic, video, payload);
  assert.equal(row.durationMs, null);
  assert.equal(row.readyState, 0);
  assert.equal(row.container, "html");
  assert.equal(row.bytes, payload.length);
  assert.equal(row.mediaErrorCode, 4);
  const first = await diagnostics.getAppearanceDiagnostics();
  assert.deepEqual(first, [row]);
  first[0].family = "private";
  assert.deepEqual(await diagnostics.getAppearanceDiagnostics(), [row]);
  assert.doesNotMatch(JSON.stringify(row), /private/);
});

test("inspection diagnostics keep at most 100 records and persist only sanitized fields", async t => {
  let saved;
  const diagnostics = await fixture(t, {getItem: () => "[damaged", setItem(_, value) {saved = value;}});
  for (let n = 1; n <= 112; n++) {
    diagnostics.recordInspectionFailure({...basic, family: "PRIVATE", secret: "PRIVATE"},
      {videoWidth: n, duration: 1.0021, error: {message: "PRIVATE"}}, payload);
  }
  const rows = await diagnostics.getAppearanceDiagnostics();
  assert.equal(rows.length, 100);
  assert.equal(JSON.parse(saved).length, 100);
  assert.equal(Math.min(...rows.map(row => row.width)), 13);
  assert.ok(rows.every(row => row.family === "unknown" && row.durationMs === 1002));
  assert.doesNotMatch(saved, /private|secret|errorMessage/i);
});
