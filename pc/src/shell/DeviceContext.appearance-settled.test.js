/**
 * [Input] The retry-intent / settled-announcement helpers, the real USB sync pipeline
 *   (applyDesktopPetAssignment), and DeviceContext.jsx source.
 * [Output] DeviceContext-level guarantees: a retry entry only runs on the failed device
 *   session, a device-confirmed outcome is announced exactly once, and cancellations or
 *   superseded clicks never claim a device outcome.
 * [Pos] test node in pc/src/shell
 * [Sync] If this file changes, update `pc/src/shell/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  APPEARANCE_RETRY_STALE_MESSAGE,
  appearanceRetryMatches,
  shouldAnnounceAppearanceSettled,
} from "../lib/appearance-switch-retry.js";
import {
  APPEARANCE_CHANGE_USB_REQUIRED_MESSAGE,
  APPEARANCE_CONFIRMATION_REQUIRED_MESSAGE,
  APPEARANCE_SYNC_CANCELLED_MESSAGE,
  FOLLOW_ASSIGNMENT_BUSY_MESSAGE,
  applyDesktopPetAssignment,
} from "../lib/desktop-pet-assignment.js";

const source = readFileSync(new URL("./DeviceContext.jsx", import.meta.url), "utf8");
const USB = { connected: true, boardDeviceId: "board-1", connectionId: "17", bootId: "boot-1" };
const USB_SCOPE = { transport: "usb", boardDeviceId: "board-1", connectionId: "17", bootId: "boot-1" };

function section(startMarker, endMarker) {
  const start = source.indexOf(startMarker);
  const end = source.indexOf(endMarker, start + 1);
  assert.ok(start >= 0 && end > start, `${startMarker} .. ${endMarker} extracted`);
  return source.slice(start, end);
}

const usbApply = () => section("const applyDesktopPet = useCallback(", "const retryAppearanceSwitch");
const wifiApply = () => section("const applyWifiDesktopPet = useCallback(", "const applyDesktopPet = useCallback(");

test("a retry entry matches only the exact transport, device, connection and boot", () => {
  assert.equal(appearanceRetryMatches(USB_SCOPE, { ...USB_SCOPE }), true);
  for (const patch of [
    { boardDeviceId: "board-2" },
    { connectionId: "18" },
    { bootId: "boot-2" },
    { transport: "wifi" },
  ]) {
    assert.equal(appearanceRetryMatches(USB_SCOPE, { ...USB_SCOPE, ...patch }), false, JSON.stringify(patch));
  }
  assert.equal(appearanceRetryMatches(null, USB_SCOPE), false);
  assert.equal(appearanceRetryMatches({ ...USB_SCOPE, boardDeviceId: "" }, { ...USB_SCOPE, boardDeviceId: "" }), false);
  assert.equal(appearanceRetryMatches(USB_SCOPE, null), false);
  // Wi-Fi scopes carry no connection id and still compare board + boot.
  const wifi = { transport: "wifi", boardDeviceId: "p4-123456789abc", bootId: "0123456789abcdef" };
  assert.equal(appearanceRetryMatches(wifi, { ...wifi, connectionId: "" }), true);
  assert.equal(appearanceRetryMatches(wifi, { ...wifi, bootId: "fedcba9876543210" }), false);
  assert.match(APPEARANCE_RETRY_STALE_MESSAGE, /设备连接已变化/);
});

test("only device outcomes are announced; cancellations and superseded clicks stay inline", () => {
  assert.equal(shouldAnnounceAppearanceSettled(null), false);
  assert.equal(shouldAnnounceAppearanceSettled({ ok: true, notice: "已确认" }), true);
  assert.equal(shouldAnnounceAppearanceSettled({ ok: false, errorMessage: "设备状态尚未确认" }), true);
  assert.equal(shouldAnnounceAppearanceSettled({ ok: false, errorMessage: "" }), false);
  assert.equal(shouldAnnounceAppearanceSettled({ ok: true, userCancelled: true }), false);
  assert.equal(shouldAnnounceAppearanceSettled({ ok: false, superseded: true }), false);
});

test("a device-confirmed USB switch is annotated before it is published", () => {
  const usb = usbApply();
  const publishAt = usb.indexOf("publishAppearanceSettled({");
  assert.ok(publishAt > 0, "USB success publishes a settled result");
  const success = usb.slice(publishAt, usb.indexOf("});", publishAt));
  for (const field of ["ok: true", "appearanceId: appearance.id", "appearanceName: appearance.name", "notice", 'transport: "usb"']) {
    assert.ok(success.includes(field), `success payload has ${field}`);
  }
  // Local confirmation and the recovery clear run before the announcement.
  assert.ok(usb.indexOf("confirmAppearance(appearance.id)") < publishAt);
  assert.ok(usb.indexOf("return { notice }") > publishAt);
  // Error classification: cancellations and superseded clicks are tagged, not published.
  const catchAt = usb.indexOf("if (error?.message === APPEARANCE_SYNC_CANCELLED_MESSAGE)");
  const supersededAt = usb.indexOf("else if (error?.message === FOLLOW_ASSIGNMENT_BUSY_MESSAGE)");
  const failureAt = usb.indexOf("publishAppearanceSettled({", catchAt);
  assert.ok(catchAt > 0 && supersededAt > catchAt && failureAt > supersededAt);
  assert.match(usb, /error\.userCancelled = true/);
  assert.match(usb, /error\.superseded = true/);
  const failure = usb.slice(failureAt, usb.indexOf("});", failureAt));
  for (const field of ["ok: false", "errorMessage: error?.message || String(error)", 'transport: "usb"']) {
    assert.ok(failure.includes(field), `failure payload has ${field}`);
  }
  assert.ok(failureAt < usb.indexOf("} finally {"), "failure announce runs before the cleanup block");
});

test("a device-confirmed Wi-Fi switch is published too", () => {
  const wifi = wifiApply();
  assert.match(wifi, /publishAppearanceSettled\(\{ ok: true[\s\S]*?transport: "wifi"/);
  assert.match(wifi, /ok: false,[\s\S]*?errorMessage: error\?\.message \|\| String\(error\)/);
  // The failure announce sits in the branch after the cancellation and supersession tags.
  const tagged = wifi.indexOf("error.superseded = true");
  assert.ok(tagged > 0 && wifi.indexOf("publishAppearanceSettled({", tagged) > tagged);
});

test("the retry entry is consumed once and refuses a stale device session before any command", () => {
  const retry = section("const retryAppearanceSwitch", "const pushToast");
  assert.match(retry, /appearanceRetryMatches\(intent, liveScope\)/);
  assert.match(retry, /throw new Error\(APPEARANCE_RETRY_STALE_MESSAGE\)/);
  assert.match(retry, /appearances\.find\(\(row\) => row\?\.id === appearanceId\)/);
  assert.match(retry, /appearanceRetryIntentRef\.current = null/);
  assert.match(retry, /applyDesktopPet\(appearance, \{ requireRetryIntent: true \}\)/);
  // The live scope is recomputed from the current transport, not the failed one.
  assert.match(retry, /transport: "usb", boardDeviceId: usb\.boardDeviceId \|\| "", connectionId: usb\.connectionId \|\| "", bootId: usb\.bootId \|\| ""/);
  assert.match(retry, /transport: "wifi", boardDeviceId: wifi\.boardDeviceId \|\| "", bootId: wifi\.bootId \|\| ""/);
  // Both transports check the retry before touching the device.
  const usb = usbApply();
  const usbGuard = usb.indexOf("requireRetryIntent && !appearanceRetryMatches");
  assert.ok(usbGuard > 0 && usbGuard < usb.indexOf('invoke("usb_get_status")'));
  assert.ok(usbGuard < usb.indexOf("applyDesktopPetAssignment"));
  const wifi = wifiApply();
  const wifiGuard = wifi.indexOf("requireRetryIntent && !appearanceRetryMatches");
  assert.ok(wifiGuard > 0 && wifiGuard < wifi.indexOf("const owner = "), "Wi-Fi retry guard precedes its owner/intent");
  // A fresh explicit selection invalidates a leftover retry entry on both transports.
  assert.match(usb, /if \(options\.requireRetryIntent !== true\) appearanceRetryIntentRef\.current = null/);
  assert.match(wifi, /appearanceRetryIntentRef\.current = null/);
});

test("the settled result is session state exposed once, not a transient toast inside the provider", () => {
  assert.match(source, /const \[appearanceSettled, setAppearanceSettled\] = useState\(null\)/);
  assert.match(source, /seq: \+\+appearanceSettledSeqRef\.current/);
  assert.match(source, /appearanceSettled,\s*\n\s*appearanceRecovery,/);
  assert.match(source, /retryAppearanceSwitch,/);
  assert.match(source, /const acknowledgeAppearanceSettled = useCallback\(/);
  assert.match(source, /acknowledgeAppearanceSettled,/);
  // Cancellation and supersession are decided before anything is published.
  assert.ok(!/publishAppearanceSettled\(\{\s*ok: true[\s\S]{0,40}userCancelled/.test(source));
});

test("the real USB pipeline still reports its reason so the failure toast is actionable", async () => {
  const invoke = async (command) => {
    if (command === "usb_get_status") return { ...USB };
    if (command === "usb_reconcile_appearance_unknown") throw new Error("appearance_recovery_no_pending");
    if (command === "usb_sync_appearance") {
      return { ok: false, error: "APPEARANCE_NOT_SUBMITTED: appearance_slot_query_busy" };
    }
    throw new Error("unexpected " + command);
  };
  await assert.rejects(
    () => applyDesktopPetAssignment({
      invoke, listen: null, appearance: { id: "pet-new", name: "新形象" },
      boardDeviceId: "board-1", currentAppearanceId: "pet-old",
      followIntentId: "11111111-1111-4111-8111-111111111111",
    }),
    (error) => {
      assert.equal(error.outcome, "not_submitted");
      assert.match(error.message, /存储操作/);
      return true;
    },
  );
});

test("guard failures keep their inline copy and are never announced as device outcomes", async () => {
  const offline = async (command) => {
    if (command === "usb_get_status") return { connected: false };
    throw new Error("unexpected " + command);
  };
  await assert.rejects(
    () => applyDesktopPetAssignment({
      invoke: offline, listen: null, appearance: { id: "pet-new", name: "新形象" },
      boardDeviceId: "board-1", currentAppearanceId: "pet-old",
      followIntentId: "11111111-1111-4111-8111-111111111111",
    }),
    { message: APPEARANCE_CHANGE_USB_REQUIRED_MESSAGE },
  );
  const usb = usbApply();
  // Busy and retry-guard refusals throw before the try block that publishes failures.
  const tryAt = usb.indexOf("try {");
  for (const guard of [
    "throw new Error(FOLLOW_ASSIGNMENT_BUSY_MESSAGE)",
    "throw new Error(APPEARANCE_RETRY_STALE_MESSAGE)",
  ]) {
    const at = usb.indexOf(guard);
    assert.ok(at > 0 && at < tryAt, `${guard} precedes the settle block`);
  }
  assert.ok(usb.indexOf("applyDesktopPetAssignment(") > tryAt, "the device mutation is inside the settle block");
  // The connection re-check inside the block also throws a guard error, which the catch
  // classifies as an unconfirmed result rather than a success.
  assert.match(usb, /!freshUsb\.connected[\s\S]*?throw appearanceConfirmationRequired\(\)/);
  assert.notEqual(APPEARANCE_CONFIRMATION_REQUIRED_MESSAGE, APPEARANCE_SYNC_CANCELLED_MESSAGE);
});
