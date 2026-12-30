const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const {ComponentTokenUsage} = require("../packages/clawd-backend-service/src/component-token-usage");
const {LocalStatePublisher, writeSnapshotAtomicSync} = require("../packages/clawd-backend-service/src/headless-mqtt");

function fixture(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "usage-bridge-"));
  t.after(() => fs.rmSync(dir, {recursive:true, force:true}));
  return dir;
}

test("components receive only totals across agents; replay and elapsed windows do not add usage", t => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "usage-test-"));
  t.after(() => fs.rmSync(dir, {recursive:true, force:true}));
  let ledger = new ComponentTokenUsage(dir, fs.writeFileSync);
  const now = new Date(2026, 2, 4, 12).getTime();
  const daily = totalTokens => ({source:"codex", dailyTokenUsage:{totalTokens}});
  const run = {source:"mimocode", runId:"private-run", tokenUsage:{totalTokens:7}, messages:{lastUser:"private"}};
  ledger.observe(daily(1000),now);
  ledger.observe(daily(1010),now+1000);
  ledger.observe(run,now+2000);
  ledger = new ComponentTokenUsage(dir, fs.writeFileSync);
  ledger.observe(run,now+3000);
  const read = () => JSON.parse(fs.readFileSync(ledger.snapshot));
  assert.equal(read().today, 1017);
  assert.deepEqual(Object.values(read().windows), [10,7]);
  assert.deepEqual(Object.keys(read()).sort(), ["day","today","windows"]);
  ledger.observe({...run,tokenUsage:{totalTokens:8}},now+63000);
  assert.deepEqual(Object.values(read().windows),[1]);
  ledger.observe({...run,tokenUsage:{totalTokens:8}},now+86400000);
  assert.equal(read().today,0);
});

test("managed publication commits only the ledger consumed by Rust and drops no turns", t => {
  const dir = fixture(t);
  const writes = [];
  const write = (target, value) => {
    writes.push(path.basename(target));
    writeSnapshotAtomicSync(target, value, {durable:false});
  };
  const ledger = new ComponentTokenUsage(dir, write, {nativeSummary:true});
  const now = new Date(2026, 2, 4, 12).getTime();
  const daily = totalTokens => ({source:"codex", dailyTokenUsage:{totalTokens}});
  const run = {source:"mimocode", runId:"private-run", tokenUsage:{totalTokens:7}, messages:{lastUser:"private"}};
  ledger.observe(daily(1000), now);
  ledger.observe(daily(1010), now + 1000);
  ledger.observe(run, now + 2000);
  ledger.observe(run, now + 3000);
  ledger.observe({...daily(2000), reason:"heartbeat"}, now + 4000);
  const raw = fs.readFileSync(ledger.file, "utf8");
  const actual = JSON.parse(raw);
  // Normalize only the local timezone of the shared reference day.
  actual.windows = Object.fromEntries(Object.entries(actual.windows)
    .map(([time, count]) => [Number(time) - now / 1000 + 1772596800, count]));
  assert.deepEqual(actual, require("./fixtures/component-usage-ledger.json"));
  assert.doesNotMatch(raw, /private/);
  assert.deepEqual(writes, ["counts.json", "counts.json", "counts.json"]);
  assert.equal(fs.existsSync(ledger.snapshot), false);
  const restarted = new ComponentTokenUsage(dir, write, {nativeSummary:true});
  restarted.observe(run, now + 5000);
  assert.equal(writes.length, 3);
  restarted.observe({...run, tokenUsage:{totalTokens:8}}, now + 63000);
  assert.deepEqual(Object.values(JSON.parse(fs.readFileSync(ledger.file)).windows), [1]);
  restarted.observe({...run, tokenUsage:{totalTokens:8}}, now + 86400000);
  assert.equal(JSON.parse(fs.readFileSync(ledger.file)).agents.mimocode.today, 0);
});

test("the publisher requires both desktop flags and restores standalone totals before a replay", t => {
  const dir = fixture(t);
  for (const key of ["PET_MANAGER_MANAGED_BRIDGE", "PET_MANAGER_NATIVE_USAGE"]) {
    const before = process.env[key];
    t.after(() => { if (before === undefined) delete process.env[key]; else process.env[key] = before; });
  }
  function publisher(managed, native) {
    process.env.PET_MANAGER_MANAGED_BRIDGE = managed;
    process.env.PET_MANAGER_NATIVE_USAGE = native;
    return new LocalStatePublisher({localStateDir:dir});
  }
  function publish(host, count) {
    host.publishSource({source:"codex", state:"working", tokenUsage:{totalTokens:999}}, {
      usageEvent:{source:"codex", dailyTokenUsage:{totalTokens:count}},
    });
  }
  const old = publisher("1", "0");
  publish(old, 10);
  const {snapshot} = old.componentUsage;
  const summary = () => JSON.parse(fs.readFileSync(snapshot));
  assert.equal(summary().today, 10);
  const managed = publisher("1", "1");
  assert.equal(fs.existsSync(snapshot), false);
  publish(managed, 14);
  assert.equal(fs.existsSync(snapshot), false);
  const standalone = publisher("0", "1");
  assert.equal(summary().today, 14);
  assert.deepEqual(Object.keys(summary()).sort(), ["day","today","windows"]);
  publish(standalone, 14);
  assert.equal(summary().today, 14);
});

test("a snapshot-only installation is preserved until a ledger is committed", t => {
  const dir = fixture(t);
  const ledger = new ComponentTokenUsage(dir, writeSnapshotAtomicSync, {nativeSummary:true});
  const old = {day:"2026-03-04", today:23, windows:{}};
  writeSnapshotAtomicSync(ledger.snapshot, JSON.stringify(old));
  const restored = new ComponentTokenUsage(dir, writeSnapshotAtomicSync, {nativeSummary:true});
  assert.deepEqual(JSON.parse(fs.readFileSync(restored.snapshot)), old);
  restored.observe({source:"codex", dailyTokenUsage:{totalTokens:42}});
  assert.equal(fs.existsSync(restored.snapshot), false);
});

test("a linked snapshot cannot redirect or block managed writes", {skip:process.platform==="win32"}, t => {
  const dir = fixture(t);
  const file = path.join(dir, "unrelated");
  const ledger = new ComponentTokenUsage(dir, writeSnapshotAtomicSync, {nativeSummary:true});
  fs.mkdirSync(path.dirname(ledger.snapshot), {mode:0o700});
  fs.writeFileSync(file, "private");
  fs.symlinkSync(file, ledger.snapshot);
  ledger.observe({source:"codex", dailyTokenUsage:{totalTokens:10}});
  ledger.observe({source:"codex", dailyTokenUsage:{totalTokens:11}});
  assert.equal(fs.readFileSync(file, "utf8"), "private");
  assert.equal(fs.lstatSync(ledger.snapshot).isSymbolicLink(), true);
  assert.equal(JSON.parse(fs.readFileSync(ledger.file)).agents.codex.today, 11);
});
