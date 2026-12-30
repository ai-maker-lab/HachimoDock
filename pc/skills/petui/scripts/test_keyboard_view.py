import copy
import struct
import unittest

from keyboard_view import WASM_HEADER, append_keyboard_view, encode, encode_runs, keyboard_view, validate


class ProtectedPresentation(unittest.TestCase):
    def setUp(self):
        self.layout = {
            "durationMs": 180,
            "keys": [{"usage": 44, "x": 240, "y": 420, "w": 200, "h": 25, "color": 65353,
                      "label": "SPACE", "sprite": {"index": 1, "x": 315, "y": 390}}],
            "audio": {"slot": 5, "banks": [{"firstSample": 5, "variants": 3}, None]},
        }
        self.sprites = [(2, 2, encode_runs([None, 0, 0, 65535]))]
        self.body = encode(self.layout, sprites=self.sprites)

    def test_body_layout_matches_firmware(self):
        self.assertEqual(self.body[:4], bytes((3, 1, 180, 0)))
        self.assertEqual(struct.unpack("<BBBBBBHH4B", self.body[24:38]),
                         (1, 5, 2, 0, 1, 0, 315, 390, 5, 3, 255, 0))
        module = append_keyboard_view(WASM_HEADER, self.layout, sprites=self.sprites)
        self.assertEqual(keyboard_view(module), self.body)
        self.assertEqual(validate(self.body, sample_count=8), 3)
        with self.assertRaises(ValueError):
            validate(self.body, sample_count=7)
        with self.assertRaises(ValueError):
            append_keyboard_view(module, self.layout, sprites=self.sprites)

    def test_layout_bounds_and_labels(self):
        for changes in ({"usage": 3}, {"x": 639}, {"label": "超界"}, {"label": "tab\t"}, {"w": 3}):
            layout = copy.deepcopy(self.layout)
            layout["keys"][0].update(changes)
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                encode(layout, sprites=self.sprites)
        layout = copy.deepcopy(self.layout)
        layout["keys"] *= 2
        with self.assertRaises(ValueError):
            encode(layout, sprites=self.sprites)

    def test_invalid_effect_data(self):
        for offset, value in ((25, 8), (27, 1), (28, 2), (29, 1), (32, 255),
                              (35, 5), (38, 65), (42, 0), (43, 2)):
            corrupt = bytearray(self.body)
            corrupt[offset] = value
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                validate(corrupt, sample_count=20)
        for malformed in (self.body[:-1], self.body + b"\x00"):
            with self.assertRaises(ValueError):
                validate(malformed)

    def test_legacy_display_profile_retained(self):
        key = self.layout["keys"][0].copy()
        del key["sprite"]
        module = append_keyboard_view(WASM_HEADER, {"durationMs": 180, "keys": [key]})
        self.assertEqual(validate(keyboard_view(module)), 2)


class ProtectedMotionLayers(unittest.TestCase):
    def setUp(self):
        pixels = bytes((1, 0x34, 0x12, 8, 2, 2, 1, 2, 0, 2, 2, 2, 2))
        data = bytes((1, 0, 0x41, 0, 0x0B, len(pixels))) + pixels
        self.module = WASM_HEADER + bytes((11, len(data))) + data
        self.asset = {"wasmDataOffset": 16, "byteLength": len(pixels), "width": 3, "height": 3}
        self.layout = {
            "durationMs": 180,
            "sprites": [self.asset],
            "keys": [{"usage": 44, "x": 60, "y": 70, "w": 3, "h": 3, "highlightSprite": 1,
                      "sprite": {"index": 1, "lane": 1, "x": 60, "y": 70}}],
            "motionLayers": [{"homeSprite": 1, "attackMs": 40, "holdMs": 60, "releaseMs": 90,
                              "homeX": 40, "homeY": 45, "anchorX": 40, "anchorY": 20}],
        }

    def test_references_original_wasm_data_across_pack_and_verify(self):
        output = append_keyboard_view(self.module, self.layout)
        encoded = keyboard_view(output)
        self.assertEqual(validate(encoded, module=output), 4)
        self.assertEqual(struct.unpack_from("<H", encoded, 14)[0], 1)  # sprite, no fill color
        self.assertEqual(struct.unpack_from("<BBHH", encoded, 28), (1, 1, 60, 70))
        self.assertEqual(
            struct.unpack_from("<BBHIH6B4H", encoded, 34),
            (3, 3, 0, 16, 13, 1, 0, 40, 60, 90, 0, 40, 45, 40, 20),
        )
        with self.assertRaises(ValueError):
            validate(encoded)

    def test_invalid_source_bounds_lane_and_geometry_are_rejected(self):
        for target, name, value in (
            (("sprites", 0), "wasmDataOffset", 7),
            (("sprites", 0), "byteLength", 14),
            (("keys", 0), "highlightSprite", 0),
            (("keys", 0), "w", 4),
            (("keys", 0, "sprite"), "lane", 0),
            (("motionLayers", 0), "attackMs", 19),
            (("motionLayers", 0), "homeX", 639),
            (("motionLayers", 0), "brushSpacing", 6),
        ):
            layout = copy.deepcopy(self.layout)
            record = layout
            for element in target:
                record = record[element]
            record[name] = value
            with self.subTest(target=target, name=name), self.assertRaises(ValueError):
                append_keyboard_view(self.module, layout)


if __name__ == "__main__":
    unittest.main()
