"""Capture only display fault markers and selected numeric serial diagnostics."""
import argparse
import json
import os
from datetime import datetime
from pathlib import Path
from time import monotonic
from uuid import uuid4

from preserving_ota import Link, matches_response

LOG_MARKERS = {
    b"can't fetch data from external memory fast enough, underrun happens": "dsiUnderrun",
    b"lcd refresh wait timed out": "lcdRefreshTimeout",
    b"guru meditation": "devicePanic",
    b"esp-rom:esp32p4": "romBoot",
}
RUNTIME_FIELDS = (
    "uptimeMs", "firmware", "buildId", "screenPage", "lcdDsiLanes",
    "lcdDsiLaneMbps", "lcdPixelClockMHz", "renderP95Us", "renderSubmittedFrames",
    "renderUnchangedFrames", "audioPlaybackActive", "nativePrefetch", "lcdScanout",
)
MEMORY_FIELDS = ("freeInternalBytes", "freePsramBytes", "largestInternalBlockBytes")


def select(payload, keys):
    return {key: payload[key] for key in keys if key in payload}


def classify(line):
    line = line.lower()
    return [label for marker, label in LOG_MARKERS.items() if marker in line]


def capture(link, output, board, seconds):
    def record(**entry):
        output.write(json.dumps({"at": datetime.now().astimezone().isoformat(timespec="milliseconds"),
                                 **entry}, ensure_ascii=False) + "\n")
        output.flush()
        if entry["kind"] in ("event", "lcdScanout"):
            print(json.dumps(entry, ensure_ascii=False), flush=True)

    stop = monotonic() + seconds
    next_poll = monotonic()
    pending = bytearray()
    request_id = None
    previous_scanout = None
    samples = 0
    dropping = False
    while monotonic() < stop:
        now = monotonic()
        if now >= next_poll:
            request_id = "lcd-watch-" + uuid4().hex
            link.send("diagnostics/query", {"requestId": request_id})
            next_poll = now + 3
        pending.extend(link.s.read(min(8192, max(link.s.in_waiting, 1))))
        while (end := pending.find(b"\n")) >= 0:
            line = bytes(pending[:end])
            del pending[:end + 1]
            if dropping:
                dropping = False
                continue
            # Ignore content from JSON topics, including Agent strings and PCM.
            if not line.lstrip().startswith(b"{"):
                for label in classify(line):
                    record(kind="event", event=label)
            if not request_id or request_id.encode() not in line:
                continue
            try:
                response = json.loads(line[line.index(b"{"):])
            except (ValueError, UnicodeDecodeError):
                continue
            if not matches_response(response, "diagnostics/query", {}, "diagnostics/status", request_id):
                continue
            p = response["payload"]
            if p.get("boardDeviceId") != board:
                raise RuntimeError("Serial diagnostics returned an unexpected board")
            request_id = None
            samples += 1
            runtime = p.get("runtime", {})
            scanout = select(runtime.get("lcdScanout", {}),
                             ("underruns", "tickHz", "lastTick", "lastPhase", "videoWorkerActive"))
            identity = (p.get("bootCount"), scanout.get("underruns"))
            if type(identity[1]) is int and identity[1] > 0 and identity != previous_scanout:
                record(kind="lcdScanout", bootCount=identity[0], **scanout)
            previous_scanout = identity
            record(kind="sample", runtime=select(runtime, RUNTIME_FIELDS),
                   memory=select(p.get("memory", {}), MEMORY_FIELDS),
                   **select(p, ("bootCount", "faultResetCount", "lastResetReason")))
        if len(pending) > 65536:
            pending.clear()
            dropping = True
    record(kind="finish", samples=samples)
    return samples


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", required=True)
    parser.add_argument("--board", required=True)
    parser.add_argument("--seconds", type=int, default=120)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    if not 10 <= args.seconds <= 1800:
        parser.error("--seconds must be between 10 and 1800")
    os.umask(0o077)
    with args.output.open("x", encoding="utf-8") as output:
        link = Link(args.port)
        try:
            samples = capture(link, output, args.board, args.seconds)
        finally:
            link.s.close()
    if not samples:
        raise SystemExit("No matching device diagnostics received")
    print(f"Captured {samples} diagnostic samples", flush=True)


if __name__ == "__main__":
    main()
