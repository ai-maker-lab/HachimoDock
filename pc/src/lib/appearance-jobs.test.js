import { test } from "node:test";
import assert from "node:assert/strict";
import { hasUnconfirmedRequest, markUnconfirmedRequest, assertNoActiveAction, claimAction, currentAction, observeActions, publishAction } from "./appearance-jobs.js";

test("a single action survives remount and old callbacks cannot end a later job", () => {
  const first = { appearanceId: "pet", family: "done" };
  const next = { ...first };
  const off = observeActions(() => {});
  assert.equal(claimAction(first), true);
  off();
  assert.equal(currentAction("pet"), first);
  assert.throws(() => assertNoActiveAction("pet"));
  assert.equal(claimAction(next), false);
  const updates = [];
  const unsubscribe = observeActions((job, result) => updates.push([job, result]));
  publishAction(first);
  publishAction(first, { record: { id: "pet" } });
  assert.equal(claimAction(next), true);
  publishAction(first, { error: "old callback" });
  assert.equal(currentAction("pet"), next);
  assert.equal(updates.length, 3);
  publishAction(next, { error: "failed" });
  unsubscribe();
  assertNoActiveAction("pet");
  assert.equal(currentAction("pet"), undefined);
});

test("unconfirmed paid requests are scoped to the action even without writable storage", () => {
  const job = { appearanceId: "p", family: "done" };
  markUnconfirmedRequest(job, true);
  assert.equal(hasUnconfirmedRequest({ ...job }), true);
  assert.equal(hasUnconfirmedRequest({ ...job, family: "idle" }), false);
  assert.equal(hasUnconfirmedRequest({ ...job, appearanceId: "p2" }), false);
  markUnconfirmedRequest(job, false);
  assert.equal(hasUnconfirmedRequest(job), false);
});
