// Exercise the shipped journal against real IndexedDB, with a private browser origin.
import assert from "node:assert/strict";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { build } from "esbuild";

const bundle = await build({
  entryPoints: [fileURLToPath(new URL("../src/lib/avatar-pipeline/session.js", import.meta.url))],
  bundle: true, format: "iife", globalName: "journal", write: false,
});
const browser = await chromium.launch({ executablePath: process.env.PET_TEST_BROWSER_EXECUTABLE });
const files = await mkdtemp(join(tmpdir(), "avatar-journal-"));
try {
  const page = await browser.newPage();
  const origin = "http://localhost";
  await page.route(origin + "/fixture", route => route.fulfill({ contentType: "text/html", body: '<!doctype html><input type="file">' }));
  await page.goto(origin + "/fixture");
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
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
} finally {
  await browser.close();
  await rm(files, { recursive: true, force: true });
}
