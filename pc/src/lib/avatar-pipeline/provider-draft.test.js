import { test } from "node:test";
import assert from "node:assert/strict";
import { generationEndpointIssue, rebaseSettingsDraft, refreshGenerationFields } from "./provider-draft.js";

test("configuration refresh keeps dirty fields and merges untouched provider settings", () => {
  const before = { providerId: "volcengine", fastGeneration: true, model: "old", apiKey: "mock",
    advanced: { a: 1, b: 1 } };
  const after = { ...before, model: "new", advanced: { a: 1, b: 3 } };
  const rebased = rebaseSettingsDraft(before, { ...before, apiKey: "", fastGeneration: false, advanced: { a: 2, b: 1 } }, after);
  assert.deepEqual(rebased, { ...after, apiKey: "", fastGeneration: false, advanced: { a: 2, b: 3 } });
  const fields = { model: before.model, fastGeneration: false, apiKey: "mock" };
  const setters = Object.fromEntries(Object.keys(fields).map(k => [k, f => {
    fields[k] = typeof f === "function" ? f(fields[k]) : f;
  }]));
  refreshGenerationFields(before, { ...after, apiKey: "" }, setters);
  assert.deepEqual(fields, { model: "new", fastGeneration: false, apiKey: "" });
  refreshGenerationFields(after, { providerId: "kling", model: "different", fastGeneration: true, apiKey: "" }, setters);
  assert.equal(fields.fastGeneration, true);
});

test("a newly typed custom key cannot follow a background endpoint change", () => {
  const saved = { providerId: "custom", baseUrl: "https://a.invalid", apiKey: "stored" };
  const updated = { ...saved, baseUrl: "https://b.invalid" };
  const draft = rebaseSettingsDraft(saved, { ...saved, apiKey: "draft" }, updated);
  assert.equal(draft.baseUrl, saved.baseUrl);
  assert.match(generationEndpointIssue("custom", draft.baseUrl, updated), /API Key/);
  assert.equal(generationEndpointIssue("custom", updated.baseUrl + "/", updated), "");
});
