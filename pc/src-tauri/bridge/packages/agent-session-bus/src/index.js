"use strict";

const { AgentSessionBus } = require("./server");
const { AdapterRegistry } = require("./registry");
const { BaseAdapter } = require("./adapters/base");
const { MockAdapter } = require("./adapters/mock");
const { defaultLog } = require("./log");
const { readPort } = require("./env");

// The managed Bridge advertises every adapter at startup but pays for a
// module only on the first status probe, session scan or action for its id.
const adaptersById = [
  ["claude-code", "ClaudeCodeAdapter", "claude-code", "claude"],
  ["codex", "CodexAdapter", "codex"],
  ["openclaw", "OpenClawAdapter", "openclaw"],
  ["mimocode", "MiMoCodeAdapter", "mimocode"],
  ["workbuddy", "WorkBuddyAdapter", "workbuddy"],
  ["devin", "DevinAdapter", "devin"],
  ["deepseek-harness", "DshAdapter", "dsh", "dsh"],
  ["cursor-agent", "CursorAgentAdapter", "cursor-agent"],
  ["kiro", "KiroAdapter", "kiro"],
  ["mico", "MicoAdapter", "mico"],
  ["pi", "PiAdapter", "pi"],
  ["opencode", "OpenCodeAdapter", "opencode"],
  ["hermes", "HermesAdapter", "hermes"],
  ...["trae", "qoder", "doubao-work", "qianwen-work", "minimax", "orca", "antigravity"].map(
    agentId => [agentId, "DesktopComposerAdapter", "desktop-composer"]),
];

function createDefaultAdapters({ log, scopeLog, lazy = false } = {}) {
  return adaptersById.map(([agentId, name, file, scope = agentId]) => {
    const create = () => {
      const Adapter = require("./adapters/" + file)[name];
      const logger = typeof scopeLog === "function" ? scopeLog(scope) : log || defaultLog;
      const instance = new Adapter({ agentId, log: logger });
      if (instance.agentId !== agentId) throw new Error("adapter registration mismatch");
      return instance;
    };
    if (!lazy) return create();
    let instance;
    const load = () => instance ??= create();
    return {
      agentId,
      get supportsDirectInject() { return load().supportsDirectInject; },
      isAvailable: (...args) => load().isAvailable(...args),
      listSessions: (...args) => load().listSessions(...args),
      resolveActive: (...args) => load().resolveActive(...args),
      openNew: (...args) => load().openNew(...args),
      inject: (...args) => load().inject(...args),
      dispose: () => instance?.dispose?.(),
    };
  });
}

/**
 * Factory used by callers (the bridge sidecar's main()) to embed the bus.
 *
 * @param {object} opts
 * @param {number}  [opts.port]      override default 8181 / AGENT_BUS_PORT
 * @param {string}  [opts.host]      defaults to 127.0.0.1
 * @param {Array<BaseAdapter>} [opts.adapters]   adapter instances to register
 * @param {() => object} [opts.followHealthProvider]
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
  followHealthProvider,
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
    followHealthProvider,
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
  createDefaultAdapters,
};

for (const [, name, file] of adaptersById) {
  if (!Object.hasOwn(module.exports, name)) {
    Object.defineProperty(module.exports, name, {
      enumerable: true,
      get: () => require("./adapters/" + file)[name],
    });
  }
}
