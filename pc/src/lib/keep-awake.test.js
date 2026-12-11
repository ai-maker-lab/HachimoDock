import test from "node:test";
import assert from "node:assert/strict";
import { isMacPlatform, normalizeKeepAwake } from "./keep-awake.js";

test("keep-awake defaults off and accepts only explicit true", () => {
  assert.equal(normalizeKeepAwake(false), false);
  assert.equal(normalizeKeepAwake(null), false);
  assert.equal(normalizeKeepAwake(undefined), false);
  assert.equal(normalizeKeepAwake("false"), false);
  assert.equal(normalizeKeepAwake("1"), false);
  assert.equal(normalizeKeepAwake(true), true);
  assert.equal(normalizeKeepAwake("true"), true);
});

test("isMacPlatform matches only macOS platform strings", () => {
  assert.equal(isMacPlatform("MacIntel"), true);
  assert.equal(isMacPlatform("MacARM64"), true);
  assert.equal(isMacPlatform("Win32"), false);
  assert.equal(isMacPlatform("Linux x86_64"), false);
  assert.equal(isMacPlatform(""), false);
});
