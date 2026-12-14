#!/usr/bin/env python3
"""Read-only two-phase P4 WASM sampling. Start the component before baseline,
then apply the chosen workload manually during the transition countdown.
Requires a dedicated serial port, pyserial and lsof on macOS or Linux.
Optional sharedPpa counters cover APP and WASM together. They cannot prove a speedup.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import time
import uuid

from runtime_memory_probe import SHARED_PPA, query


BOARDS = ("wifi6-v1", "wifi6-v3", "pico-v1", "pico-v3")
WORKLOADS = ("drag", "list", "chart", "motion", "mixed", "audio", "resume")
COUNTERS = ("renderSubmittedFrames", "renderUnchangedFrames",
            "inputDroppedEvents", "touchDroppedEvents")
WASM = ("wasmFramesPublished", "wasmFrameContinuations", "wasmDroppedInputs")
MEMORY = ("freeInternalBytes", "minimumFreeInternalBytes", "largestInternalBlockBytes",
          "freePsramBytes", "freeDmaBytes", "largestPsramBlockBytes", "largestDmaBlockBytes",
          "minimumFreePsramBytes")


class CaptureError(ValueError):
    """Only local diagnostic labels may appear in these messages."""


def number(data, field):
    value = data.get(field)
    if type(value) is not int or not 0 <= value < 2**53:
        raise CaptureError("missing or invalid " + field)
    return value


def identity(port, board):
    # Firmware image names and hello.boardModel identify the *build*, not the PCB.
    nonce = "creation-" + uuid.uuid4().hex
    msg = {"topic": "debug/identity", "payload": {"requestId": nonce}}
    port.write(("\n" + json.dumps(msg) + "\n").encode())
    end = time.monotonic() + 5
    while time.monotonic() < end:
        line = port.read_until(b"\n", 65536)
        if not line.endswith(b"\n"):
            continue
        try:
            response = json.loads(line[line.index(b"{"):])
            payload = response.get("payload", {})
            if response.get("topic") != "debug/identity" or payload.get("requestId") != nonce:
                continue
        except (ValueError, TypeError, AttributeError):
            continue
        if (payload.get("engine") != "p4-evidence-identity-v1" or
                payload.get("hardwareBoardModel") != board.split("-")[0]):
            raise CaptureError("unknown hardware or board mismatch")
        for key, pattern in (("boardDeviceId", r"p4-[0-9a-f]{12}"), ("bootId", r"[0-9a-f]{16}"),
                             ("buildId", r"[A-Za-z0-9_.+-]{1,95}"), ("appElfSha256", r"[0-9a-f]{64}")):
            if not isinstance(payload.get(key), str) or not re.fullmatch(pattern, payload[key]):
                raise CaptureError("invalid identity metadata")
        revision = number(payload, "chipRevision") if "chipRevision" in payload else None
        fingerprint = hashlib.sha256(payload["boardDeviceId"].encode()).hexdigest()[:16]
        return fingerprint, payload["bootId"], payload["buildId"], payload["appElfSha256"], revision
    raise TimeoutError("no correlated physical board identity")


def extract(sample, board, proof):
    rt = sample["runtime"]
    if sample["boardFingerprint"] != proof[0] or rt.get("buildId") != proof[2]:
        raise CaptureError("device or build changed")
    revision = number(rt, "chipRevision")
    if proof[4] is not None and proof[4] != revision:
        raise CaptureError("chip revision conflicts with physical board identity")
    if not (1 <= revision <= 199 if board.endswith("-v1") else 300 <= revision <= 399):
        raise CaptureError("unknown or mismatched chip revision")
    firmware = rt.get("firmware")
    if not isinstance(firmware, str) or not 1 <= len(firmware) <= 95:
        raise CaptureError("missing firmware identity")
    suffix = firmware.rsplit("-", 1)[-1]
    if suffix in ("wifi6", "pico") and suffix != board.split("-")[0]:
        raise CaptureError("firmware target conflicts with reported hardware")
    session = (revision, number(sample, "bootCount"), number(sample, "faultResetCount"), firmware)
    extra = sample.get("renderCounters", {})
    counters = {k: number(rt, k) for k in COUNTERS}
    counters.update({k: number(extra, k) for k in WASM})
    if any(k in extra for k in SHARED_PPA.values()):
        for key in SHARED_PPA.values():
            value = number(extra, key)
            if value >= 0xffffffff:
                raise CaptureError("saturated shared PPA counter")
            counters[key] = value
    if "lcdScanoutUnderruns" in extra:
        counters["lcdScanoutUnderruns"] = number(extra, "lcdScanoutUnderruns")
    data = {"uptimeMs": number(rt, "uptimeMs"), "renderLastUs": number(rt, "renderLastUs"),
            "counters": counters, "memory": {k: number(sample["memory"], k) for k in MEMORY}}
    return session, data


def summarize(samples):
    # First snapshot anchors counters. A new (submitted, unchanged) pair identifies
    # a new render observation, even if successive durations happen to be equal.
    durations = []
    for prev, cur in zip(samples, samples[1:]):
        if any(cur["counters"][k] != prev["counters"][k] for k in COUNTERS[:2]):
            durations.append(cur["renderLastUs"])
    durations.sort()
    first, last = samples[0], samples[-1]
    delta = {k: last["counters"][k] - v for k, v in first["counters"].items()}
    if len(durations) < 2 or not delta["wasmFramesPublished"]:
        raise CaptureError("insufficient distinct render or WASM progress")
    # Nearest-rank percentiles, not a histogram of all frames.
    timing = {f"p{p}": durations[(len(durations) * p + 99) // 100 - 1] for p in (50, 95, 99)}
    timing.update(observations=len(durations), duplicateIntervals=len(samples) - 1 - len(durations))
    bounds = {}
    for key in MEMORY:
        values = [s["memory"][key] for s in samples]
        bounds[key] = {"min": min(values), "max": max(values)}
    return {"sampledRenderLastUs": timing, "elapsedMs": last["uptimeMs"] - first["uptimeMs"],
            "counterDelta": delta, "memoryBytes": bounds, "samples": samples}


def capture(port, board, *, samples=31, interval=1, settle=10, workload="mixed", progress=None):
    if (board not in BOARDS or workload not in WORKLOADS or type(samples) is not int
            or not 3 <= samples <= 300 or not 1 <= interval <= 10 or not 1 <= settle <= 120):
        raise CaptureError("invalid board, workload, sample count or interval")
    proof = identity(port, board)
    session = previous = None
    phases = {}
    for phase in ("baseline", "stress"):
        if progress:
            progress(phase)
        if phase == "stress":
            time.sleep(settle)
        rows = []
        for i in range(samples):
            if i:
                time.sleep(interval)
            current, row = extract(query(port), board, proof)
            if previous is not None:
                if current != session or row["uptimeMs"] <= previous["uptimeMs"]:
                    raise CaptureError("boot, revision, build or clock discontinuity")
                before, after = previous["counters"], row["counters"]
                if before.keys() != after.keys() or any(after[k] < before[k] for k in before):
                    raise CaptureError("counter reset, wrap or missing counter")
            previous, session = row, current
            rows.append(row)
        if identity(port, board) != proof:
            raise CaptureError("physical device, boot or build changed")
        phases[phase] = summarize(rows)
    slow = phases["stress"]["sampledRenderLastUs"]
    reference = phases["baseline"]["sampledRenderLastUs"]

    return {
        "schema": "p4-creation-bench-v1", "complete": True, "board": board,
        "chipRevision": session[0], "appElfSha256": proof[3], "operatorWorkload": workload,
        "intervalSeconds": interval, "settleSeconds": settle, "samplesPerPhase": samples,
        "scope": "sampled global renderer, not all frames or attribution to one component",
        "sharedPpaScope": (
            "APP + WASM. Copies include repaired mismatches. Fallbacks count driver errors only."
            if "sharedPpaCopies" in previous["counters"] else "not reported"),
        "unavailable": ["touchToDisplayLatency", "droppedDisplayFrames", "hardwareAccelerationGain"],
        "memoryScope": "sampled free bytes, minimumFree fields are low-water marks since boot",
        "stressMinusBaselineUs": {k: slow[k] - reference[k] for k in ("p50", "p95", "p99")},
        "phases": phases,
    }


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("port", type=Path)
    cli.add_argument("--board", required=True, choices=BOARDS)
    cli.add_argument("--output", required=True, type=Path)
    cli.add_argument("--samples", type=int, default=31, help="3..300 per phase, first sample anchors counters")
    cli.add_argument("--interval", type=float, default=1, help="1..10 seconds between samples")
    cli.add_argument("--settle", type=int, default=10, help="1..120 seconds to begin manual stress")
    cli.add_argument("--workload", choices=WORKLOADS, default="mixed")
    opts = cli.parse_args()
    if not 3 <= opts.samples <= 300 or not 1 <= opts.interval <= 10 or not 1 <= opts.settle <= 120:
        cli.error("invalid sample count or interval")
    if opts.output.exists() or opts.output.is_symlink() or not opts.output.parent.is_dir():
        cli.error("choose a new report file in an existing directory")
    if not re.fullmatch(r"/dev/(cu\.[\w.-]+|tty(?:ACM|USB)\d+)", str(opts.port)) or not opts.port.is_char_device():
        cli.error("provide an explicit local serial device")

    def progress(phase):
        print("Baseline sampling started" if phase == "baseline" else
              f"Start {opts.workload} now, stress sampling begins in {opts.settle} seconds",
              flush=True, file=sys.stderr)

    try:
        import serial
        occupied = subprocess.run(["lsof", "-nP", str(opts.port)], capture_output=True, timeout=8)
        if occupied.returncode != 1 or occupied.stderr or occupied.stdout:
            cli.error("serial port busy or ownership check unavailable")
        port = serial.Serial(port=None, baudrate=4_000_000, timeout=.2, write_timeout=2, exclusive=True)
        port.port = str(opts.port)
        port.dtr = port.rts = True  # same steady line state as runtime_memory_probe, no reset pulse
        port.open()
        with port:
            report = capture(port, opts.board, samples=opts.samples, interval=opts.interval,
                             settle=opts.settle, workload=opts.workload, progress=progress)
        with opts.output.open("x", encoding="utf8") as out:
            json.dump(report, out, indent=2, allow_nan=False)
            out.write("\n")
        print("Shared PPA counters: " + report["sharedPpaScope"], file=sys.stderr)
        print(json.dumps(report["stressMinusBaselineUs"]))
    except CaptureError as exc:
        cli.error(str(exc))
    except (Exception, KeyboardInterrupt) as exc:
        # Serial errors and incoming records can carry identifiers and addresses.
        cli.error("capture failed or incomplete: " + type(exc).__name__)


if __name__ == "__main__":
    main()
