import test from "node:test";
import assert from "node:assert/strict";
import { firmwareProgress, isFirmwareUpdating, runFirmwareUpdate } from "./firmware-progress.js";

for (const wireless of [false, true]) {
  const channel = wireless ? "Wi-Fi" : "USB";
  test(`${channel} keeps one clock and update ID through reboot, recovery, health and final validation`, async (t) => {
    let time = 0, event, send, stopped = 0;
    t.mock.method(Date, "now", () => time);
    const listen = async (name, receive) => {
      event = name;
      send = payload => receive({ payload });
      return () => { stopped++; };
    };
    const result = await runFirmwareUpdate(wireless, async updateId => {
      assert.equal(event, wireless ? "lan-firmware-update-progress" : "usb-firmware-update-progress");
      assert.equal(firmwareProgress().stage, "begin");
      send({ updateId, stage: "upload", bytesSent: 25, bytesTotal: 100, percent: 25 });
      send({ updateId: "other-update", stage: "upload", percent: 99 });
      assert.equal(firmwareProgress().label, `${channel} · 写入中 25%`);
      assert.equal(firmwareProgress().bytesSent, 25);
      send({ updateId, stage: "verify", percent: 100 });
      assert.equal(firmwareProgress().elapsed, "");
      for (const [seconds, stage, label] of [
        [0, "reboot", "等待启动"], [19, "reboot", "等待启动"], [44, "recover", "正在重连"],
        [65, "health", "等待自检"], [66, "validate", "核对版本"], [70, "health", "等待自检"],
      ]) {
        time = seconds * 1000;
        send({ updateId, stage, percent: 100 });
        const progress = firmwareProgress();
        assert.equal(progress.label, `${channel} · ${label}`);
        assert.equal(progress.elapsed, `${seconds} 秒`);
        assert.doesNotMatch(progress.detail, /已重连|已验证|成功/);
      }
      time = 91_000;
      assert.match(firmwareProgress().hint, /尚未确认.*不要重复升级/);
      await assert.rejects(runFirmwareUpdate(!wireless, assert.fail, listen), /already|active/);
      assert.equal(isFirmwareUpdating(), true);
      send({ updateId, stage: "font", percent: 100 });
      assert.equal(firmwareProgress().elapsed, "");
      assert.equal(stopped, 0);
      return "validated";
    }, listen);
    assert.equal(result, "validated");
    assert.equal(stopped, 1);
    assert.equal(firmwareProgress(), null);
  });
}

test("a late callback cannot change the new operation and command failure releases its lock", async () => {
  let previous;
  await runFirmwareUpdate(false, updateId => {
    previous.id = updateId;
  }, async (_, receive) => { previous = { receive }; });
  await assert.rejects(runFirmwareUpdate(true, () => {
    previous.receive({ payload: { updateId: previous.id, stage: "validate" } });
    assert.equal(firmwareProgress().label, "Wi-Fi · 准备升级");
    throw Error("firmware_commit_unconfirmed");
  }, async () => {}), /firmware_commit_unconfirmed/);
  assert.equal(isFirmwareUpdating(), false);
});

test("missing progress events never trigger a second update or override native validation", async () => {
  let attempts = 0;
  await assert.rejects(runFirmwareUpdate(false, () => {
    attempts++;
    assert.match(firmwareProgress().detail, /暂时无法读取进度/);
    throw Error("ota_rollback");
  }, async () => { throw Error("events unavailable"); }), /ota_rollback/);
  assert.equal(attempts, 1);
  assert.equal(isFirmwareUpdating(), false);
});
