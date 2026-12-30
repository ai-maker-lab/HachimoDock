// Disposable Node half of the Rust Agent delivery integration test.
// Use only a fresh synthetic state directory and an ephemeral loopback port.
import { createRequire } from "node:module";
import { createInterface } from "node:readline";
import { readdirSync, realpathSync } from "node:fs";
import { basename } from "node:path";

const require = createRequire(import.meta.url);
const state = realpathSync(process.argv[2]);
if(!basename(state).startsWith("hachimi-relay-") || readdirSync(state).length) throw Error("Expected an empty test directory");
const {createAgentSessionBus} = require("../src-tauri/bridge/packages/agent-session-bus/src/index.js");
const {LocalStatePublisher} = require("../src-tauri/bridge/packages/clawd-backend-service/src/headless-mqtt.js");
const bus = createAgentSessionBus({port:0,log(){}});
const publisher = new LocalStatePublisher({localStateDir:state, onCommit:(...keys)=>bus.stateChanged(...keys)});
const port = await bus.start();
const publish = (id, offset) => publisher.publishSource({
  source:"codex", sessionId:"test-"+id, state:"working", tsMs:Date.now(), displayContent:"fixture-"+offset
});
try {
  for (let i=0;i<63;i++) publish(i,0);
  // Only the test process receives this ephemeral token on its private pipe.
  if (process.stdout.isTTY) throw Error("Test harness required");
  process.stdout.write(JSON.stringify({port,authorization:bus.authorizationHeaders("read").Authorization})+"\n");
  for await (const line of createInterface({input:process.stdin})) {
    if (line==="exit") break;
    const seq=Number(line);
    if(!Number.isSafeInteger(seq) || seq<1 || seq>60) break;
    await new Promise(resolve=>setTimeout(resolve,seq%3===0?30:2));
    publish(seq%63,seq);
  }
} finally { await bus.stop(); }
