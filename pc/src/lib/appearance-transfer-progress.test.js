/**
 * [Input] Pure appearance transfer presentation helpers.
 * [Output] Progress normalization, monotonic rate/ETA estimation over a rolling window,
 *   dashboard copy with file/byte counters and remaining time, and settled-switch toast wording.
 * [Pos] test node in pc/src/lib
 * [Sync] If this file changes, update `pc/src/lib/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import {
  describeAppearanceOutcome,
  describeTransferProgress,
  estimateTransferRate,
  formatDuration,
  normalizeTransferProgress,
  recordTransferSample,
  shouldToastSettledAppearance,
} from "./appearance-transfer-progress.js";

const MB = 1024 * 1024;

test("normalizeTransferProgress keeps valid file and byte counters and drops wrong ones", () => {
  assert.deepEqual(normalizeTransferProgress({ currentFile: 2, totalFiles: 7, bytesSent: 2048, bytesTotal: 4096 }), {
    files: { currentFile: 2, totalFiles: 7 },
    bytes: { bytesSent: 2048, bytesTotal: 4096 },
  });
  // Clamped file counter, missing totals.
  assert.deepEqual(normalizeTransferProgress({ currentFile: 9, totalFiles: 7 }), {
    files: { currentFile: 7, totalFiles: 7 },
    bytes: null,
  });
  for (const raw of [
    {},
    { bytesSent: 0, bytesTotal: 0 },
    { bytesSent: -1, bytesTotal: 100 },
    { bytesSent: 101, bytesTotal: 100 },
    { bytesSent: 1.5, bytesTotal: 100 },
    { bytesSent: Number.NaN, bytesTotal: 100 },
  ]) {
    assert.equal(normalizeTransferProgress(raw).bytes, null, JSON.stringify(raw));
  }
});

test("recordTransferSample keeps only strictly increasing counters inside the window", () => {
  let history = [];
  history = recordTransferSample(history, { bytesSent: 1000 }, 1_000);
  history = recordTransferSample(history, { bytesSent: 1000 }, 1_500); // duplicate counter
  history = recordTransferSample(history, { bytesSent: 900 }, 1_600); // stale counter
  history = recordTransferSample(history, { bytesSent: 2000 }, 2_000);
  assert.deepEqual(history, [{ at: 1_000, bytesSent: 1000 }, { at: 2_000, bytesSent: 2000 }]);
  history = recordTransferSample(history, { bytesSent: 30_000 }, 30_000); // outside 20s window
  assert.deepEqual(history.map((sample) => sample.bytesSent), [30_000]);
  assert.equal(recordTransferSample(history, null, 40_000), history, "no counters keep history");
});

test("estimateTransferRate reports a conservative speed and remaining time for a slow USB link", () => {
  // 60 KB/s matches the reported USB link; samples arrive well inside the noise floor.
  const rate = estimateTransferRate([
    { at: 10_000, bytesSent: 200_000 },
    { at: 14_000, bytesSent: 440_000 },
  ], { bytesSent: 440_000, bytesTotal: 4 * MB });
  assert.equal(rate.bytesPerSecond, 60_000);
  assert.equal(rate.remainingBytes, 4 * MB - 440_000);
  assert.equal(rate.remainingSeconds, Math.ceil((4 * MB - 440_000) / 60_000));
  // Formats a multi-minute wait legibly.
  assert.match(formatDuration(rate.remainingSeconds), /分/);
});

test("estimateTransferRate refuses noisy, complete or invalid samples", () => {
  assert.equal(estimateTransferRate([{ at: 0, bytesSent: 10 }], { bytesSent: 10, bytesTotal: MB }), null, "one sample");
  assert.equal(estimateTransferRate([
    { at: 1000, bytesSent: 10 },
    { at: 1000, bytesSent: 20 },
  ], { bytesSent: 20, bytesTotal: MB }), null, "zero span");
  assert.equal(estimateTransferRate([
    { at: 1000, bytesSent: 10 },
    { at: 2000, bytesSent: 20 },
  ], { bytesSent: 20, bytesTotal: MB }), null, "too few bytes observed");
  assert.equal(estimateTransferRate([
    { at: 1000, bytesSent: 10 },
    { at: 2000, bytesSent: 400_000 },
  ], { bytesSent: MB, bytesTotal: MB }), null, "already complete");
  assert.equal(estimateTransferRate(null, null), null);
});

test("describeTransferProgress shows file and byte counters with percentage and remaining time", () => {
  const view = describeTransferProgress(
    { currentFile: 3, totalFiles: 7, bytesSent: 2 * MB, bytesTotal: 8 * MB },
    { percent: 25, indeterminate: false },
    { bytesPerSecond: 60_000, remainingSeconds: 105 },
  );
  assert.equal(view.percent, 25);
  assert.equal(view.indeterminate, false);
  assert.equal(view.remainingText, "约剩余 1 分 45 秒");
  assert.equal(view.rateText, "0.06 MB/秒");
  assert.match(view.text, /已传 3\/7 个文件/);
  assert.match(view.text, /2\.00 MB \/ 8\.00 MB/);
  assert.match(view.text, /约剩余 1 分 45 秒/);
});

test("describeTransferProgress falls back to the stage copy without inventing percentages", () => {
  const view = describeTransferProgress({ stage: "preparing_storage" }, {
    text: "设备正在擦除旧素材、准备存储空间…", indeterminate: true,
  });
  assert.equal(view.bytes, null);
  assert.equal(view.percent, null);
  assert.equal(view.indeterminate, true);
  assert.equal(view.text, "设备正在擦除旧素材、准备存储空间…");
  assert.equal(view.remainingText, "");
});

test("describeTransferProgress marks a completed transfer as verifying, not as 100% done", () => {
  const view = describeTransferProgress(
    { currentFile: 7, totalFiles: 7, bytesSent: 8 * MB, bytesTotal: 8 * MB },
    { percent: 100 },
  );
  assert.equal(view.percent, 100);
  assert.equal(view.indeterminate, true);
  assert.match(view.text, /素材已传完，正在校验并激活/);
  assert.equal(view.remainingText, "");
});

test("describeTransferProgress never claims byte progress for a follow-only switch", () => {
  const view = describeTransferProgress({}, { text: "正在切换跟随…", followOnly: true, percent: null });
  assert.equal(view.bytes, null);
  assert.equal(view.percent, null);
  assert.equal(view.text, "正在切换跟随…");
});

test("describeAppearanceOutcome names the new appearance on success and offers a retry on failure", () => {
  const success = describeAppearanceOutcome({ ok: true, appearanceName: "小猫", notice: "已确认「小猫」素材" });
  assert.equal(success.tone, "success");
  assert.equal(success.title, "已切换形象：小猫");
  assert.equal(success.message, "已确认「小猫」素材");

  const retry = () => {};
  const failure = describeAppearanceOutcome({
    ok: false, appearanceName: "小猫", errorMessage: "设备状态尚未确认", retry,
  });
  assert.equal(failure.tone, "error");
  assert.equal(failure.title, "更换形象失败：小猫");
  assert.equal(failure.message, "设备状态尚未确认");
  assert.deepEqual(failure.action, { label: "重试", onClick: retry });
  assert.equal(describeAppearanceOutcome({ ok: false }).action, null, "no retry without a handler");
  assert.equal(describeAppearanceOutcome({ ok: false }).message.length > 0, true, "always explains why");
});

test("shouldToastSettledAppearance keeps cancellations and superseded clicks inline", () => {
  assert.equal(shouldToastSettledAppearance(null), false);
  assert.equal(shouldToastSettledAppearance({ ok: true }), true);
  assert.equal(shouldToastSettledAppearance({ userCancelled: true }), false);
  assert.equal(shouldToastSettledAppearance({ superseded: true }), false);
});
