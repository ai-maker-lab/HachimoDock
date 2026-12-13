"""Publish already verified OTA inputs as a single digest-pinned desktop batch."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import shutil
import tempfile

RECEIPT = "esp32-p4-manifest.json"
FILES = {"firmware.bin", "firmware-v3.bin", "firmware-pico-v1.bin", "firmware-pico-v3.bin"}


@contextmanager
def writer_lock(path):
    # The OS releases the lock on process death. Never remove a lock file while
    # another writer may be waiting on the same inode.
    with path.open("a+b") as lock:
        if os.name == "nt":
            import msvcrt
            if lock.tell() == 0:
                lock.write(b"\0")
                lock.flush()
            lock.seek(0)
            msvcrt.locking(lock.fileno(), msvcrt.LK_LOCK, 1)
        else:
            import fcntl
            fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def publish_batch(destination, inputs, records):
    if len(records) != len(FILES) or {r["file"] for r in records} != FILES or set(inputs) != FILES:
        raise ValueError("Expected exactly four desktop OTA inputs")
    destination.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent, prefix=".staging-") as directory:
        stage = Path(directory)
        manifest = []
        for row in records:
            name = row["file"]
            shutil.copyfile(inputs[name], stage / name)
            data = (stage / name).read_bytes()
            if len(data) != row["bytes"] or hashlib.sha256(data).hexdigest() != row["sha256"]:
                raise ValueError("OTA input changed during staging: " + name)
            manifest.append({key: row[key] for key in ("file", "version", "sha256", "bytes")})
        (stage / RECEIPT).write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf8")
        with writer_lock(destination.with_name("." + destination.name + "-stage.lock")):
            for row in manifest:
                (stage / row["file"]).replace(destination / row["file"])
            # Readers verify the receipt against all four bytestrings. A stopped
            # writer can never authenticate a mixture, and retry repairs the batch.
            (stage / RECEIPT).replace(destination.with_name(destination.name + "-manifest.json"))
