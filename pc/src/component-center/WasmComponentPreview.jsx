import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./wasm-preview/screen.css";

import {missingDeviceGlyphs} from "./device-text.js";
import fonts from "virtual:p4-wasm-font";
import {deviceFaces} from "./wasm-preview/device-faces.mjs";
import { createWasmFrameRenderer } from "./wasm-preview/frame.mjs";
import { MAX_WASM_BYTES } from "./wasm-preview/runtime.mjs";
import { loadAudioBank, SAMPLE_RATE } from "./wasm-preview/audio-bank.mjs";
import { resolveWasmControls } from "./wasm-preview/input.mjs";

const TOUCH_DOWN = 1, TOUCH_MOVE = 2, TOUCH_UP = 3, TOUCH_CANCEL = 6;
const KEY_DOWN = 4;

async function moduleBytes(id, versionHash, preview, signal) {
  const { resolveUrl, sha256 } = preview;
  if (resolveUrl) {
    const response = await fetch(await resolveUrl(), { signal });
    if (!response.ok) throw new Error("内置 WASM 模块无法读取");
    return new Uint8Array(await response.arrayBuffer());
  }
  const bytes = await invoke("read_component_wasm_preview", { id, versionHash, sha256 });
  return Uint8Array.from(bytes);
}

async function audioBytes(id, versionHash, preview, signal) {
  if (preview.resolveAudioUrl) {
    const response = await fetch(await preview.resolveAudioUrl(), { signal });
    if (!response.ok) throw new Error("内置 WASM 语音资源无法读取");
    return response.arrayBuffer();
  }
  if (preview.audioSha256) {
    return invoke("read_component_wasm_audio", { id, versionHash, sha256: preview.audioSha256 });
  }
  return null;
}

const drawFrame = createWasmFrameRenderer(fonts);

function playCue(context, bank, cue, current, loop = false) {
  if (cue === undefined || cue === -2) return;
  if (loop && current.current?.cue === cue) return;
  current.current?.stop();
  current.current = null;
  if (cue === -1 || context?.state !== "running") return;
  const pcm = bank?.(cue);
  if (!pcm) return;
  const voice = context.createBufferSource();
  voice.buffer = context.createBuffer(1, pcm.length, SAMPLE_RATE);
  voice.buffer.copyToChannel(pcm, 0);
  const gain = context.createGain();
  gain.gain.value = loop ? 0.3 : 0.7;
  voice.loop = loop;
  voice.cue = cue;
  voice.connect(gain);
  gain.connect(context.destination);
  current.current = voice;
  voice.onended = () => {
    if (current.current === voice) current.current = null;
    voice.disconnect();
    gain.disconnect();
  };
  voice.start();
}

function playTones(context, tones, voices) {
  if (context?.state !== "running") return;
  const tone = tones.at(-1);
  if (!tone) return;
  for (const voice of voices) voice.stop();
  voices.clear();
  const voice = context.createOscillator();
  const gain = context.createGain();
  const start = context.currentTime;
  const end = start + tone.ms / 1000;
  voice.type = "triangle";
  voice.frequency.value = tone.hz;
  gain.gain.setValueAtTime(0, start);
  gain.gain.linearRampToValueAtTime(tone.volume / 500, Math.min(start + 0.008, end));
  gain.gain.linearRampToValueAtTime(0, end + 0.004);
  voice.connect(gain);
  gain.connect(context.destination);
  voices.add(voice);
  voice.onended = () => {
    voices.delete(voice);
    voice.disconnect();
    gain.disconnect();
  };
  voice.start();
  voice.stop(end + 0.004);
}

export default function WasmComponentPreview({ component, bindings, active, reservedEvents }) {
  const canvas = useRef(null);
  const enqueue = useRef(null);
  const pointer = useRef(null);
  const keys = useRef(new Set());
  const audio = useRef(null);
  const voices = useRef(new Set());
  const speech = useRef(null);
  const music = useRef(null);
  const [visible, setVisible] = useState(() => !document.hidden);
  const [phase, setPhase] = useState("loading");
  const [error, setError] = useState("");
  const [fallbackGlyphs, setFallbackGlyphs] = useState("");
  const [missingGlyphs, setMissingGlyphs] = useState("");
  const [sound, setSound] = useState(false);
  const [clockUnsynced, setClockUnsynced] = useState(false);
  const { id, versionHash, wasmPreview: preview } = component;
  const running = active && visible;
  const playback = useRef(null);
  const [started, setStarted] = useState(running);
  const [restart, setRestart] = useState(0);
  const controls = resolveWasmControls(bindings, reservedEvents);

  useEffect(() => {
    const changed = () => setVisible(!document.hidden);
    document.addEventListener("visibilitychange", changed);
    return () => document.removeEventListener("visibilitychange", changed);
  }, []);

  useEffect(() => {
    if (!started) return undefined;
    const abort = new AbortController();
    const events = [];
    let session, animation, bank;
    let stopped = false, paused = !running, busy = false, ready = false, touchSent = false;
    let lastFrame = 0;

    const pause = () => {
      paused = true;
      cancelAnimationFrame(animation);
      events.length = 0;
      if (touchSent) events.push([TOUCH_CANCEL, 0, 0]);
      pointer.current = null;
      keys.current.clear();
      for (const voice of voices.current) voice.stop();
      voices.current.clear();
      playCue(audio.current, null, -1, speech);
      playCue(audio.current, null, -1, music);
    };
    const stop = () => {
      if (stopped) return;
      stopped = true;
      pause();
      playback.current = null;
      enqueue.current = null;
      abort.abort();
      if (session) invoke("close_wasm_preview", { id: session }).catch(() => {});
    };
    const fail = (reason) => {
      stop();
      const message = String(reason?.message || reason);
      setError(message);
      setPhase(message.includes("试玩已结束") ? "expired" : "error");
    };
    const seenTexts = new Set();
    const missing = new Set();
    const fallback = new Set();
    const faces = deviceFaces(fonts);
    setFallbackGlyphs("");
    setMissingGlyphs("");
    const send = async (message) => {
      busy = true;
      for (const [type] of message.events) {
        if (type === TOUCH_DOWN) touchSent = true;
        if (type === TOUCH_CANCEL || type === TOUCH_UP) touchSent = false;
      }
      try {
        const results = await invoke("tick_wasm_preview", { id: session, dt: message.dt,
          events: message.events, epoch: clockUnsynced ? 0 : Date.now(), offset: -new Date().getTimezoneOffset() });
        if (stopped || paused) return;
        let effect, background;
        for (const result of results) {
          if (result.cue !== undefined && result.cue !== -2) effect = result.cue;
          if (result.music !== undefined && result.music !== -2) background = result.music;
          for (const {value,px} of result.texts || []) {
            const key = px + "/" + value;
            if (seenTexts.has(key)) continue;
            if (seenTexts.size >= 256) seenTexts.clear();
            seenTexts.add(key);
            const oldSize = fallback.size;
            for (const ch of value) {
              if (fallback.size >= 16) break;
              const cp = ch.codePointAt(0);
              if (faces.font16.lookup[cp] && faces.ink(cp, px).em === 16) fallback.add(ch);
            }
            if (fallback.size !== oldSize) setFallbackGlyphs([...fallback].join(" "));
            const before = missing.size;
            for (const ch of missingDeviceGlyphs(value, true)) if (missing.size < 16) missing.add(ch);
            if (missing.size !== before) setMissingGlyphs([...missing].join(" "));
          }
          if (result.frame) drawFrame(canvas.current, result);
          playTones(audio.current, result.tones, voices.current);
          if (result.frame) setPhase("ready");
        }
        playCue(audio.current, bank, background, music, true);
        playCue(audio.current, bank, effect, speech);
      } catch (err) { if (!stopped) fail(err); }
      finally { busy = false; }
    };
    const tick = (now) => {
      if (stopped || paused) return;
      animation = requestAnimationFrame(tick);
      if (!ready || busy) return;
      if (lastFrame && now - lastFrame < 1000 / 30) return;
      const dt = lastFrame ? Math.min(80, Math.round(now - lastFrame)) : 0;
      lastFrame = now;
      send({ type: "tick", events: events.splice(0, 12), dt });
    };
    playback.current = { pause, resume() {
      if (stopped || !paused) return;
      paused = false;
      lastFrame = 0;
      if (ready) animation = requestAnimationFrame(tick);
    }};
    enqueue.current = (...args) => {
      if (!ready || stopped || paused) return false;
      const type = args[0];
      if (type === TOUCH_MOVE && events.at(-1)?.[0] === TOUCH_MOVE) events.pop();
      const reserve = type === TOUCH_MOVE ? 4 : type === TOUCH_UP || type === TOUCH_CANCEL ? 0 : 1;
      if (events.length >= 24 - reserve) return false;
      events.push(args);
      return true;
    };

    setPhase("loading");
    setError("");
    const start = async () => {
      try {
        const [bytes, bankBytes] = await Promise.all([
          moduleBytes(id, versionHash, preview, abort.signal),
          audioBytes(id, versionHash, preview, abort.signal),
        ]);
        if (bankBytes && crypto.subtle) {
          const hash = await crypto.subtle.digest("SHA-256", bankBytes);
          const hex = Array.from(new Uint8Array(hash), v => v.toString(16).padStart(2, "0")).join("");
          if (hex !== preview.audioSha256) throw new Error("WASM 语音 SHA-256 校验失败");
        }
        bank = bankBytes ? loadAudioBank(bankBytes) : null;
        if (bytes.length > MAX_WASM_BYTES) throw new Error("WASM 模块超过 192 KiB");
        if (crypto.subtle) {
          const hash = await crypto.subtle.digest("SHA-256", bytes);
          const hex = Array.from(new Uint8Array(hash), (v) => v.toString(16).padStart(2, "0")).join("");
          if (hex !== preview.sha256) throw new Error("WASM 模块 SHA-256 校验失败");
        }
        if (stopped) return;
        session = await invoke("open_wasm_preview", { bytes: Array.from(bytes),
          epoch: clockUnsynced ? 0 : Date.now(), offset: -new Date().getTimezoneOffset() });
        if (stopped) { invoke("close_wasm_preview", { id: session }).catch(() => {}); return; }
        ready = true;
        if (!paused) animation = requestAnimationFrame(tick);
      } catch (err) {
        if (!stopped) fail(err);
      }
    };
    start();
    return stop;
  }, [id, versionHash, preview.sha256, preview.audioSha256, started, restart, clockUnsynced]);

  useEffect(() => {
    if (running) {
      setStarted(true);
      playback.current?.resume();
    } else {
      playback.current?.pause();
      audio.current?.suspend().catch(() => {});
      setSound(false);
    }
  }, [running]);
  useEffect(() => () => { audio.current?.close().catch(() => {}); }, []);

  const toggleSound = async () => {
    try {
      const context = audio.current ??= new AudioContext();
      if (sound) {
        playCue(context, null, -1, speech);
        playCue(context, null, -1, music);
        await context.suspend();
      }
      else await context.resume();
      setSound(context.state === "running");
    } catch { setSound(false); }
  };
  const position = (event) => {
    const box = event.currentTarget.getBoundingClientRect();
    const width = 640, height = 480;
    return [
      Math.max(0, Math.min(width - 1, Math.floor((event.clientX - box.left) * width / box.width))),
      Math.max(0, Math.min(height - 1, Math.floor((event.clientY - box.top) * height / box.height))),
    ];
  };
  const touch = (type, event) => {
    if (!running || phase !== "ready") return;
    if (type === TOUCH_DOWN) {
      if (pointer.current !== null || event.button !== 0) return;
      if (!enqueue.current?.(type, ...position(event))) return;
      event.currentTarget.focus({ preventScroll: true });
      event.currentTarget.setPointerCapture(event.pointerId);
      pointer.current = event.pointerId;
      return;
    }
    if (pointer.current !== event.pointerId) return;
    if (type === TOUCH_UP || type === TOUCH_CANCEL) pointer.current = null;
    enqueue.current?.(type, ...position(event));
  };
  const keyboard = (event) => {
    const key = controls.find(control => control.code === event.code)?.key;
    if (!key || phase !== "ready" || !running || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    if (!event.repeat && !keys.current.has(event.code) && enqueue.current?.(KEY_DOWN, key, 0)) {
      keys.current.add(event.code);
    }
  };
  const canPlay = phase === "ready" && running;

  return (
    <section className="wasm-component-preview" data-wasm-preview={running ? phase : "paused"}>
      <div className="wasm-component-preview__screen">
        <canvas ref={canvas} width={640} height={480} tabIndex={0}
          aria-label={`${component.name} · WASM 试玩屏幕`}
          onPointerDown={(event) => touch(TOUCH_DOWN, event)}
          onPointerMove={(event) => touch(TOUCH_MOVE, event)}
          onPointerUp={(event) => touch(TOUCH_UP, event)}
          onPointerCancel={(event) => touch(TOUCH_CANCEL, event)}
          onLostPointerCapture={(event) => touch(TOUCH_CANCEL, event)}
          onKeyDown={keyboard}
          onKeyUp={(event) => { if (keys.current.delete(event.code)) event.preventDefault(); }}
          onBlur={() => keys.current.clear()} />
        {phase !== "ready" && component.coverDataUrl && <img src={component.coverDataUrl} alt="" />}
      </div>
      {fallbackGlyphs && <details><summary>文字清晰度</summary>这些字符使用 16 像素备用字形：{fallbackGlyphs}</details>}
      {missingGlyphs && <p role="status">设备字库缺少字符：{missingGlyphs}</p>}
      {running && phase === "expired" && <p role="status">长时间暂停，试玩已结束。
        <button type="button" className="btn-secondary" onClick={() => setRestart(n => n + 1)}>重新试玩</button>
      </p>}
      {running && phase === "error" && <p role="alert">试玩失败：{error}</p>}
      {running && phase === "loading" && <p role="status">正在启动组件…</p>}
      <div className="wasm-component-preview__controls" role="group" aria-label="试玩按键">
        {controls.map(({ event, keyLabel, key, label }) =>
          <button className="btn-secondary" key={event} type="button" disabled={!canPlay}
            title={label} aria-label={label}
            onClick={() => enqueue.current?.(KEY_DOWN, key, 0)}>{keyLabel}</button>
        )}
        <button className="btn-secondary" type="button" disabled={!canPlay} aria-pressed={sound}
          onClick={toggleSound}>{sound ? "关闭音效" : "开启音效"}</button>
        {preview.host && <label>
          <input type="checkbox" checked={clockUnsynced}
            onChange={(event) => setClockUnsynced(event.target.checked)} /> 模拟设备未校时
        </label>}
      </div>
      <p className="wasm-component-preview__hint">点击画面可触控，聚焦画面后可用上面标注的对应键。试玩进度独立于设备。</p>
    </section>
  );
}
