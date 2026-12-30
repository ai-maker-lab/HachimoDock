"use strict";

// Private child stdio only. Rust owns both loopback listeners, checks the peer
// and forwards original Host, Origin, Fetch Metadata and Authorization headers.
// Every request goes through the same handler as an independent HTTP server.
const { EventEmitter } = require("node:events");
const { PassThrough, Readable } = require("node:stream");
const { readManagedBootstrap } = require("./local-capability");

const MAX_LINE = 1024 * 1024;
const MAX_PENDING = 8 * MAX_LINE;
const CHUNK_BYTES = 48 * 1024;
const NATIVE_LOG = Symbol.for("hachimi.nativeLog");
const protocolError = () => new Error("invalid managed bridge frame");

// Reserve the original writer before adapters or workers can log to stdout.
// Do this only for the managed executable, never when the package is imported.
function reserveStdout() {
  const write = process.stdout.write.bind(process.stdout);
  process.stdout.write = process.stderr.write.bind(process.stderr);
  return write;
}

async function* records(input) {
  let chunks = [], bytes = 0, limit = 1024;
  for await (const chunk of input) {
    let begin = 0;
    while (begin < chunk.length) {
      const end = chunk.indexOf(10, begin);
      const part = chunk.subarray(begin, end < 0 ? chunk.length : end);
      bytes += part.length;
      if (bytes > limit) throw protocolError();
      chunks.push(part);
      if (end < 0) break;
      const line = Buffer.concat(chunks, bytes);
      chunks = [];
      bytes = 0;
      limit = MAX_LINE - 1; // Include the NDJSON delimiter in the line budget.
      begin = end + 1;
      yield line;
    }
  }
  if (bytes) throw protocolError();
}

function forwardedRequest(frame, port) {
  const { method, url, headers, body = "" } = frame;
  if (typeof method !== "string" || !/^[A-Z]+$/.test(method) ||
      typeof url !== "string" || /[\r\n\0]/.test(url) ||
      !headers || typeof headers !== "object" || Array.isArray(headers) ||
      typeof body !== "string") throw protocolError();
  const normalized = Object.create(null);
  for (const [name, value] of Object.entries(headers)) {
    const key = name.toLowerCase();
    if (Object.hasOwn(normalized, key) || typeof value !== "string" ||
        /[\r\n\0]/.test(value)) throw protocolError();
    normalized[key] = value;
  }
  const data = Buffer.from(body, "base64");
  if (data.toString("base64") !== body) throw protocolError();
  const req = Readable.from(data.length ? [data] : []);
  return Object.assign(req, {
    method, url, headers: normalized,
    socket: { remoteAddress: "127.0.0.1", localPort: port },
  });
}

// The two handlers only need the response methods below. Keep close distinct
// from end so disconnects cancel long polls and abort active SSE injections.
class ManagedResponse extends EventEmitter {
  constructor(channel, id) {
    super();
    this.channel = channel;
    this.id = id;
    this.headersSent = this.writableEnded = this.destroyed = false;
  }

  writeHead(status, headers) {
    if (this.destroyed || this.headersSent) return;
    this.headersSent = true;
    this.channel.send({ type: "head", id: this.id, status, headers });
  }

  write(chunk) {
    if (this.destroyed || this.writableEnded) return false;
    const bytes = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
    for (let offset = 0; offset < bytes.length; offset += CHUNK_BYTES) {
      const body = bytes.subarray(offset, offset + CHUNK_BYTES).toString("base64");
      if (!this.channel.send({ type: "data", id: this.id, body }, true)) {
        this.close("abort");
        return false;
      }
    }
    return true;
  }

  end(chunk) {
    if (this.destroyed || this.writableEnded) return;
    if (chunk !== undefined && !this.write(chunk)) return;
    this.writableEnded = true;
    this.close("end");
  }

  close(type) {
    if (this.destroyed) return;
    this.destroyed = true;
    this.channel.active.delete(this.id);
    if (type) this.channel.send({ type, id: this.id });
    this.emit("close");
  }
}

class ManagedHttp {
  constructor(input, write) {
    this.input = input;
    this.write = write;
    this.lines = records(input);
    this.active = new Map();
    this.logs = new Map();
    this.nextLog = 1;
    this.pending = 0;
    this.pendingFrames = 0;
    this.closed = false;
  }

  async bootstrap() {
    const line = await this.lines.next();
    if (line.done) throw protocolError();
    return readManagedBootstrap([line.value]);
  }

  // A busy stream may not grow the process write queue indefinitely. Reserve
  // control capacity for aborts and revisions. A stalled parent ends the child.
  send(frame, optional = false) {
    if (this.closed) return false;
    const line = JSON.stringify(frame) + "\n";
    const bytes = Buffer.byteLength(line);
    if (bytes > MAX_LINE || this.pendingFrames >= (optional ? 8192 : 8448) ||
        this.pending + bytes > MAX_PENDING + (optional ? 0 : 128 * 1024)) {
      if (!optional) this.stop("pipe-overflow");
      return false;
    }
    this.pending += bytes;
    this.pendingFrames++;
    this.stall ??= setTimeout(() => this.stop("pipe-stalled"), 30000).unref();
    try {
      this.write(line, error => {
        this.pending -= bytes;
        this.pendingFrames--;
        if (error) return this.stop("pipe-write");
        if (this.pending) this.stall?.refresh();
        else {
          clearTimeout(this.stall);
          this.stall = null;
        }
      });
      return true;
    } catch {
      this.stop("pipe-write");
      return false;
    }
  }

  revision(kind, keys) {
    this.send({ type: "revision", kind: kind === "speech" ? "speech" : "state", keys });
  }

  async nativeLog(request) {
    if (!request || typeof request !== "object" || this.closed || this.logs.size >= 8) {
      throw new Error("native log reader unavailable");
    }
    const id = this.nextLog++;
    return new Promise((resolve, reject) => {
      const finish = response => {
        clearTimeout(timeout);
        this.logs.delete(id);
        if (response == null) reject(new Error("native log request failed"));
        else resolve(response);
      };
      const timeout = setTimeout(() => finish(null), 15000);
      this.logs.set(id, finish);
      try {
        if (!this.send({ type: "log", id, request }, true)) finish(null);
      } catch { finish(null); }
    });
  }

  dispatch(frame) {
    const { id, type, service } = frame;
    if (!Number.isSafeInteger(id) || id <= 0) throw protocolError();
    if (type === "log") return this.logs.get(id)?.(frame.response);
    if (type === "cancel") return this.active.get(id)?.close();
    if (type !== "request" || this.active.has(id)) throw protocolError();
    if (this.active.size >= 48) return this.send({ type: "abort", id });
    const handler = service === "bus" ? this.bus : service === "hook" ? this.hook : null;
    if (!handler) throw protocolError();
    const res = new ManagedResponse(this, id);
    this.active.set(id, res);
    try {
      const req = forwardedRequest(frame, service === "bus" ? this.bus.port_() : this.hook.port);
      Promise.resolve(handler.handleRequest(req, res)).catch(() => res.close("abort"));
    } catch { res.close("abort"); }
  }

  async start(hook, bus, shutdown) {
    if (this.closed) return shutdown("pipe-closed");
    this.hook = hook;
    this.bus = bus;
    this.shutdown = shutdown;
    this.send({ type: "ready" });
    try {
      for await (const line of this.lines) {
        if (this.closed) break;
        this.dispatch(JSON.parse(line));
      }
    } catch {
      // Never print malformed input, which can contain credentials or text.
      return this.stop("pipe-invalid");
    }
    this.stop("pipe-eof");
  }

  stop(reason) {
    if (this.closed) return;
    this.closed = true;
    clearTimeout(this.stall);
    this.input.destroy();
    for (const res of this.active.values()) res.close();
    for (const finish of this.logs.values()) finish(null);
    if (process[NATIVE_LOG] === this.readLog) delete process[NATIVE_LOG];
    if (reason) this.shutdown?.(reason);
  }

  installLogReader() {
    this.readLog = request => this.nativeLog(request);
    process[NATIVE_LOG] = this.readLog;
  }
}

// The authenticated hook may submit a button injection to its own bus. Reuse
// the normal control checks and SSE parser without re-entering the listener.
function injectLocal(bus, body, timeoutMs, onResponse, onError) {
  const req = Readable.from([Buffer.from(JSON.stringify(body))]);
  Object.assign(req, {
    method: "POST", url: "/agent/inject",
    socket: { remoteAddress: "127.0.0.1", localPort: bus.port_() },
    headers: { host: "127.0.0.1:" + bus.port_(), authorization: bus.authorizationHeaders("control").Authorization },
  });
  const res = new PassThrough();
  const timer = setTimeout(() => {
    res.destroy(Object.assign(new Error("agent-session-bus inject timeout"), {
      code: "AGENT_BUS_INJECT_TIMEOUT", statusCode: 504,
    }));
  }, timeoutMs);
  res.writeHead = status => {
    res.headersSent = true;
    res.statusCode = status;
    onResponse(res);
    res.on("data", () => timer.refresh());
  };
  res.once("close", () => clearTimeout(timer));
  res.once("error", onError);
  bus.handleRequest(req, res).catch(error => res.destroy(error));
}

module.exports = { ManagedHttp, reserveStdout, injectLocal };
