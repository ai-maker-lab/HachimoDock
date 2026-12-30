/**
 * [Input] The device-session scope captured when an appearance switch failed, and the
 *   current USB/Wi-Fi session scope.
 * [Output] A single retry-eligibility rule shared by DeviceContext's USB and Wi-Fi switch
 *   paths, plus the refusal copy for a retry that no longer matches.
 * [Pos] Pure helper for the appearance switch retry entry; no IPC, no React.
 * [Sync] If this file changes, update `pc/src/lib/.folder.md`.
 */

export const APPEARANCE_RETRY_STALE_MESSAGE =
  "设备连接已变化，请重新选择形象后再试。";

/**
 * A retry entry raised by a failed switch is tied to one device session. It runs only
 * while the same transport, device, connection and boot are current; anything else must
 * go through a fresh explicit selection instead of replaying the old failure.
 */
export function appearanceRetryMatches(intent, scope) {
  if (!intent || !scope) return false;
  return intent.transport === scope.transport
    && Boolean(intent.boardDeviceId)
    && intent.boardDeviceId === scope.boardDeviceId
    && (intent.connectionId || "") === (scope.connectionId || "")
    && (intent.bootId || "") === (scope.bootId || "");
}

/**
 * Whether a settled switch should be announced. Cancellations and clicks superseded by
 * another switch keep their inline explanation; only a device-confirmed outcome is toasted.
 */
export function shouldAnnounceAppearanceSettled(result) {
  if (!result || result.userCancelled === true || result.superseded === true) return false;
  if (result.ok === true) return true;
  return typeof result.errorMessage === "string" && result.errorMessage.length > 0;
}
