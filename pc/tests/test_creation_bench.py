"""Offline serial fixtures only. No device access or acceptance evidence."""
import importlib
import json
from pathlib import Path
import sys
from types import SimpleNamespace

import pytest


@pytest.fixture
def bench(monkeypatch):
    monkeypatch.syspath_prepend(str(Path(__file__).resolve().parents[2] / "firmware/tools"))
    module = importlib.import_module("creation_bench")
    monkeypatch.setattr(module.time, "sleep", lambda n: None)
    return module


class Replay:
    """Answer the real nonce-based parsers and inject unrelated messages."""
    def __init__(self, model="wifi6", revision=301, mutate=None):
        self.model, self.revision, self.mutate = model, revision, mutate
        self.index = self.proofs = 0
        self.lines = []

    def write(self, line):
        request = json.loads(line)
        command = request["topic"]
        nonce = request["payload"]["requestId"]
        assert request == {"topic": command, "payload": {"requestId": nonce}}
        shared = dict(boardDeviceId="p4-123456789abc", buildId="fixture-build",
                      title="excluded-text", requestId=nonce)
        if command == "debug/identity":
            self.proofs += 1
            response = command
            n = self.proofs
            msg = dict(**shared, engine="p4-evidence-identity-v1", hardwareBoardModel=self.model,
                       bootId="0123456789abcdef", appElfSha256="ab" * 32)
        else:
            assert command == "diagnostics/query"
            response = "diagnostics/status"
            n = self.index
            self.index += 1
            i = n % 5
            # First item is an anchor, last is a repeated snapshot.
            duration = [9000, 100, 100, 300, 300][i] + (600 if n >= 5 else 0)
            rt = dict(chipRevision=self.revision, firmware="sample-build", buildId="fixture-build",
                      uptimeMs=10000 + n * 1000, renderLastUs=duration,
                      renderSubmittedFrames=n // 5 * 6 + [0, 1, 1, 4, 4][i],
                      renderUnchangedFrames=n // 5 * 6 + [0, 0, 2, 4, 4][i],
                      touchDroppedEvents=n, inputDroppedEvents=2 * n)
            memory = dict(freeInternalBytes=9000 - n, largestInternalBlockBytes=4096 - n,
                          freeDmaBytes=1000, freePsramBytes=4000000, minimumFreeInternalBytes=300,
                          minimumFreePsramBytes=90000, largestDmaBlockBytes=888,
                          largestPsramBlockBytes=50000, unexpectedCounter=777777)
            msg = dict(**shared, ok=True, bootCount=1, faultResetCount=0,
                       runtime=rt, memory=memory, wasmFramesPublished=n * 2,
                       wasmFrameContinuations=n, wasmDroppedInputs=n // 2)
        if self.mutate:
            self.mutate(command, n, msg)
        self.lines.extend([b"invalid\n", b'{"topic":"hello","payload":{}}\n',
                           json.dumps(dict(topic=response, payload={"requestId": "stale"})).encode() + b"\n",
                           json.dumps(dict(topic=response, payload=msg)).encode() + b"\n"])

    def read_until(self, end, size):
        assert end == b"\n" and size == 65536
        if not self.lines:
            raise TimeoutError("no more offline responses")
        return self.lines.pop(0)


@pytest.mark.parametrize("model,revision,chip", [
    ("wifi6", 1, "v1"), ("wifi6", 300, "v3"), ("pico", 199, "v1"), ("pico", 399, "v3"),
])
def test_four_synthetic_profiles(bench, model, revision, chip):
    io = Replay(model, revision)
    progress = []
    result = bench.capture(io, model + "-" + chip, samples=5, progress=progress.append)
    assert result["complete"] and io.index == 10 and io.proofs == 3
    assert progress == ["baseline", "stress"]
    assert result["chipRevision"] == revision
    baseline = result["phases"]["baseline"]
    assert baseline["sampledRenderLastUs"] == {
        "p50": 100, "p95": 300, "p99": 300, "duplicateIntervals": 1, "observations": 3}
    assert baseline["elapsedMs"] == 4000
    assert baseline["counterDelta"] == {
        "renderSubmittedFrames": 4, "renderUnchangedFrames": 4,
        "touchDroppedEvents": 4, "inputDroppedEvents": 8,
        "wasmFramesPublished": 8, "wasmFrameContinuations": 4, "wasmDroppedInputs": 2}
    assert result["stressMinusBaselineUs"] == {"p50": 600, "p95": 600, "p99": 600}
    assert baseline["memoryBytes"]["largestInternalBlockBytes"] == {"min": 4092, "max": 4096}
    assert "touchToDisplayLatency" in result["unavailable"]
    encoded = json.dumps(result)
    for marker in ["p4-123456789abc", "fixture-build", "0123456789abcdef", "requestId",
                   "boardFingerprint", "excluded-text", "unexpectedCounter", "777777"]:
        assert marker not in encoded


@pytest.mark.parametrize("model,revision", [
    ("pico", 300), (None, 300), ("unknown", 300), ("wifi6", 199), ("wifi6", 200),
    ("wifi6", 400), ("wifi6", None), ("wifi6", True), ("wifi6", "301")])
def test_board_requires_real_evidence(bench, model, revision):
    with pytest.raises(ValueError):
        bench.capture(Replay(model, revision), "wifi6-v3", samples=5)


@pytest.mark.parametrize("change", [
    lambda m: m.update(bootCount=2),
    lambda m: m["runtime"].update(firmware="synthetic-pico"),
    lambda m: m.update(boardDeviceId="p4-23456789abcd"),
    lambda m: m["runtime"].update(buildId="other"),
    lambda m: m["runtime"].update(uptimeMs=500),
    lambda m: m["runtime"].update(renderUnchangedFrames=0),
    lambda m: m["runtime"].update(chipRevision=302),
    lambda m: m["runtime"].pop("touchDroppedEvents"),
    lambda m: m.update(wasmDroppedInputs=-1),
    lambda m: m.pop("wasmFrameContinuations"),
    lambda m: m["memory"].pop("largestPsramBlockBytes"),
    lambda m: m["memory"].update(freePsramBytes=3.1),
    lambda m: m["runtime"].update(lcdScanout={"underruns": 12}),
])
def test_mixed_or_partial_rejected(bench, change):
    def mutate(command, n, msg):
        if command == "diagnostics/query" and n == 5:
            change(msg)
    with pytest.raises(ValueError):
        bench.capture(Replay(mutate=mutate), "wifi6-v3", samples=5)


def test_reboot_after_last_observation(bench):
    def mutate(command, n, msg):
        if command == "debug/identity" and n == 3:
            msg.update(bootId="fedcba9876543210")
    with pytest.raises(ValueError):
        bench.capture(Replay(mutate=mutate), "wifi6-v3", samples=5)


@pytest.mark.parametrize("stalled", ["renderer", "wasm", "incomplete"])
def test_no_samples_no_measurement(bench, stalled):
    def mutate(command, n, msg):
        if command != "diagnostics/query":
            return
        if stalled == "renderer":
            msg["runtime"].update(renderSubmittedFrames=9, renderUnchangedFrames=12)
        elif stalled == "wasm":
            msg.update(wasmFramesPublished=0)
        elif n == 9:
            msg["memory"].pop("freeInternalBytes")
    with pytest.raises((ValueError, TimeoutError)):
        bench.capture(Replay(mutate=mutate), "wifi6-v3", samples=5)


def test_bounds_before_queries(bench):
    for kw in [{"samples": 2}, {"samples": 301}, {"interval": float("nan")},
               {"interval": 0}, {"settle": 121}, {"workload": "not-a-label"}]:
        with pytest.raises(ValueError):
            bench.capture(None, "wifi6-v1", **kw)
    with pytest.raises(ValueError):
        bench.capture(None, "")


def test_conflicting_hardware_and_diagnostics(bench):
    def mutate(command, n, msg):
        if command == "debug/identity":
            msg.update(chipRevision=399)
    with pytest.raises(ValueError):
        bench.capture(Replay(mutate=mutate), "wifi6-v3", samples=5)


def test_offline_cli_exclusive_and_no_partial_reports(bench, monkeypatch, tmp_path):
    class OfflinePort(Replay):
        def open(self):
            assert self.port == "/dev/cu.synthetic" and self.dtr and self.rts

        def __enter__(self):
            return self

        def __exit__(self, *args):
            pass

    io = OfflinePort()
    monkeypatch.setitem(sys.modules, "serial", SimpleNamespace(Serial=lambda **kwargs: io))
    monkeypatch.setattr(Path, "is_char_device", lambda path: str(path) == "/dev/cu.synthetic")
    ownership = SimpleNamespace(returncode=0, stdout=b"", stderr=b"")
    monkeypatch.setattr(bench.subprocess, "run", lambda *args, **kwargs: ownership)
    output = tmp_path / "offline.json"
    monkeypatch.setattr(sys, "argv", ["creation_bench.py", "/dev/cu.synthetic", "--samples", "5",
                                      "--output", str(output), "--board", "wifi6-v3"])
    with pytest.raises(SystemExit):
        bench.main()
    assert io.proofs == 0 and not output.exists()
    ownership.returncode = 1
    io.revision = 199
    with pytest.raises(SystemExit):
        bench.main()
    assert not output.exists()
    io = OfflinePort()
    bench.main()
    assert json.loads(output.read_text())["complete"] and io.proofs == 3
    with pytest.raises(SystemExit):
        bench.main()
    assert io.proofs == 3


def test_shared_ppa_totals_are_optional_and_separate_from_hardware_gain(bench):
    def add_ppa(command, n, msg):
        if command == "diagnostics/query":
            msg["runtime"]["renderLifetime"] = {"ppaCopy": dict(
                copies=13 + n, fallbacks=0, mismatches=int(n >= 9), private="excluded-data")}

    result = bench.capture(Replay(mutate=add_ppa), "wifi6-v3", samples=5)
    assert "APP + WASM" in result["sharedPpaScope"]
    assert "hardwareAccelerationGain" in result["unavailable"]
    assert "excluded-data" not in json.dumps(result)
    base, stress = [result["phases"][k]["counterDelta"] for k in ("baseline", "stress")]
    assert base["sharedPpaMismatches"] == 0 and stress["sharedPpaMismatches"] == 1
    assert base["sharedPpaCopies"] == stress["sharedPpaCopies"] == 4
    assert base["sharedPpaFallbacks"] == stress["sharedPpaFallbacks"] == 0
    legacy = bench.capture(Replay(), "wifi6-v3", samples=5)
    assert legacy["sharedPpaScope"] == "not reported"
    assert "sharedPpaCopies" not in legacy["phases"]["baseline"]["counterDelta"]


@pytest.mark.parametrize("issue", ["missing", "reset", "saturated"])
def test_invalid_shared_ppa_series(bench, issue):
    def mutate(command, n, msg):
        if command != "diagnostics/query" or (n == 5 and issue == "missing"):
            return
        copies = (0 if issue == "reset" else 2**32 - 1) if n == 5 else 13 + n
        msg["runtime"]["renderLifetime"] = {"ppaCopy": dict(copies=copies, fallbacks=0, mismatches=0)}
    with pytest.raises(ValueError):
        bench.capture(Replay(mutate=mutate), "wifi6-v3", samples=5)
