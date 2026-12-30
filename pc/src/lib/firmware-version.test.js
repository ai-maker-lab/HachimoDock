// Version, revision and build-metadata cases are in firmware_policy.rs.
import { currentFirmwareCompletion } from "./firmware-version.js";
import test from "node:test";
import assert from "node:assert/strict";

test("a firmware completion applies only to the connection that passed verification", () => {
  const usb = { connected: true, runtime: "esp-p4", boardDeviceId: "p4-test", connectionId: "2" };
  const completed = { boardDeviceId: "p4-test", connectionId: "2", version: "0.7.103-p4-r195-wifi6" };
  assert.equal(currentFirmwareCompletion(usb, completed), completed);
  assert.equal(currentFirmwareCompletion({ ...usb, connectionId: "3" }, completed), null);
  assert.equal(currentFirmwareCompletion({ ...usb, boardDeviceId: "p4-other" }, completed), null);
  assert.equal(currentFirmwareCompletion({ ...usb, connected: false }, completed), null);
});
