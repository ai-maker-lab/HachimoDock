"use strict";

const assert = require("node:assert/strict");
const { mkdtempSync, rmSync } = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { DatabaseSync } = require("node:sqlite");
const { test } = require("node:test");
const { readState, startHermesMonitor } = require("../agents/hermes-monitor");

test("Hermes follows metadata from existing SQLite schemas without forwarding conversation text", async () => {
  const directory = mkdtempSync(path.join(os.tmpdir(), "hermes-monitor-"));
  const filename = path.join(directory, "state.db");
  const writer = new DatabaseSync(filename);
  let monitor;
  try {
    writer.exec(`
      PRAGMA journal_mode=WAL;
      CREATE TABLE sessions (id TEXT PRIMARY KEY, ended_at REAL);
      CREATE TABLE messages (id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, finish_reason TEXT, timestamp REAL, content TEXT);
      INSERT INTO sessions VALUES ('session', NULL);
    `);
    const now = Date.now() / 1000;
    const insert = writer.prepare("INSERT INTO messages VALUES (?, 'session', ?, ?, ?, 'private conversation')");
    insert.run(1, "user", null, now);
    assert.equal(readState(writer, now + 400), null);
    const states = [];
    monitor = startHermesMonitor({ filename, onState: value => states.push(value) });
    assert.equal(states[0].state, "working");
    assert.equal(states[0].agent_id, "hermes");
    assert.doesNotMatch(JSON.stringify(states[0]), /private conversation/);
    insert.run(2, "assistant", "stop", now);
    for (let i = 0; i < 25 && states.length < 2; i++) {
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    assert.equal(states[1]?.state, "attention");
  } finally {
    monitor?.stop();
    writer.close();
    rmSync(directory, { recursive: true, force: true });
  }
});

test("rich Hermes states stay with their originating session and clear after completion", () => {
  const db = new DatabaseSync(":memory:");
  try {
    db.exec(`
      CREATE TABLE sessions(id TEXT PRIMARY KEY, ended_at REAL);
      CREATE TABLE messages(id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, finish_reason TEXT,
                            timestamp REAL, content TEXT, tool_calls TEXT, tool_call_id TEXT);
      CREATE TABLE worker_executions(session_id TEXT,status TEXT);
      CREATE TABLE async_delegations(origin_session TEXT,completed_at REAL,state TEXT);
      CREATE TABLE compression_locks(session_id TEXT,expires_at REAL);
      INSERT INTO sessions VALUES ('a', NULL), ('b', NULL);
      INSERT INTO worker_executions VALUES ('b','running');
      INSERT INTO messages VALUES(1,'a','user',NULL,100,'private',NULL,NULL);
    `);
    const event = () => readState(db, 120)?.event;
    assert.equal(event(), "hermes_user");
    db.exec("INSERT INTO worker_executions VALUES ('a','running')");
    assert.equal(event(), "hermes_worker");
    db.exec("INSERT INTO compression_locks VALUES ('a',130)");
    assert.equal(event(), "hermes_compression");
    assert.equal(readState(db, 131).event, "hermes_worker");
    db.exec("INSERT INTO async_delegations VALUES ('a',NULL,'running')");
    assert.equal(event(), "hermes_delegation");
    const add = db.prepare("INSERT INTO messages(session_id,role,finish_reason,timestamp,content,tool_calls,tool_call_id) VALUES ('a',?,?,110,?,?,?)");
    add.run("assistant","tool_calls",null,JSON.stringify([{id:"q",function:{name:"clarify"}}]),null);
    assert.equal(event(), "hermes_clarify");
    add.run("tool",null,'{"error":""}',null,"q");
    assert.equal(event(), "hermes_delegation");
    add.run("tool",null,'{"exit_code":1}',null,null);
    assert.equal(event(), "hermes_tool_failed");
    db.exec("UPDATE async_delegations SET completed_at=115; DELETE FROM compression_locks; UPDATE worker_executions SET status='completed'");
    add.run("assistant","tool_calls",null,"invalid JSON",null);
    assert.equal(event(), "hermes_dispatch");
    add.run("assistant",null,"private",null,null);
    assert.equal(event(), "hermes_reply");
    db.exec("ALTER TABLE messages ADD COLUMN _compressed_summary INTEGER; UPDATE messages SET _compressed_summary=1 WHERE id=(SELECT max(id) FROM messages)");
    assert.equal(event(), "hermes_compression");
    add.run("assistant","stop","private",null,null);
    assert.equal(event(), "hermes_assistant");
    db.exec("UPDATE sessions SET ended_at=120 WHERE id='a'");
    assert.equal(event(), "hermes_session_ended");
    assert.equal(readState(db, 500), null);
  } finally {
    db.close();
  }
});
