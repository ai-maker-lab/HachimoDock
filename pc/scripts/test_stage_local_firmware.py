"""Check local staging without downloading firmware, modifying a checkout or flashing a board."""
import hashlib
import importlib.util
import json
import struct
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('stage_release', HERE / 'stage-release-firmware.py')
stage = importlib.util.module_from_spec(spec)
with patch.object(sys, 'path', [str(HERE), *sys.path]):
    spec.loader.exec_module(stage)


class LocalImages(unittest.TestCase):
    commit = b'0123456789ab'
    version = '0.0.1-p4-r1'

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.build = Path(folder.name) / 'build'
        self.destination = self.build.parent / 'ota'
        self.images = []
        for profile, (_, board, low, high) in stage.PROFILES.items():
            env = 'wifi6_system_settings' if board == 'wifi6' else 'pico'
            output = self.build / f'esp32_p4_{env}_{profile.split("-")[1]}' / 'firmware.bin'
            output.parent.mkdir(parents=True)
            version = (self.version + '-' + board).encode()
            data = bytearray(320)
            data[0] = 0xe9
            struct.pack_into('<H', data, 12, 18)
            struct.pack_into('<HH', data, 15, low, high)
            data[32:36] = bytes.fromhex('3254cdab')
            data[48:48+len(version)] = version
            name = b'pet_manager_p4_runtime'
            data[80:80+len(name)] = name
            data += version + b'+' + self.commit + b'\0'
            output.write_bytes(data + hashlib.sha256(data).digest())
            self.images.append(output)

    def run_stage(self, status=b''):
        with patch.object(stage.subprocess, 'check_output', side_effect=[self.commit, status, self.commit, status]):
            stage.stage_local(self.build, self.version, self.destination)

    def test_complete_batch(self):
        self.run_stage()
        rows = json.loads((self.destination.parent / 'ota-manifest.json').read_bytes())
        self.assertEqual({r['file'] for r in rows}, {v[0] for v in stage.PROFILES.values()})
        for row in rows:
            image = (self.destination / row['file']).read_bytes()
            self.assertEqual(hashlib.sha256(image).hexdigest(), row['sha256'])

    def test_dirty_or_mismatched_revision(self):
        with self.assertRaises(ValueError):
            self.run_stage(b'M tracked')
        last = self.images[-1]
        body = last.read_bytes()[:-32].replace(self.commit, b'111111111111')
        last.write_bytes(body + hashlib.sha256(body).digest())
        with self.assertRaisesRegex(ValueError, 'clean checkout'):
            self.run_stage()
        self.assertFalse(self.destination.exists())

    def test_bad_batch_preserves_existing_images(self):
        self.run_stage()
        def snapshot():
            return {p.name: p.read_bytes() for p in self.destination.rglob('*') if p.is_file()}
        before = snapshot()
        for bad in [self.images[0].read_bytes(), self.images[-1].read_bytes()[:-1], b'']:
            self.images[-1].write_bytes(bad)
            with self.assertRaises(ValueError):
                self.run_stage()
            self.assertEqual(snapshot(), before)


if __name__ == '__main__':
    unittest.main()
