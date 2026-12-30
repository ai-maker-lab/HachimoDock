"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { EventEmitter } = require("node:events");
const { DatabaseSync } = require("node:sqlite");
const { startOrcaMonitor, orcaLocations, orcaDataDir } = require("../agents/orca-monitor");
const { SessionMetricsTracker } = require("../packages/clawd-backend-service/src/status-metrics");
const { publishClawdState, shouldPublishHookState } = require("../packages/clawd-backend-service/src/headless-mqtt");

function fixture(t) {
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "orca-test-"));
  const file = path.join(dataDir, "agent-session-domain.db");
  const chat = new DatabaseSync(file);
  chat.exec(`PRAGMA journal_mode=WAL;
    CREATE TABLE agent_session_tabs (session_id TEXT);
    CREATE TABLE agent_session_records (session_id TEXT PRIMARY KEY,record_json TEXT);
    CREATE TABLE journal_chat_state (session_id TEXT PRIMARY KEY,epoch TEXT,last_activity_at INTEGER);
    CREATE TABLE journal_items (
      session_id TEXT,epoch TEXT DEFAULT 'now',item_id TEXT,ordinal INTEGER,sequence INTEGER,
      sequence_index INTEGER DEFAULT 0,turn_marker INTEGER DEFAULT 0,turn_item_id TEXT,root INTEGER DEFAULT 1,
      hidden INTEGER DEFAULT 0,subagent_row INTEGER DEFAULT 0,kind TEXT,lifecycle_state TEXT,turn_completed_at INTEGER,
      message_role TEXT,assistant_prose INTEGER DEFAULT 0,payload_json TEXT,prompt INTEGER DEFAULT 0,
      context_clear INTEGER DEFAULT 0,command_entry INTEGER DEFAULT 0,queue_command_turn INTEGER DEFAULT 0,
      unverified_end INTEGER DEFAULT 0,signed_out INTEGER DEFAULT 0,PRIMARY KEY(session_id,epoch,item_id));`);
  const events = [], speech = [], states = [], watched = [], errors = [];
  let now = Date.now(), monitor;
  const metricsTracker = new SessionMetricsTracker();
  const config = { channel: "orca-local", metricsTracker, publisher: {
    publishSource: p => states.push(p), publishSpeech: (source, p) => speech.push({source,...p}),
  } };
  function begin(id = "PRIVATE_ID", turn = "a", seq = 1) {
    chat.prepare("INSERT INTO agent_session_tabs VALUES (?)").run(id);
    chat.prepare("INSERT OR REPLACE INTO agent_session_records VALUES (?,?)")
      .run(id, JSON.stringify({ conversationName: "测试对话", lastTurn: {prompt:"PRIVATE_REQUEST", reply:"PRIVATE_OLD"} }));
    chat.prepare("INSERT OR REPLACE INTO journal_chat_state VALUES (?,'now',?)").run(id,now);
    chat.prepare(`INSERT INTO journal_items(session_id,item_id,ordinal,sequence,kind,message_role,prompt,payload_json)
      VALUES (?,?,?,?,'message','user',1,'{"body":{"text":"PRIVATE_REQUEST"}}')`).run(id, "u"+turn, seq, seq);
    chat.prepare(`INSERT INTO journal_items(session_id,item_id,ordinal,sequence,kind,turn_marker,lifecycle_state,payload_json)
      VALUES (?,?,?,?,'turn',1,'running',?)`).run(id,turn,seq+1,seq+1, JSON.stringify({body:{userItemId:"u"+turn}}));
  }
  function complete(id = "PRIVATE_ID", turn = "a", outcome = "success") {
    chat.prepare(`UPDATE journal_items SET lifecycle_state='completed', turn_completed_at=?,
        payload_json=json_set(payload_json,'$.body.outcome',?) WHERE session_id=? AND item_id=?`)
      .run(now, outcome, id, turn);
  }
  function step(n, { id="PRIVATE_ID", turn="a", kind="message", role="assistant", state=null, hidden=0,
    sub=0, blocks=[{type:"text",text:"新回复"}] }={}) {
    chat.prepare(`INSERT INTO journal_items(session_id,item_id,turn_item_id,ordinal,sequence,kind,message_role,
        assistant_prose,lifecycle_state,hidden,subagent_row,payload_json) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)`)
      .run(id,String(n),turn,n,n,kind,role,+(kind==="message" && role==="assistant"),state,hidden,sub,
        JSON.stringify({body:{kind,role,blocks}}));
  }
  function start() {
    monitor = startOrcaMonitor({ enabled:true,dataDir,clock:()=>now,
      watch(target,options,fn) {
        const watcher = new EventEmitter();
        watcher.on("change",fn);
        watcher.target=target;
        watcher.close=()=> { watcher.closed=true; };
        watched.push(watcher);
        return watcher;
      },
      onState(p) { events.push(p); publishClawdState(config,p); },
      onUnavailable() { errors.push("unavailable"); },
    });
    assert.deepEqual(errors,[]);
  }
  t.after(() => {
    monitor?.stop();
    if (chat.isOpen) chat.close();
    fs.rmSync(dataDir,{recursive:true,force:true});
    assert.doesNotMatch(JSON.stringify([events,speech,states]),/PRIVATE_/);
  });
  return { chat,states,speech,watched,events,errors,file,begin,step,complete,start,
    statuses:()=>metricsTracker.sessionStatuses("orca"), stop:()=>monitor.stop(),
    advance(ms){now+=ms;}, poll(){monitor.poll(); assert.deepEqual(errors,[]);} };
}

test("Orca discovers only the platform's data roots and rejects HTTP hook impersonation", () => {
  assert.equal(orcaDataDir({HOME:"/test"},"darwin"),"/test/Library/Application Support/orca");
  assert.equal(orcaDataDir({XDG_CONFIG_HOME:"/config"},"linux"),"/config/orca");
  assert.equal(orcaDataDir({HOME:"/test"},"linux"),"/test/.config/orca");
  assert.equal(orcaDataDir({APPDATA:"C:relative"},"win32"),null);
  assert.equal(orcaDataDir({APPDATA:"D:\\Profile"},"win32"),"D:\\Profile\\orca");
  assert.ok(orcaLocations({LOCALAPPDATA:"D:\\Apps"},"win32").includes("D:\\Apps\\Programs\\Orca\\Orca.exe"));
  assert.equal(shouldPublishHookState({http:{syncHooks:true}},"orca"),false);
});

test("Orca chat follows one current root per tab, suppresses tools and reasoning, expires once", t => {
  const f=fixture(t);
  f.begin();
  f.begin("old");
  f.complete("old");
  f.advance(10);
  f.start();
  assert.equal(f.events.length,1);
  assert.equal(f.events[0].display_content,"正在思考");
  assert.ok(f.watched.some(w => w.target===f.file+"-wal"));
  f.step(3,{kind:"tool-call",state:"running"});
  f.poll();
  assert.equal(f.events.at(-1).display_content,"正在使用工具");
  f.step(4,{kind:"approval",state:"pending"});
  f.poll();
  assert.equal(f.events.at(-1).state,"waiting_user");
  f.chat.exec("UPDATE journal_items SET lifecycle_state='answered' WHERE kind='approval'");
  f.step(5,{role:"reasoning",blocks:[{type:"text",text:"PRIVATE_THINK"}]});
  f.poll();
  f.step(6,{blocks:[{type:"reasoning",text:"PRIVATE_THINK"},{type:"text",text:"PRIVATE_HIDDEN",hidden:true},
    {type:"text",text:"正在处理是状态词。 <think>PRIVATE_THINK</think>sk-abcdefghijklmn"}]});
  f.step(7,{sub:1,blocks:[{type:"text",text:"PRIVATE_CHILD"}]});
  f.step(8,{hidden:1,blocks:[{type:"text",text:"PRIVATE_HIDDEN"}]});
  f.complete();
  f.poll(); f.poll();
  assert.equal(f.events.at(-1).state,"done");
  assert.equal(f.speech.at(-1).displayContent,"正在处理是状态词。 [密钥已隐藏]");
  assert.equal(f.speech.at(-1).source,"orca");
  assert.equal(new Set(f.events.map(e=>e.session_id)).size,1);
  assert.match(f.statuses()[0].id,/^orca-[a-f0-9]{24}$/);
  assert.equal(f.events.filter(e=>e.state==="done").length,1);
  f.advance(60000);f.poll();f.poll();
  assert.deepEqual(f.statuses(),[]);
  assert.equal(f.events.filter(e=>e.state==="idle").length,1);
});

test("Orca never substitutes old chat text across turns, tool-only completions or tab close", t => {
  const f=fixture(t);
  f.begin();f.start();
  f.step(3); f.complete(); f.poll();
  f.advance(30);
  f.begin("PRIVATE_ID","b",10); f.poll();
  assert.equal(f.statuses()[0].state,"working");
  f.step(12,{turn:"b",blocks:[{type:"text",text:"PRIVATE_NONFINAL"}]});
  f.step(13,{kind:"tool-call",turn:"b"});
  f.complete("PRIVATE_ID","b");f.poll();f.advance(1800);f.poll();
  assert.equal(f.speech.at(-1).displayContent,"已完成");
  f.begin("second");f.poll();
  assert.equal(f.statuses().length,2);
  f.complete("second","a","failure");f.poll();
  assert.equal(f.speech.at(-1).displayContent,"执行失败");
  f.chat.exec("DELETE FROM agent_session_tabs"); f.poll();
  assert.equal(f.statuses().length,0);
  f.stop();
  assert.ok(f.watched.every(w=>w.closed));
});

test("Orca can detect late commits, does not reopen a closed WAL or recreate its sidecars", t => {
  const f=fixture(t);
  f.start(); f.begin(); f.poll(); f.complete(); f.poll();
  f.advance(200);f.step(3);f.poll();
  assert.equal(f.speech.at(-1).displayContent,"新回复");
  f.stop();
  f.chat.close();
  assert.ok(!fs.existsSync(f.file+"-wal"));
  f.start(); f.poll();
  assert.ok(!fs.existsSync(f.file+"-wal") && !fs.existsSync(f.file+"-shm"));
});

test("Orca ignores non-chat journals, synthetic replies, inactive tabs, old epochs and cancellation", t => {
  const f = fixture(t);
  f.begin("hidden");
  f.begin("old");
  f.begin("synthetic");
  f.begin("cancelled");
  f.begin("not-open");
  f.begin("unprompted");
  f.chat.exec(`
    UPDATE journal_items SET hidden=1 WHERE session_id='hidden' AND kind='turn';
    UPDATE journal_chat_state SET epoch='changed' WHERE session_id='old';
    DELETE FROM agent_session_tabs WHERE session_id='not-open';
    UPDATE journal_items SET prompt=0 WHERE session_id='unprompted';
    CREATE TABLE rows(key TEXT,value TEXT);
    INSERT INTO rows VALUES ('entry','{"state":"done","text":"PRIVATE_OTHER"}');
  `);
  f.start();
  assert.equal(f.statuses().length, 2);
  f.complete("cancelled", "a", "cancellation");
  f.step(3, { id:"synthetic", blocks:[{type:"text",text:"PRIVATE_OTHER"}] });
  f.chat.exec("UPDATE journal_items SET payload_json=json_set(payload_json,'$.body.synthetic',1) WHERE item_id='3'");
  f.complete("synthetic");
  f.advance(1600);
  f.poll();
  assert.equal(f.statuses().length, 1);
  assert.equal(f.speech.at(-1).displayContent, "已完成");
  f.chat.exec("DELETE FROM agent_session_tabs WHERE session_id='synthetic'");
  f.poll();
  f.chat.exec("INSERT INTO agent_session_tabs VALUES ('synthetic')");
  f.poll();
  assert.equal(f.events.filter(e => e.state === "done").length, 1);
  assert.deepEqual(f.statuses(), []);
});
