const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const {ComponentTokenUsage} = require("../packages/clawd-backend-service/src/component-token-usage");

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
