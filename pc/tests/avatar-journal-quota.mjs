// Exercise the shipped journal against real IndexedDB, with a private browser origin.
import assert from "node:assert/strict";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, webkit } from "playwright";
import { build } from "esbuild";

const bundle = await build({
  entryPoints: [fileURLToPath(new URL("../src/lib/avatar-pipeline/session.js", import.meta.url))],
  bundle: true, format: "iife", globalName: "journal", write: false,
});
const useWebKit = process.argv.includes("--webkit");
const browser = useWebKit
  ? await webkit.launch({ proxy: { server: "http://127.0.0.1:9" } })
  : await chromium.launch({ executablePath: process.env.PET_TEST_BROWSER_EXECUTABLE });
const files = await mkdtemp(join(tmpdir(), "avatar-journal-"));
try {
  const page = await browser.newPage({ offline: !useWebKit, serviceWorkers: "block" });
  const origin = "http://localhost";
  await page.route(origin + "/fixture", route => route.fulfill({ contentType: "text/html", body: '<!doctype html><input type="file">' }));
  await page.goto(origin + "/fixture");
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
  if (!useWebKit) await checkChromiumQuota(page, origin);
  await checkInterruptedWrites(page);
  await checkClipStorage(page);
  await checkSingleAction(page);
} finally {
  await browser.close();
  await rm(files, { recursive: true, force: true });
}

// Quota overrides require Chrome DevTools. Run the storage checks below on
// both engines, including the WebKit path used by the Mac desktop.
async function checkChromiumQuota(page, origin) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Storage.overrideQuotaForOrigin", { origin, quotaSize: 8 * 1024 ** 2 });

  const results = await page.evaluate(async () => {
    const { beginGenerationSession, saveGenerationSession, loadGenerationSession, listGenerationHistory } = journal;
    const bytes = new Uint8Array(6 * 1024 ** 2);
    for (let i = 0; i < bytes.length; i += 65536) crypto.getRandomValues(bytes.subarray(i, i + 65536));
    const finished = { id: "legacy", appearanceId: "saved", finished: true, phase: "completed",
      manifest: { entries: [{ family: "welcome" }] },
      actions: { welcome: { taskId: "known", videoBytes: bytes, videoUrl: "https://example.invalid/video" } } };
    await beginGenerationSession({ id: "next", actions: {} });

    // Seed an old full-size archive. New checkpoints use the production entry points.
    const db = await new Promise(resolve => {
      const request = indexedDB.open("pet-avatar-generation");
      request.onsuccess = () => resolve(request.result);
    });
    await new Promise((resolve, reject) => {
      const tx = db.transaction("jobs", "readwrite");
      tx.objectStore("jobs").put(finished, "archive:legacy");
      tx.oncomplete = resolve;
      tx.onabort = () => reject(tx.error);
    });
    db.close();
    const failedWrite = async value => {
      try { await saveGenerationSession(value); } catch (error) { return [error.message, error.cause.name]; }
      throw Error("expected journal write to fail");
    };
    const cloneFailure = await failedWrite({ id: "bad", invalid: () => {} });
    const oldBytesAfterCloneFailure = (await loadGenerationSession("archive:legacy")).actions.welcome.videoBytes.byteLength;
    const partial = { ...finished, id: "next", finished: false, phase: "conversion_failed" };
    await saveGenerationSession(partial);
    const legacyAction = (await loadGenerationSession("archive:legacy")).actions.welcome;
    const tooLarge = { ...partial, actions: { ...partial.actions, extra: { videoBytes: bytes.slice() } } };
    const quotaFailure = await failedWrite(tooLarge);
    const recovered = await loadGenerationSession();
    await saveGenerationSession({ ...recovered, finished: true, phase: "completed" });
    await beginGenerationSession({ ...partial, id: "partial", actions: { welcome: { videoBytes: bytes.slice(0, 24), taskId: "paid" } } });
    await beginGenerationSession({ id: "new" });
    const archivedPartial = await loadGenerationSession("archive:partial");
    const history = await listGenerationHistory();
    return { cloneFailure, oldBytesAfterCloneFailure, legacyAction, quotaFailure,
      latestPaidBytes: recovered.actions.welcome.videoBytes.byteLength,
      partialBytes: archivedPartial.actions.welcome.videoBytes.byteLength,
      partialTask: archivedPartial.actions.welcome.taskId,
      summary: history.filter(row => row.finished).map(row => [row.status, row.completed]),
      newFinishedAction: (await loadGenerationSession("archive:next")).actions.welcome };
  });
  assert.equal(results.cloneFailure[1], "DataCloneError");
  assert.doesNotMatch(results.cloneFailure[0], /配额/);
  assert.equal(results.oldBytesAfterCloneFailure, 6 * 1024 ** 2);
  assert.deepEqual(results.legacyAction, { taskId: "known", videoArchived: true });
  assert.deepEqual(results.newFinishedAction, results.legacyAction);
  assert.equal(results.quotaFailure[1], "QuotaExceededError");
  assert.match(results.quotaFailure[0], /付费请求已停止.*配额/);
  assert.equal(results.latestPaidBytes, 6 * 1024 ** 2);
  assert.equal(results.partialBytes, 24);
  assert.equal(results.partialTask, "paid");
  assert.deepEqual(results.summary, [["completed", 1], ["completed", 1]]);
  console.log("PASS: quota recovery, failed-write rollback, archive compaction and paid checkpoint retention");

  const referencePath = join(files, "reference.jpg");
  await writeFile(referencePath, new Uint8Array([1, 2, 3]));
  await page.locator('input[type="file"]').setInputFiles(referencePath);
  const intact = await page.evaluate(async () => {
    const { beginGenerationSession, loadGenerationSession } = journal;
    const file = document.querySelector("input").files[0];
    await beginGenerationSession({ id: "picker", imageFile: file });
    const checkpoint = await loadGenerationSession();
    return { bytes: [...checkpoint.original.bytes], mime: checkpoint.original.mime, hasPicker: "imageFile" in checkpoint };
  });
  assert.deepEqual(intact, { bytes: [1, 2, 3], mime: "image/jpeg", hasPicker: false });

  await rm(referencePath);
  const lost = await page.evaluate(async () => {
    const { saveGenerationSession, beginGenerationSession, loadGenerationSession } = journal;
    const file = document.querySelector("input").files[0];
    const sourceIsGone = await file.arrayBuffer().then(() => false, () => true);
    const original = [...(await loadGenerationSession()).original.bytes];
    await saveGenerationSession({
      id: "picker", imageFile: file, referenceApproved: true,
      reference: { bytes: new Uint8Array([9]), source: file },
      actions: { welcome: { taskId: "previously-paid" } },
    });
    const invalid = await beginGenerationSession({ id: "bad-picker", invalid: () => {} })
      .then(() => null, error => error.cause?.name);
    const afterFailure = await loadGenerationSession("archive:picker");
    const currentAfterFailure = (await loadGenerationSession()).id;
    await beginGenerationSession({ id: "after-picker" });
    const archive = await loadGenerationSession("archive:picker");
    return { sourceIsGone, original, invalid, afterFailure, currentAfterFailure,
      originalUnavailable: archive.originalUnavailable, reference: [...archive.reference.bytes],
      hasPicker: "imageFile" in archive || "source" in archive.reference, paidTask: archive.actions.welcome.taskId };
  });
  assert.deepEqual(lost, { sourceIsGone: true, original: [1, 2, 3], invalid: "DataCloneError",
    afterFailure: null, currentAfterFailure: "picker", originalUnavailable: true, reference: [9],
    hasPicker: false, paidTask: "previously-paid" });
  console.log("PASS: lost picker file cannot block checkpoint writes or discard paid results");

  await cdp.send("Storage.overrideQuotaForOrigin", { origin, quotaSize: 64 * 1024 ** 2 });
}

async function checkClipStorage(page) {
  const benchmark = await page.evaluate(async () => {
    const { beginGenerationSession, saveGenerationSession, loadGenerationSession } = journal;
    const entries = Array.from({ length: 11 }, (_, i) => ({ family: "f" + i }));
    const session = { id: "batch", manifest: { entries }, actions: {}, appearanceId: "pet" };
    await beginGenerationSession(session);
    const proto = IDBObjectStore.prototype;
    const { put, get } = proto;
    let bytes = 0, writes = 0, mediaReads = 0;
    const durations = [];
    proto.put = function (value, key) {
      if (key.startsWith("clip:")) bytes += value.byteLength;
      if (key === "current") {
        writes++;
        for (const action of Object.values(value.actions)) bytes += action.videoBytes?.byteLength || 0;
      }
      return put.apply(this, arguments);
    };
    proto.get = function (key) {
      if (key.startsWith("clip:")) mediaReads++;
      return get.apply(this, arguments);
    };
    const save = async () => {
      const start = performance.now();
      await saveGenerationSession(session);
      durations.push(performance.now() - start);
    };
    try {
      for (const [i, { family }] of entries.entries()) {
        const action = session.actions[family] = { intent: true };
        await save();
        action.taskId = "paid-" + i;
        await save();
        action.videoBytes = new Uint8Array(1024 ** 2).fill(i + 1);
        await save();
        action.validated = true;
        await save();
        action.savedToAppearance = true;
        await save();
      }
      const summary = await loadGenerationSession("current", { metadataOnly: true });
      if (summary.actions.f10.videoBytes.byteLength !== 1024 ** 2) throw Error("missing summary");
      session.phase = "converting";
      await save();
      durations.sort((a,b) => a-b);
      return { bytes, writes, mediaReads, medianMs: durations[28], p95Ms: durations[53] };
    } finally {
      proto.put = put;
      proto.get = get;
    }
  });
  assert.equal(benchmark.bytes, 11 * 1024 ** 2);
  assert.equal(benchmark.writes, 56);
  assert.equal(benchmark.mediaReads, 0);
  console.log("PASS: 11 immutable clips across 56 checkpoints, metadata-only startup", benchmark);

  // Recreating the WebView discards all JS identity caches.
  await page.reload();
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
  const restored = await page.evaluate(async () => {
    const { beginGenerationSession, saveGenerationSession, loadGenerationSession } = journal;
    const current = await loadGenerationSession();
    const intact = Object.values(current.actions).every((action, i) =>
      action.videoBytes.length === 1024 ** 2 && action.videoBytes.every(value => value === i + 1) &&
      action.taskId === "paid-" + i && action.savedToAppearance && !action.videoRef);
    const proto = IDBObjectStore.prototype;
    const put = proto.put;
    let mediaWrites = 0;
    proto.put = function (_, key) {
      if (key.startsWith("clip:")) mediaWrites++;
      return put.apply(this, arguments);
    };
    try {
      await saveGenerationSession(current);
      await saveGenerationSession({ ...current, phase: "completed", finished: true });
    } finally { proto.put = put; }
    const db = await new Promise(resolve => {
      const request = indexedDB.open("pet-avatar-generation");
      request.onsuccess = () => resolve(request.result);
    });
    const getKeys = () => new Promise(resolve => {
      const tx = db.transaction("jobs", "readonly");
      const keys = tx.objectStore("jobs").getAllKeys();
      tx.oncomplete = () => resolve(keys.result.filter(key => key.startsWith('clip:"current":')));
    });
    const afterCompaction = await getKeys();
    const action = { videoBytes: new Uint8Array([1]), taskId: "old" };
    const replacement = { videoBytes: new Uint8Array([2]), taskId: "new", rejectedClip: action };
    await beginGenerationSession({ id: "repair", actions: { welcome: replacement } });
    await beginGenerationSession({ id: "next-task", actions: {} });
    const archive = await loadGenerationSession("archive:repair");
    await beginGenerationSession(archive);
    const keys = await getKeys();
    await new Promise((resolve, reject) => {
      const tx = db.transaction("jobs", "readwrite");
      tx.objectStore("jobs").delete(keys[0]);
      tx.oncomplete = resolve;
      tx.onabort = () => reject(tx.error);
    });
    db.close();
    const missing = await loadGenerationSession().then(() => "", error => error.message);
    const safe = (await loadGenerationSession("archive:repair")).actions.welcome;
    return { intact, mediaWrites, afterCompaction, missing,
      archived: [safe.videoBytes[0], safe.rejectedClip.videoBytes[0], safe.rejectedClip.taskId] };
  });
  assert.equal(restored.intact, true);
  assert.equal(restored.mediaWrites, 0);
  assert.deepEqual(restored.afterCompaction, []);
  assert.match(restored.missing, /不完整.*未重新提交/);
  assert.deepEqual(restored.archived, [2, 1, "old"]);
  console.log("PASS: cold reload, byte-for-byte recovery, archive isolation, missing media and compaction");
}

async function checkInterruptedWrites(page) {
  const result = await page.evaluate(async () => {
    const { loadGenerationSession, saveGenerationSession } = journal;
    const db = await new Promise(resolve => {
      const request = indexedDB.open("pet-avatar-generation", 1);
      request.onupgradeneeded = () => request.result.createObjectStore("jobs");
      request.onsuccess = () => resolve(request.result);
    });
    // A v1 unfinished record has an inline video and a second, paid receipt.
    const legacy = { id: "legacy-unfinished", phase: "generating",
      actions: { welcome: { taskId: "first", videoBytes: new Uint8Array([7, 8, 9]) },
        working: { intent: true, taskId: "pending" } } };
    await new Promise((resolve, reject) => {
      const tx = db.transaction("jobs", "readwrite");
      tx.objectStore("jobs").put(legacy, "current");
      tx.oncomplete = resolve;
      tx.onabort = () => reject(tx.error);
    });
    db.close();
    async function interruptThenRetry(session) {
      // Abort after the metadata put, just before the replacement clip put.
      const proto = IDBObjectStore.prototype;
      const put = proto.put;
      proto.put = function (_, key) {
        if (key.startsWith("clip:")) throw new DOMException("interrupted", "AbortError");
        return put.apply(this, arguments);
      };
      try {
        const reason = await saveGenerationSession(session).then(() => "", error => error.cause.name);
        if (reason !== "AbortError") throw Error("expected an aborted transaction");
      } finally { proto.put = put; }
      const before = await loadGenerationSession();
      // Reuse the exact same in-memory bytes. A prior attempted put is not a receipt.
      await saveGenerationSession(session);
      const after = await loadGenerationSession();
      return [before, after].map(s => [[...s.actions.welcome.videoBytes], s.actions.working.taskId]);
    }
    const migration = await interruptThenRetry(await loadGenerationSession());
    const session = await loadGenerationSession();
    session.actions.welcome.videoBytes = new Uint8Array([9, 8, 7]);
    const replacement = await interruptThenRetry(session);
    return { migration, replacement };
  });
  const first = [[7, 8, 9], "pending"];
  assert.deepEqual(result.migration, [first, first]);
  assert.deepEqual(result.replacement, [first, [[9, 8, 7], "pending"]]);
  console.log("PASS: interrupted legacy migration and interrupted same-size replacement preserve paid receipts");
}

async function checkSingleAction(page) {
  const result = await page.evaluate(async () => {
    const { openSingleActionJournal, loadGenerationSession } = journal;
    const job = { appearanceId: "isolated", family: "welcome" };
    const before = (await loadGenerationSession("current", { metadataOnly:true }))?.id;
    const current = await openSingleActionJournal(job);
    const stale = await openSingleActionJournal(job);
    await current.checkpoint({id:"intent",stage:"image"});
    const conflict = await stale.checkpoint({id:"stale",stage:"video"}).then(()=>"unsafe",e=>e.cause.name);
    const recovered = await openSingleActionJournal(job);
    await recovered.checkpoint({id:"intent",stage:"accepted",taskId:"paid"});
    const accepted = await openSingleActionJournal(job);
    await accepted.checkpoint({id:"intent",stage:"downloaded",videoBytes:new Uint8Array([1,2])});
    const local = await openSingleActionJournal(job);
    await local.checkpoint(null);
    return [conflict, recovered.previous.stage, accepted.previous.taskId, [...local.previous.videoBytes],
      (await openSingleActionJournal(job)).previous, before === (await loadGenerationSession("current",{metadataOnly:true}))?.id];
  });
  assert.deepEqual(result, ["JournalChangedError","image","paid",[1,2],null,true]);
  console.log("PASS: single-action intents, receipts and local retries survive reload and reject stale writers");
}
