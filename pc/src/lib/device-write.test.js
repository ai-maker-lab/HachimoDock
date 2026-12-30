import assert from "node:assert/strict";
import test from "node:test";
import { directWriteTarget, wifiWriteTarget, installDeviceComponent, updateDeviceFirmware } from "./device-write.js";
import { isFirmwareUpdating } from "./firmware-progress.js";

const boardDeviceId = "p4-111111111111", bootId = "1234567890abcdef";

test("direct writes retain the transport and exact native generation", () => {
  for (const connectionId of ["", undefined, 42, "01", "+1", "0", "18446744073709551616"]) {
    assert.throws(() => directWriteTarget({ boardDeviceId, connectionId }));
  }
  const ble = { transport: "ble", boardDeviceId, bootId, connectionId: "9223372036854775809" };
  assert.deepEqual(directWriteTarget({ ...ble, capabilities: {} }), ble);
  assert.throws(() => directWriteTarget({ ...ble, transport: "wifi" }));
  assert.throws(() => wifiWriteTarget({ boardDeviceId }));
});

test("uncertain native commits never select a second transport or issue a second write", async t => {
  const calls = [];
  const previous = globalThis.window;
  t.after(() => {
    if (previous === undefined) delete globalThis.window;
    else globalThis.window = previous;
  });
  globalThis.window = { __TAURI_INTERNALS__: {
    transformCallback: () => 7,
    invoke: async (command, args) => {
      if (command.startsWith("plugin:")) throw Error("progress unavailable");
      calls.push({ command, args });
      throw Error("commit unconfirmed");
    },
  } };
  const usb = directWriteTarget({ boardDeviceId, connectionId: "9007199254740993" });
  const wifi = wifiWriteTarget({ boardDeviceId, bootId });
  for (const target of [usb, wifi]) {
    for (const image of [{ source: "file", path: "test.bin" }, { source: "bundled" }]) {
      const before = calls.length;
      await assert.rejects(updateDeviceFirmware(target, image), /commit unconfirmed/);
      assert.equal(calls.length, before + 1);
      assert.equal(calls.at(-1).command, "device_update_firmware");
      assert.deepEqual(calls.at(-1).args.target, target);
      assert.deepEqual(calls.at(-1).args.image, image);
      assert.ok(calls.at(-1).args.updateId);
      assert.equal(isFirmwareUpdating(), false);
    }
  }
  assert.equal(new Set(calls.map(call => call.args.updateId)).size, 4);
  const input = { target: wifi, clawpkgPath: "file", preview: { id: "a", digest: "d", expectedAssociation: 0 } };
  await assert.rejects(installDeviceComponent(input), /commit unconfirmed/);
  assert.equal(calls.length, 5);
  assert.deepEqual(calls[4], { command: "device_install_component", args: { input } });
});
