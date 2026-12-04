export const WIDTH = 640;
export const HEIGHT = 480;
export const NATIVE_CANVAS = "640x480-v1";
export const HOST_PROFILE = "hachi-host-v1";
export const AUDIO_PROFILE = "hachi-audio-v2";
export const MAX_WASM_BYTES = 192 * 1024;
export const NETWORK_PROFILE = "component-network-v1";
export const VAULT_PROFILE = "component-vault-v1";
const vaultImports = ["credential_write", "credential_read", "credential_erase"];
const networkImports = ["service_submit", "service_poll", "service_read", "service_release"];
const hostImports = ["clock_read", "uv_read", "random_u32"];
const allowedImports = new Set(["canvas640", "text", "rect", "blit", "sprite", "tone", "sample", "load", "save", "media_cmd", ...hostImports, ...networkImports, ...vaultImports]);
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export function checkProfile(bytes) {
  if (bytes.length < 8 || bytes.length > MAX_WASM_BYTES ||
      ![0, 97, 115, 109, 1, 0, 0, 0].every((value, i) => bytes[i] === value)) {
    throw new Error("WASM 文件头或大小无效");
  }
  let offset = 8;
  function u32(limit) {
    let value = 0;
    for (let shift = 0; shift <= 28 && offset < limit; shift += 7) {
      const byte = bytes[offset++];
      if (shift === 28 && byte > 15) break;
      value += (byte & 127) * 2 ** shift;
      if (!(byte & 128)) return value;
    }
    throw new Error("WASM 区段编码无效");
  }
  function vector(end) {
    const size = u32(end);
    if (offset + size > end) throw new Error("WASM 接口类型无效");
    const start = offset;
    offset += size;
    return bytes.subarray(start, offset);
  }
  let typeSection;
  let memory = false;
  while (offset < bytes.length) {
    const id = bytes[offset++];
    const size = u32(bytes.length);
    const end = offset + size;
    if (end > bytes.length || id === 8) throw new Error("WASM 区段无效或包含 start");
    if (id === 1) typeSection = [offset, end];
    if (id === 2) {
      const count = u32(end);
      for (let n = 0; n < count; n++) {
        vector(end);
        const name = utf8.decode(vector(end));
        if (offset >= end || bytes[offset++] !== 0) throw new Error("WASM 只支持函数导入");
        const index = u32(end);
        if (!vaultImports.includes(name)) continue;
        const resume = offset;
        if (!typeSection) throw new Error("WASM 凭据接口缺少类型声明");
        const [start, limit] = typeSection;
        offset = start;
        if (index >= u32(limit)) throw new Error("WASM 凭据接口类型索引无效");
        for (let i = 0; i <= index; i++) {
          if (offset >= limit || bytes[offset++] !== 0x60) throw new Error("WASM 函数类型无效");
          const params = vector(limit), results = vector(limit);
          if (i === index && (params.length !== (name === "credential_erase" ? 1 : 3) ||
              !params.every(type => type === 0x7f) || results.length !== 1 || results[0] !== 0x7f)) {
            throw new Error("WASM 凭据接口签名不匹配");
          }
        }
        offset = resume;
      }
    }
    if (id === 5) {
      if (memory || u32(end) !== 1 || u32(end) !== 1) throw new Error("模块必须声明固定内存");
      const pages = u32(end);
      if ((pages !== 2 && pages !== 4) || u32(end) !== pages || offset !== end) {
        throw new Error("模块必须声明两页或四页固定内存");
      }
      memory = true;
    }
    offset = end;
  }
  if (!memory) throw new Error("缺少组件内存");
}

export async function createRuntime(bytes, initialSave = {}, host = {}) {
  checkProfile(bytes);
  const module = await WebAssembly.compile(bytes);
  const imports = WebAssembly.Module.imports(module);
  if (imports.length > allowedImports.size) throw new Error("宿主接口导入数量超限");
  const names = new Set();
  for (const item of imports) {
    if (item.module !== "hachi" || item.kind !== "function" || !allowedImports.has(item.name) || names.has(item.name)) {
      throw new Error("组件导入了未开放或重复的宿主接口");
    }
    names.add(item.name);
  }
  if (!names.has("canvas640")) throw new Error("组件需要按 640×480 原生画布重新构建");
  const hostProfile = hostImports.some(name => names.has(name)) ? HOST_PROFILE : undefined;
  const audioProfile = names.has("sample") ? AUDIO_PROFILE : undefined;
  const screenWidth = WIDTH;
  const screenHeight = HEIGHT;
  const required = { hachi_init: 0, hachi_event: 3, hachi_frame: 1 };
  const expectedExports = new Map(Object.keys(required).map(name => [name, "function"]));
  expectedExports.set("memory", "memory");
  const exported = WebAssembly.Module.exports(module);
  if (exported.length !== expectedExports.size ||
      exported.some(item => expectedExports.get(item.name) !== item.kind)) {
    throw new Error("组件导出的入口无效");
  }
  const networkProfile = networkImports.some(name => names.has(name)) ? NETWORK_PROFILE : undefined;
  const credentialProfile = vaultImports.some(name => names.has(name)) ? VAULT_PROFILE : undefined;
  if (Object.hasOwn(host, "credentials") && credentialProfile !== host.credentials) {
    throw new Error("WASM 模块与组件包的凭据存储声明不一致");
  }
  const credentials = new Array(8);
  let credentialCalls = 0;
  function credentialBuffer(slot, ptr, size) {
    const memory = instance.exports.memory.buffer;
    if (slot < 0 || slot >= credentials.length || ptr < 0 || size < 1 || size > 512 || ptr + size > memory.byteLength) return null;
    return new Uint8Array(memory, ptr, size);
  }
  let serviceCalls = 0;
  let pixels, texts, tones, saves, operations, area, textWork, frame;
  let sampleEvent, cue, music;
  const slots = {};
  for (const [key, value] of Object.entries(initialSave)) {
    if (/^[0-7]$/.test(key) && (value | 0) === value) slots[key] = value;
  }
  function region(x, y, w, h) {
    if (++operations > 128) throw new Error("本次绘图指令过多");
    if (w < 1 || h < 1 || w > screenWidth || h > screenHeight) return;
    if (x < -screenWidth || x >= screenWidth || y < -screenHeight || y >= screenHeight) return;
    const left = Math.max(0, x), top = Math.max(0, y);
    const right = Math.min(screenWidth, x + w), bottom = Math.min(screenHeight, y + h);
    if (right <= left || bottom <= top) return;
    area += (right - left) * (bottom - top);
    if (area > screenWidth * screenHeight * 4) throw new Error("本次绘图面积超限");
    return { left, top, right, bottom };
  }
  function snapshot(address, sample) {
    const offset = address >>> 0;
    const buffer = instance.exports.memory.buffer;
    if (!frame || offset + 16 > buffer.byteLength) throw new Error("宿主快照调用无效");
    const output = new DataView(buffer, offset, 16);
    output.setBigUint64(0, BigInt(sample?.time ?? 0), true);
    output.setInt32(8, sample?.value ?? 0, true);
    output.setUint32(12, sample?.age ?? 0, true);
    return sample?.status ?? 0;
  }
  function serviceRange(ptr, length, maximum) {
    const memory = instance.exports.memory.buffer.byteLength;
    if (ptr < 0 || length <= 0 || length > maximum || ptr > memory || length > memory - ptr) return false;
    return ++serviceCalls <= 8;
  }
  function mockResult(value) { return (value | 0) === value ? value : -3; }
  function serviceOutput(ptr, capacity, value, terminated) {
    if (value == null) return 0;
    if (!(value instanceof Uint8Array) || value.length > capacity - (terminated ? 1 : 0)) return -5;
    const out = new Uint8Array(instance.exports.memory.buffer, ptr, capacity);
    out.set(value);
    if (terminated) out[value.length] = 0;
    return value.length;
  }
  const instance = await WebAssembly.instantiate(module, { hachi: {
    canvas640() {},
    text(x, y, px, rgb, address, length) {
      const memory = instance.exports.memory.buffer;
      const offset = address >>> 0;
      if (!frame || x < 0 || x >= 640 || y < 0 || y >= 480 ||
          px < 12 || px > 48 || length < 1 || length > 127 || offset + length > memory.byteLength)
        throw new Error("文字参数无效");
      const value = utf8.decode(new Uint8Array(memory, offset, length));
      if (/[\u0000-\u001f\u007f]/.test(value)) throw new Error("文字必须是单行 UTF-8");
      textWork += Array.from(value).length * px * px;
      if (texts.length >= 40 || textWork > 240000) throw new Error("文字预算超限");
      texts.push({ x, y, px, rgb: rgb & 0xffffff, value });
    },
    clock_read(kind, address) {
      const time = host.now ? host.now() : Date.now();
      if (kind === 4) {
        const weather = host.weather?.();
        const status = snapshot(address, null);
        if (!weather) return status;
        const out = new DataView(instance.exports.memory.buffer, address >>> 0, 16);
        out.setBigUint64(0, BigInt(weather.forecastMs), true);
        out.setInt32(8, weather.temperatureCenti, true);
        out.setUint16(12, weather.windDmps ?? 65535, true);
        out.setUint8(14, weather.condition);
        return 1;
      }
      if (kind === 3) {
        const value = host.agentUsage?.();
        const status = snapshot(address, null);
        if (!value) return status;
        const out = new DataView(instance.exports.memory.buffer, address >>> 0, 16);
        out.setBigUint64(0, BigInt(value.today), true);
        out.setBigUint64(8, BigInt(value.last60s), true);
        return 1;
      }
      if (kind === 0) return snapshot(address, time === null ? null : {
        time, value: -new Date(time).getTimezoneOffset(), status: 1,
      });
      if (kind === 1) return snapshot(address, {
        time: host.monotonic ? host.monotonic() : Math.trunc(performance.now()), status: 1,
      });
      return snapshot(address, null);
    },
    uv_read(address) { return snapshot(address, host.uv?.()); },
    random_u32() { return host.random ? host.random() : crypto.getRandomValues(new Uint32Array(1))[0]; },
    media_cmd() {},
    sample(index) {
      const background = index >= 64;
      if (!sampleEvent || (background ? music : cue) !== undefined || index < -1 || index > 128) {
        throw new Error("WASM 语音调用无效");
      }
      if (background) music = index === 128 ? -1 : index - 64;
      else cue = index;
    },
    rect(x, y, w, h, rgb) {
      const box = region(x, y, w, h);
      if (box) pixels.push({ kind: "rect", x: box.left, y: box.top,
        w: box.right - box.left, h: box.bottom - box.top, rgb: rgb & 0xffffff });
    },
    blit(x, y, w, h, address) {
      const box = region(x, y, w, h);
      if (!box) return;
      const memory = instance.exports.memory.buffer;
      const offset = address >>> 0;
      if (offset + w * h * 2 > memory.byteLength) throw new Error("像素地址越界");
      const source = new DataView(memory, offset, w * h * 2);
      const width = box.right - box.left, height = box.bottom - box.top;
      const data = new Uint16Array(width * height);
      for (let row = 0; row < height; ++row) {
        for (let column = 0; column < width; ++column) {
          const index = ((box.top - y + row) * w + box.left - x + column) * 2;
          data[row * width + column] = source.getUint16(index, true);
        }
      }
      pixels.push({ kind: "blit", x: box.left, y: box.top, w: width, h: height, data });
    },
    sprite(x, y, w, h, address, length) {
      const box = region(x, y, w, h);
      if (!box) return;
      const memory = instance.exports.memory.buffer;
      const offset = address >>> 0;
      if (length < 1 || length > 65536 || offset + length > memory.byteLength)
        throw new Error("素材地址越界");
      const source = new Uint8Array(memory, offset, length);
      const count = source[0];
      let cursor = 1 + count * 2, position = 0;
      if (!count || cursor > length) throw new Error("素材调色板无效");
      const width = box.right - box.left, height = box.bottom - box.top;
      const data = new Uint16Array(width * height), mask = new Uint8Array(width * height);
      const previous = new Uint8Array(w);
      while (position < w * h && cursor < length) {
        const code = source[cursor++], run = (code & 127) + 1, literal = code < 128;
        const consumed = literal ? run : 1;
        if (cursor + consumed > length || position + run > w * h) throw new Error("素材长度无效");
        for (let i = 0; i < run; ++i, ++position) {
          const encoded = source[cursor + (literal ? i : 0)];
          if (encoded > count + 1) throw new Error("素材调色板索引无效");
          const column = position % w;
          const index = encoded ? encoded - 1 : previous[column];
          previous[column] = index;
          const px = x + column, py = y + Math.floor(position / w);
          if (index && px >= box.left && px < box.right && py >= box.top && py < box.bottom) {
            const at = (py - box.top) * width + px - box.left;
            data[at] = source[2 * index - 1] | (source[2 * index] << 8);
            mask[at] = 1;
          }
        }
        cursor += consumed;
      }
      if (position !== w * h || cursor !== length) throw new Error("素材长度无效");
      pixels.push({ kind: "blit", x: box.left, y: box.top, w: width, h: height, data, mask });
    },
    tone(hz, ms, volume) {
      if (hz >= 40 && hz <= 8000 && ms >= 1 && ms <= 2000 && volume >= 0 && volume <= 100) {
        if (tones.length >= 8) throw new Error("本次音频事件过多");
        tones.push({ hz, ms, volume });
      }
    },
    credential_write(slot, ptr, len) {
      if (++credentialCalls > 8) return -3;
      const src = credentialBuffer(slot, ptr, len);
      if (!src) return -2;
      const value = src.slice();
      credentials[slot]?.fill(0);
      credentials[slot] = value;
      return 0;
    },
    credential_read(slot, ptr, cap) {
      if (++credentialCalls > 8) return -3;
      const dst = credentialBuffer(slot, ptr, cap);
      if (!dst) return -2;
      const value = credentials[slot];
      if (!value) return -1;
      if (value.length > cap) return -2;
      dst.set(value);
      return value.length;
    },
    credential_erase(slot) {
      if (++credentialCalls > 8) return -3;
      if (slot < 0 || slot >= credentials.length) return -2;
      credentials[slot]?.fill(0);
      credentials[slot] = undefined;
      return 0;
    },
    service_submit(ptr, length) {
      if (!serviceRange(ptr, length, 8192)) return -3;
      return host.services ? mockResult(host.services.submit(new Uint8Array(instance.exports.memory.buffer, ptr, length).slice())) : -1;
    },
    service_poll(ptr, capacity) {
      if (!serviceRange(ptr, capacity, 512)) return -3;
      return host.services ? serviceOutput(ptr, capacity, host.services.poll(capacity), true) : -1;
    },
    service_read(handle, offset, ptr, capacity) {
      if (!serviceRange(ptr, capacity, 4096)) return -3;
      return host.services ? serviceOutput(ptr, capacity, host.services.read(handle >>> 0, offset >>> 0, capacity), false) : -1;
    },
    service_release(handle) {
      if (++serviceCalls > 8) return -3;
      return host.services ? mockResult(host.services.release(handle >>> 0)) : -1;
    },
    load(slot, fallback) {
      return slot >= 0 && slot < 8 ? slots[slot] ?? fallback : fallback;
    },
    save(slot, value) {
      if (slot < 0 || slot >= 8) return;
      if (saves.length >= 8) throw new Error("本次存档写入过多");
      saves.push([slot, value]);
      slots[slot] = value;
    },
  } });
  const exports = instance.exports;
  for (const [name, argc] of Object.entries(required)) {
    if (typeof exports[name] !== "function" || exports[name].length !== argc) {
      throw new Error("组件入口不完整");
    }
  }
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error("组件未导出内存");
  function run(type, args) {
    sampleEvent = type === "frame" || (type === "event" && [1, 3, 4].includes(args[0]));
    cue = music = undefined;
    pixels = []; texts = []; tones = []; saves = [];
    credentialCalls = 0; serviceCalls = 0; operations = 0; area = 0; textWork = 0; frame = type === "frame";
    const entry = { init: "hachi_init", event: "hachi_event", frame: "hachi_frame" }[type];
    if (!entry) throw new Error("未知组件事件");
    const before = { ...slots };
    try {
      exports[entry](...args);
    } catch (error) {
      for (const key of Object.keys(slots)) delete slots[key];
      Object.assign(slots, before);
      throw error;
    }
    return { hostProfile, audioProfile, networkProfile, credentialProfile, cue, music, pixels, texts, tones, saves, width: screenWidth, height: screenHeight, frame, init: type === "init" };
  }
  return run;
}
