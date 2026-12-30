"use strict";
/**
 * [Input] Environment variables (`CLAWD_BRIDGE_PORT`, `CLAWD_HOST_PREFIX`) and local capability descriptor `hook.json`.
 * [Output] Thin wrapper over audited `./server-config.js` adding remote Linux SSH-tunnel port and host-prefix resolution without altering upstream MIT bytes.
 * [Pos] Bridge hook helper in pc/src-tauri/bridge/hooks.
 */

const { descriptorPath, readDescriptor } = require("../packages/agent-session-bus/src/local-capability");
const serverConfig = require("./server-config");

function normalizePort(value) {
  const port = Number(value);
  return serverConfig.SERVER_PORTS.includes(port) ? port : null;
}

function readEnvPort(env = process.env) {
  return normalizePort(env.CLAWD_BRIDGE_PORT);
}

function readCapabilityHookPort() {
  try {
    return normalizePort(readDescriptor(descriptorPath("hook")).hookPort);
  } catch {
    return null;
  }
}

function readHostPrefix(env = process.env) {
  const envPrefix = typeof env.CLAWD_HOST_PREFIX === "string"
    ? env.CLAWD_HOST_PREFIX.replace(/[\r\n\t]+/g, " ").trim().slice(0, 64)
    : "";
  if (envPrefix) return envPrefix;
  return serverConfig.readHostPrefix();
}

function resolveRemotePreferredPorts(options = {}) {
  const ports = [];
  const add = (value) => {
    const port = normalizePort(value);
    if (port && !ports.includes(port)) ports.push(port);
  };
  const explicit = options.preferredPort;
  if (Array.isArray(explicit)) explicit.forEach(add);
  else add(explicit);
  const envPort = Object.prototype.hasOwnProperty.call(options, "envPort")
    ? normalizePort(options.envPort)
    : readEnvPort();
  const capabilityPort = Object.prototype.hasOwnProperty.call(options, "capabilityPort")
    ? normalizePort(options.capabilityPort)
    : readCapabilityHookPort();
  add(envPort);
  add(capabilityPort);
  return ports;
}

function postStateToRunningServer(data, options = {}, onDone) {
  if (typeof options === "function") {
    onDone = options;
    options = {};
  }
  const preferredPort = resolveRemotePreferredPorts(options);
  return serverConfig.postStateToRunningServer(
    data,
    preferredPort.length > 0 ? { ...options, preferredPort } : options,
    onDone,
  );
}

module.exports = {
  ...serverConfig,
  postStateToRunningServer,
  readCapabilityHookPort,
  readEnvPort,
  readHostPrefix,
  resolveRemotePreferredPorts,
};
