import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { appAction, appDashboard, appNodeValue, initialApp } from "./app-runtime.js";
import { validateCredentialActions } from "./credential-vault.js";

function fixture(path) {
  return JSON.parse(readFileSync(new URL("../../skills/petui/" + path, import.meta.url), "utf8"));
}

const vectors = fixture("contracts/component-vault-v1.json");
test("declarative credential admission matches the shared cases", () => {
  validateCredentialActions(vectors.runtime);
  for (const { name, valid, patch } of vectors.cases) {
    const runtime = structuredClone(vectors.runtime);
    for (const [path, value] of Object.entries(patch)) {
      const keys = path.slice(1).split("/");
      const key = keys.pop();
      keys.reduce((parent, k) => parent[k], runtime)[key] = value;
    }
    if (valid) assert.doesNotThrow(() => validateCredentialActions(runtime), name);
    else assert.throws(() => validateCredentialActions(runtime), TypeError, name);
  }
});

test("store takes the live draft, publishes status last and hides private bindings", () => {
  const r = fixture("examples/local-notebook/runtime/widget.json");
  r.hachiCredentials = "component-vault-v1";
  r.persist.vars = ["note2"];
  r.vars.status = {type: "int", init: 0};
  for (const [op, variable] of [["write", "note1Draft"], ["read", "note1"], ["erase"]]) {
    r.transitions.push({from: "*", on: op, set: {status: 20},
      credential: {op, slot: 0, result: "status", ...(variable && {var: variable})}});
  }
  const initial = initialApp(r);
  let s = appAction(r, initial, "form.accept");
  s.vars.note1Draft = "密钥🔑";
  s.vars.note2 = "公开";
  assert.equal(appNodeValue({field_bind: "note1"}, s, {}, r), "");
  assert.equal(appNodeValue({var_bind: "note1Draft"}, s, {}, r), "");
  s = appAction(r, s, "write");
  assert.equal(s.vars.status, 0);
  assert.equal(s.vars.note1Draft, "");
  s = appAction(r, s, "read");
  assert.equal(s.vars.note1, "密钥🔑");
  assert.equal(s.vars.status, 10);
  assert.equal(appDashboard(r, s).metricValue, "");
  assert.equal(appDashboard(r, s).badge, "公开");
  const other = structuredClone(r);
  const empty = appAction(other, initialApp(other), "read");
  assert.deepEqual([empty.vars.status, empty.vars.note1], [-1, ""]);
  s = appAction(r, s, "erase");
  assert.equal(s.vars.status, 0);
  s = appAction(r, s, "read");
  assert.deepEqual([s.vars.status, s.vars.note1], [-1, ""]);
});

test("guarded writes and invalid UTF-8 inputs preserve the last successful value", () => {
  const r = {hachiCredentials: "component-vault-v1", initial_state: "ready",
    vars: {secret: {type:"string"}, status: {type:"int"}, enabled: {type:"int"}},
    transitions: [
      {from:"*", on:"write", credential:{op:"write",slot:7,var:"secret",result:"status"},
        when:{var:"enabled",op:"eq",value:1}, else:{set:{status:30}}},
      {from:"*", on:"read", set:{secret:"",status:-3},credential:{op:"read",slot:7,var:"secret",result:"status"}}
    ]};
  let s = initialApp(r);
  s.vars.secret = "x".repeat(63);
  s = appAction(r, s, "write");
  assert.equal(s.vars.status, 30);
  s = appAction(r, s, "read");
  assert.equal(s.vars.status, -1);
  s.vars.enabled = 1;
  s.vars.secret = "界".repeat(21);
  s = appAction(r, s, "write");
  assert.equal(s.vars.status, 0);
  for (const value of ["", "x".repeat(64), "a\u0000b", "\ud800"]) {
    s.vars.secret = value;
    s = appAction(r, s, "write");
    assert.equal(s.vars.status, -2);
  }
  s = appAction(r, s, "read");
  assert.deepEqual([s.vars.status,s.vars.secret], [63,"界".repeat(21)]);
});
