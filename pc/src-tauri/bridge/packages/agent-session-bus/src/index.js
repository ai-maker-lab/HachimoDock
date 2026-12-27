"use strict";

const { AgentSessionBus } = require("./server");
const { AdapterRegistry } = require("./registry");
const { BaseAdapter } = require("./adapters/base");
const { MockAdapter } = require("./adapters/mock");
const { ClaudeCodeAdapter } = require("./adapters/claude-code");
const { CodexAdapter } = require("./adapters/codex");
const { OpenClawAdapter } = require("./adapters/openclaw");
const { MiMoCodeAdapter } = require("./adapters/mimocode");
const { WorkBuddyAdapter } = require("./adapters/workbuddy");
const { DevinAdapter } = require("./adapters/devin");
const { DshAdapter } = require("./adapters/dsh");
const { CursorAgentAdapter } = require("./adapters/cursor-agent");
const { DesktopComposerAdapter } = require("./adapters/desktop-composer");
const { KiroAdapter } = require("./adapters/kiro");
const { MicoAdapter } = require("./adapters/mico");
const { OpenCodeAdapter } = require("./adapters/opencode");
const { HermesAdapter } = require("./adapters/hermes");
const { PiAdapter } = require("./adapters/pi");
const { defaultLog } = require("./log");
const { readPort } = require("./env");

function createDefaultAdapters({ log, scopeLog } = {}) {
  const loggerFor = (name) => (typeof scopeLog === "function" ? scopeLog(name) : (log || defaultLog));
  return [
    new ClaudeCodeAdapter({ log: loggerFor("claude") }),
    new CodexAdapter({ log: loggerFor("codex") }),
    new OpenClawAdapter({ log: loggerFor("openclaw") }),
    new MiMoCodeAdapter({ log: loggerFor("mimocode") }),
    new WorkBuddyAdapter({ log: loggerFor("workbuddy") }),
    new DevinAdapter({ log: loggerFor("devin") }),
    new DshAdapter({ log: loggerFor("dsh") }),
    new CursorAgentAdapter({ log: loggerFor("cursor-agent") }),
    new KiroAdapter({ log: loggerFor("kiro") }),
    new MicoAdapter({ log: loggerFor("mico") }),
    new OpenCodeAdapter({ log: loggerFor("opencode") }),
    new HermesAdapter({ log: loggerFor("hermes") }),
    new PiAdapter({ log: loggerFor("pi") }),
    ...["trae", "qoder", "doubao-work", "qianwen-work", "antigravity"].map(
      (agentId) => new DesktopComposerAdapter({ agentId, log: loggerFor(agentId) }),
    ),
  ];
}

/**
 * Factory used by callers (the bridge sidecar's main()) to embed the bus.
 *
 * @param {object} opts
 * @param {number}  [opts.port]      override default 8181 / AGENT_BUS_PORT
 * @param {string}  [opts.host]      defaults to 127.0.0.1
 * @param {Array<BaseAdapter>} [opts.adapters]   adapter instances to register
 * @param {(agentId: string) => Array<object>|Promise<Array<object>>} [opts.sessionStatusProvider]
 * @param {(agentId: string, options: object) => object|Promise<object>} [opts.sessionEventProvider]
 * @param {(level: string, msg: string, details?: object) => void} [opts.log]
 * @returns {AgentSessionBus}
 */
function createAgentSessionBus({
  port,
  host = "127.0.0.1",
  adapters = [],
  capability,
  sessionStatusProvider,
  sessionEventProvider,
  log,
} = {}) {
  const finalLog = log || defaultLog;
  const finalPort = Number.isFinite(port) ? port : readPort(process.env);
  const registry = new AdapterRegistry({ adapters, log: finalLog });
  return new AgentSessionBus({
    port: finalPort,
    host,
    registry,
    capability,
    sessionStatusProvider,
    sessionEventProvider,
    log: finalLog,
  });
}

module.exports = {
  createAgentSessionBus,
  AgentSessionBus,
  AdapterRegistry,
  BaseAdapter,
  MockAdapter,
  ClaudeCodeAdapter,
  CodexAdapter,
  OpenClawAdapter,
  MiMoCodeAdapter,
  WorkBuddyAdapter,
  DevinAdapter,
  DshAdapter,
  CursorAgentAdapter,
  DesktopComposerAdapter,
  KiroAdapter,
  MicoAdapter,
  OpenCodeAdapter,
  HermesAdapter,
  PiAdapter,
  createDefaultAdapters,
};
