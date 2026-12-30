"""
[Input] PetUI validator/simulator sources plus bounded game/tool fixtures and PNG assets.
[Output] Regression coverage for structural validation, sprite contracts, playable games,
and observable interaction across scene-based tools.
[Pos] Host-side PetUI generation gate tests for the ESP32-P4 runtime.
[Sync] If this file changes, update firmware/.folder.md and skills/.folder.md.
"""

from __future__ import annotations

import copy
import importlib.util
import json
import shutil
import struct
import sys
import tempfile
import unittest
import zlib
from pathlib import Path


WORKSPACE_ROOT = Path(__file__).resolve().parents[2]
VALIDATOR_PATH = (
    WORKSPACE_ROOT / "pc" / "skills" / "petui" / "scripts" / "validate_generated_widget.py"
)
SPEC = importlib.util.spec_from_file_location("petui_validator", VALIDATOR_PATH)
assert SPEC and SPEC.loader
VALIDATOR = importlib.util.module_from_spec(SPEC)
sys.dont_write_bytecode = True
SPEC.loader.exec_module(VALIDATOR)

SMOKE_PATH = (
    WORKSPACE_ROOT / "pc" / "skills" / "petui" / "scripts" / "smoke_test_widget_game.py"
)
sys.path.insert(0, str(SMOKE_PATH.parent))
from smoke_test_widget_game import run_smoke_test  # noqa: E402


def rgba_png(width: int, height: int) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + kind
            + data
            + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
        )

    rows = b"".join(b"\0" + bytes((255, 128, 32, 255)) * width for _ in range(height))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(rows))
        + chunk(b"IEND", b"")
    )


def shooter_fixture() -> dict[str, object]:
    dashboard = {
        "title": "校验战机",
        "headline": "按SW1开始",
        "visualStyle": "clean",
        "visualPalette": "ocean",
        "visualLayout": "arcade",
        "visualSprite": "bolt",
    }
    return {
        "component.json": {
            "id": "validator-shooter",
            "name": "校验战机",
            "kind": "game",
            "version": "1.0.0",
            "description": "左右移动战机射击敌机并避免撞机。",
        },
        "negative-screen.json": {"dashboard": dashboard},
        "buttons.json": [
            {
                "action": "play.start",
                "control": "SW1",
                "event": "button.sw1.short_press",
                "label": "开始或重开",
            },
            {
                "action": "play.left",
                "control": "前方摇杆",
                "event": "knob.rotate_ccw",
                "label": "左移",
            },
            {
                "action": "play.right",
                "control": "前方摇杆",
                "event": "knob.rotate_cw",
                "label": "右移",
            },
        ],
        "runtime/widget.json": {
            "schema_version": 1,
            "engine": "p4-bounded-runtime-v3",
            "vars": {"score": {"type": "int", "init": 0}},
            "states": ["ready", "playing", "result"],
            "initial_state": "ready",
            "transitions": [
                {
                    "from": "*",
                    "on": "play.start",
                    "to": "playing",
                    "set": {"score": 0},
                },
                {"from": "playing", "on": "play.left"},
                {"from": "playing", "on": "play.right"},
            ],
            "tick": [],
            "scene": {
                "tick_ms": 140,
                "active_state": "playing",
                "result_state": "result",
                "score_var": "score",
                "grid": {"width": 8, "height": 8},
                "entities": [
                    {
                        "id": "player",
                        "x": 3,
                        "y": 6,
                        "width": 2,
                        "height": 2,
                        "tone": 4,
                        "shape": "player-ship",
                        "bounds": "clamp",
                    },
                    {
                        "id": "bullet",
                        "x": 4,
                        "y": 5,
                        "tone": 3,
                        "shape": "bullet",
                        "vy": -1,
                        "bounds": "hide",
                    },
                    {
                        "id": "enemy",
                        "x": 3,
                        "y": 0,
                        "tone": 2,
                        "shape": "enemy-ship",
                        "vy": 1,
                        "bounds": "hide",
                    },
                ],
                "rules": [
                    {"on": "play.start", "do": [{"op": "restart"}]},
                    {
                        "on": "play.left",
                        "do": [{"op": "move", "entity": "player", "dx": -1, "dy": 0}],
                    },
                    {
                        "on": "play.right",
                        "do": [{"op": "move", "entity": "player", "dx": 1, "dy": 0}],
                    },
                    {
                        "on": "edge",
                        "entity": "bullet",
                        "edge": "top",
                        "do": [
                            {
                                "op": "place",
                                "entity": "bullet",
                                "source": "player",
                                "dx": 1,
                                "dy": -1,
                            }
                        ],
                    },
                    {
                        "on": "edge",
                        "entity": "enemy",
                        "edge": "bottom",
                        "do": [
                            {"op": "score", "add": -1},
                            {"op": "place", "entity": "enemy", "x": [0, 7], "y": 0},
                        ],
                    },
                    {
                        "on": "collision",
                        "entity": "bullet",
                        "with": "enemy",
                        "do": [
                            {"op": "score", "add": 1},
                            {"op": "place", "entity": "enemy", "x": [0, 7], "y": 0},
                        ],
                    },
                    {
                        "on": "collision",
                        "entity": "player",
                        "with": "enemy",
                        "do": [{"op": "stop"}],
                    },
                ],
            },
            "dashboard": dashboard,
        },
        "share.json": {"title": "校验战机"},
    }


def write_fixture(root: Path, values: dict[str, object]) -> None:
    (root / "assets").mkdir()
    (root / "runtime").mkdir()
    for relative, value in values.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(value, bytes):
            path.write_bytes(value)
        else:
            path.write_text(json.dumps(value, ensure_ascii=False), encoding="utf-8")


class ClaimedMechanicsTests(unittest.TestCase):
    def setUp(self) -> None:
        self.values = shooter_fixture()

    def validate_values(self, values: dict[str, object]) -> list[str]:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            write_fixture(root, values)
            return VALIDATOR.validate_widget(root)

    def quality_warnings(self, values):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            write_fixture(root, values)
            warnings = []
            self.assertEqual(VALIDATOR.validate_widget(root, publication_warnings=warnings), [])
            return warnings

    def test_shooter_fixture_has_real_mechanics(self) -> None:
        self.assertEqual(self.validate_values(self.values), [])

    def test_four_direction_joystick_events_are_supported(self) -> None:
        values = copy.deepcopy(self.values)
        buttons = values["buttons.json"]
        assert isinstance(buttons, list)
        buttons.extend(
            [
                {
                    "action": "play.up",
                    "control": "前方摇杆",
                    "event": "joystick.up",
                    "label": "上移",
                },
                {
                    "action": "play.down",
                    "control": "前方摇杆",
                    "event": "joystick.down",
                    "label": "下移",
                },
            ]
        )
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        transitions = runtime["transitions"]
        assert isinstance(transitions, list)
        transitions.extend(
            [
                {"from": "playing", "on": "play.up"},
                {"from": "playing", "on": "play.down"},
            ]
        )
        scene = runtime["scene"]
        assert isinstance(scene, dict)
        rules = scene["rules"]
        assert isinstance(rules, list)
        rules.extend(
            [
                {
                    "on": "play.up",
                    "do": [{"op": "move", "entity": "player", "dx": 0, "dy": -1}],
                },
                {
                    "on": "play.down",
                    "do": [{"op": "move", "entity": "player", "dx": 0, "dy": 1}],
                },
            ]
        )
        self.assertEqual(self.validate_values(values), [])

    def test_default_global_sw3_exit_is_reserved_from_components(self) -> None:
        values = copy.deepcopy(self.values)
        buttons = values["buttons.json"]
        assert isinstance(buttons, list)
        buttons[0]["control"] = "SW3"
        buttons[0]["event"] = "button.sw3.short_press"
        errors = self.validate_values(values)
        self.assertTrue(any("默认全局退出键" in error for error in errors), errors)

    def test_component_system_navigation_action_is_rejected(self) -> None:
        values = copy.deepcopy(self.values)
        buttons = values["buttons.json"]
        assert isinstance(buttons, list)
        buttons[0]["action"] = "page_main"
        errors = self.validate_values(values)
        self.assertTrue(any("不得定义系统导航" in error for error in errors), errors)

    def test_text_only_shooter_warns(self) -> None:
        values = copy.deepcopy(self.values)
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        runtime.pop("scene")
        warnings = self.quality_warnings(values)
        self.assertTrue(
            any("必须声明真实 scene" in error for error in warnings), warnings
        )

    def test_shooter_without_projectile_collision_warns(self) -> None:
        values = copy.deepcopy(self.values)
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        scene = runtime["scene"]
        assert isinstance(scene, dict)
        rules = scene["rules"]
        assert isinstance(rules, list)
        scene["rules"] = [
            rule
            for rule in rules
            if not (
                isinstance(rule, dict)
                and rule.get("on") == "collision"
                and rule.get("entity") == "bullet"
            )
        ]
        warnings = self.quality_warnings(values)
        self.assertTrue(
            any("子弹与敌人的 collision" in error for error in warnings), warnings
        )

    def test_unsupported_var_field_is_rejected_before_publish(self) -> None:
        values = copy.deepcopy(self.values)
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        variables = runtime["vars"]
        assert isinstance(variables, dict)
        score = variables["score"]
        assert isinstance(score, dict)
        score["min"] = 0
        errors = self.validate_values(values)
        self.assertTrue(
            any("runtime/widget.json.vars.score" in error and "min" in error for error in errors),
            errors,
        )

    def test_unknown_scene_shape_is_rejected_before_publish(self) -> None:
        values = copy.deepcopy(self.values)
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        scene = runtime["scene"]
        assert isinstance(scene, dict)
        entities = scene["entities"]
        assert isinstance(entities, list)
        entities[0]["shape"] = "copied-game-sprite"
        errors = self.validate_values(values)
        self.assertTrue(any("shape" in error for error in errors), errors)

    def test_v4_sprite_sheet_is_validated_with_exact_dimensions(self) -> None:
        values = copy.deepcopy(self.values)
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        runtime["engine"] = "p4-bounded-runtime-v4"
        scene = runtime["scene"]
        assert isinstance(scene, dict)
        scene["sprites"] = [
            {
                "id": "hero",
                "asset": "assets/hero.png",
                "frame_width": 8,
                "frame_height": 8,
                "frames": 2,
                "fps": 8,
            }
        ]
        entities = scene["entities"]
        assert isinstance(entities, list)
        entities[0]["sprite"] = "hero"
        values["assets/hero.png"] = rgba_png(16, 8)
        self.assertEqual(self.validate_values(values), [])

        values["assets/hero.png"] = rgba_png(8, 8)
        errors = self.validate_values(values)
        self.assertTrue(any("PNG 尺寸应为 16x8" in error for error in errors), errors)

    def test_v4_sprite_sheet_requires_the_referenced_png_file(self) -> None:
        values = copy.deepcopy(self.values)
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        runtime["engine"] = "p4-bounded-runtime-v4"
        scene = runtime["scene"]
        assert isinstance(scene, dict)
        scene["sprites"] = [
            {
                "id": "hero",
                "asset": "assets/hero.png",
                "frame_width": 8,
                "frame_height": 8,
                "frames": 2,
                "fps": 8,
            }
        ]
        errors = self.validate_values(values)
        self.assertTrue(any("不是有效 PNG 或不存在" in error for error in errors), errors)

    def test_unreferenced_png_candidate_warns(self) -> None:
        values = copy.deepcopy(self.values)
        values["assets/unused.png"] = rgba_png(8, 8)
        warnings = self.quality_warnings(values)
        self.assertTrue(any("PNG 素材未被" in error for error in warnings), warnings)

    def test_assets_reject_non_png_generation_artifacts(self) -> None:
        values = copy.deepcopy(self.values)
        values["assets/hero.webp"] = b"not a png"
        errors = self.validate_values(values)
        self.assertTrue(any("assets/ 只允许" in error for error in errors), errors)


class LiveDataTests(unittest.TestCase):
    def fixture(self):
        dashboard = {"title": "实时列表", "headline": "等待数据", "visualStyle": "clean", "visualPalette": "ocean", "visualLayout": "tool", "visualSprite": "gauge"}
        return {
            "component.json": {"id": "test-live-data", "name": "实时列表", "kind": "tool", "version": "1.0.0", "description": "展示 PC 数据并翻页。"},
            "negative-screen.json": {"dashboard": dashboard},
            "share.json": {"title": "实时列表"},
            "buttons.json": [
                {"action": "previous", "control": "前方摇杆", "event": "knob.rotate_ccw", "label": "上一页"},
                {"action": "next", "control": "前方摇杆", "event": "knob.rotate_cw", "label": "下一页"},
                {"action": "home", "control": "SW1", "event": "button.sw1.short_press", "label": "首页"}],
            "runtime/widget.json": {"schema_version": 1, "engine": "p4-bounded-runtime-v4", "vars": {"page": {"type": "int", "init": 0}},
                "states": ["view"], "initial_state": "view", "data": {"source": "stocks.watchlist", "page_var": "page"},
                "transitions": [{"on": "previous", "from": "*", "inc": {"page": -1}}, {"on": "next", "from": "*", "inc": {"page": 1}}, {"on": "home", "from": "*", "set": {"page": 0}}],
                "tick": [], "dashboard": dashboard}}

    def run_values(self, values, capabilities=None, **options):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            write_fixture(root, values)
            return run_smoke_test(root, capabilities, **options)

    def test_live_list_covers_all_row_counts_and_real_controls(self):
        result = self.run_values(self.fixture())
        self.assertTrue(result["ok"], result)
        self.assertEqual(result["mode"], "data-list")
        self.assertEqual([s["rows"] for s in result["scenarios"]], [0, 1, 6, 11, 16, 20])
        self.assertEqual(result["visibleActions"], ["home", "next", "previous"])
        self.assertFalse(result["networkVerified"])

    def test_wifi_feed_map_requires_device_capability_and_public_https(self):
        values = self.fixture()
        data = values["runtime/widget.json"]["data"]
        mapping = {"rows": "data.items", "id": "record.id", "label": "Name", "tone": "signal"}
        data.update(source="wifi.feed", url="https://feeds.example.org/today.json", response_map=mapping)
        caps = VALIDATOR.load_capabilities(None)
        caps.pop("widgetWifiFeedMap", None)
        caps["widgetWifiFeed"] = "p4-wifi-feed-v1"
        result = self.run_values(values, caps)
        self.assertTrue(any("p4-wifi-feed-map-v1" in e for e in result["errors"]), result)
        caps["widgetWifiFeedMap"] = "p4-wifi-feed-map-v1"
        result = self.run_values(values, caps)
        self.assertTrue(result["ok"], result)
        for invalid in (None, {}, dict(mapping, rows="data..items"),
                        dict(mapping, id="a.b.c.d.e"), dict(mapping, label="x" * 64),
                        dict(mapping, value="item[0]"), dict(mapping, ttlMs="ttl")):
            data["response_map"] = invalid
            result = self.run_values(values, caps)
            self.assertTrue(any("data.response_map" in e for e in result["errors"]), result)
        data["response_map"] = mapping
        data["url"] = "https://127.0.0.1/today.json"
        self.assertFalse(self.run_values(values, caps)["ok"])
        data.pop("url")
        data["source"] = "stocks.watchlist"
        result = self.run_values(values, caps)
        self.assertTrue(any("data.response_map" in e for e in result["errors"]), result)

    def test_wifi_feed_http_options_require_capability(self):
        values = self.fixture()
        data = values["runtime/widget.json"]["data"]
        data.update(source="wifi.feed", url="https://feeds.example.org/today.json",
                    http={"accept": "application/geo+json", "revalidate": True, "cache": "last-good"})
        caps = VALIDATOR.load_capabilities(None)
        caps.pop("widgetWifiFeedHttp", None)
        caps["widgetWifiFeed"] = "p4-wifi-feed-v1"
        result = self.run_values(values, caps)
        self.assertTrue(any("p4-wifi-feed-http-v1" in e for e in result["errors"]), result)
        caps["widgetWifiFeedHttp"] = "p4-wifi-feed-http-v1"
        self.assertTrue(self.run_values(values, caps)["ok"])
        for invalid in (None, {}, {"method": "POST"}, {"headers": {"Authorization": "data"}},
                        {"revalidate": 1}, {"accept": "text/html"}, {"cache": "always"}):
            data["http"] = invalid
            self.assertFalse(self.run_values(values, caps)["ok"], invalid)

    def test_wifi_audio_hls_requires_capability_and_keeps_mp3_backward_compatible(self):
        from feature_profile import feature_manifest
        values = self.fixture()
        runtime = values["runtime/widget.json"]
        runtime.pop("data")
        runtime.pop("pages", None)
        runtime["vars"] = {}
        media_actions = [
            ("media.toggle", "SW1", "button.sw1.short_press", "播停"),
            ("media.queue", "SW2", "button.sw2.short_press", "列表"),
            ("media.previous", "摇杆左", "knob.rotate_ccw", "上一首"),
            ("media.next", "摇杆右", "knob.rotate_cw", "下一首"),
            ("media.up", "摇杆上", "joystick.up", "上移"),
            ("media.down", "摇杆下", "joystick.down", "下移"),
            ("media.select", "前方摇杆", "button.encoder.short_press", "选择"),
        ]
        runtime["transitions"] = [{"on": a, "from": "*"} for a, _, _, _ in media_actions]
        values["buttons.json"] = [
            {"action": a, "control": c, "event": e, "label": l} for a, c, e, l in media_actions
        ]
        runtime["surface"] = {
            "background": 4226,
            "elements": [{"type": "text", "x": 16, "y": 16, "w": 200, "h": 32, "color": 58896, "bind": "title"}],
        }
        runtime["media"] = {
            "source": "wifi.audio",
            "playlist": [{"title": "MP3", "url": "https://audio.example.org/song.mp3"}],
        }
        caps = VALIDATOR.load_capabilities(None)
        caps["widgetMedia"] = "p4-media-v1"
        caps["widgetMediaSurface"] = "p4-media-surface-v1"
        caps["widgetWifiAudio"] = "p4-wifi-audio-v1"
        caps.pop("widgetWifiAudioHls", None)
        self.assertTrue(self.run_values(values, caps)["ok"])
        mp3_manifest = feature_manifest("audio-demo", runtime)
        self.assertEqual(mp3_manifest["features"][0]["requires"], {"widgetWifiAudio": "p4-wifi-audio-v1"})

        for url in ("https://live.example.org/stream/64.m3u8?v=1", "https://audio.example.org/track.aac"):
            runtime["media"]["playlist"] = [{"title": "Live", "url": url, "live": True}]
            result = self.run_values(values, caps)
            self.assertFalse(result["ok"], url)
            self.assertTrue(any("p4-wifi-audio-hls-v1" in e for e in result["errors"]), result)
            hls_manifest = feature_manifest("audio-demo", runtime)
            self.assertEqual(
                hls_manifest["features"][0]["requires"],
                {"widgetWifiAudio": "p4-wifi-audio-v1", "widgetWifiAudioHls": "p4-wifi-audio-hls-v1"},
            )
            caps_hls = dict(caps, widgetWifiAudioHls="p4-wifi-audio-hls-v1")
            self.assertTrue(self.run_values(values, caps_hls)["ok"], url)

    def test_live_list_rejects_invalid_data_contract(self):
        for data in (None, {}, {"source": "https://example.com", "page_var": "page"},
                     {"source": "stocks.watchlist", "page_var": "missing"},
                     {"source": "stocks.watchlist", "page_var": "page", "refreshInterval": 2000}):
            with self.subTest(data=data):
                values = self.fixture()
                values["runtime/widget.json"]["data"] = data
                result = self.run_values(values)
                self.assertFalse(result["ok"])
                self.assertTrue(any(".data" in e for e in result["errors"]), result)
        values = self.fixture()
        caps = VALIDATOR.load_capabilities(None)
        caps.pop("widgetData")
        result = self.run_values(values, caps)
        self.assertFalse(result["ok"])
        self.assertTrue(any("p4-data-list-v1" in e for e in result["errors"]), result)
        for field in ("scene", "game"):
            values = self.fixture()
            values["runtime/widget.json"][field] = None
            self.assertFalse(self.run_values(values)["ok"])

    def test_dead_controls_and_unreachable_pages_only_warn_in_community(self):
        values = self.fixture()
        values["runtime/widget.json"]["transitions"][1]["inc"]["page"] = 0
        result = self.run_values(values)
        self.assertFalse(result["ok"], result)
        self.assertEqual(result["smokeStatus"], "failed")
        result = self.run_values(values, community_publication=True)
        self.assertTrue(result["ok"], result)
        self.assertEqual(result["smokeStatus"], "failed")
        self.assertTrue(any("next" in e for e in result["warnings"]), result)
        values = self.fixture()
        values["runtime/widget.json"]["transitions"][0]["inc"]["page"] = -2
        values["runtime/widget.json"]["transitions"][1]["inc"]["page"] = 2
        result = self.run_values(values)
        self.assertFalse(result["ok"], result)
        self.assertEqual(result["smokeStatus"], "failed")
        result = self.run_values(values, community_publication=True)
        self.assertTrue(result["ok"], result)
        self.assertEqual(result["smokeStatus"], "failed")
        self.assertTrue(any("不可达" in e for e in result["warnings"]), result)


class GameplaySmokeTests(unittest.TestCase):
    def smoke_values(self, values: dict[str, object]) -> dict[str, object]:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            write_fixture(root, values)
            return run_smoke_test(root)

    def test_complete_shooter_loop_is_playable(self) -> None:
        values = shooter_fixture()
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        runtime["engine"] = "p4-bounded-runtime-v4"
        result = self.smoke_values(values)
        self.assertTrue(result["ok"], result)
        self.assertTrue(result["scoreReached"], result)
        self.assertTrue(result["resultReached"], result)
        self.assertTrue(result["restartPath"], result)

    def test_velocity_only_input_fails_feedback_check(self) -> None:
        values = shooter_fixture()
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        runtime["engine"] = "p4-bounded-runtime-v4"
        buttons = values["buttons.json"]
        assert isinstance(buttons, list)
        buttons.append(
            {
                "action": "play.jump",
                "control": "前方摇杆",
                "event": "joystick.up",
                "label": "跳跃",
            }
        )
        transitions = runtime["transitions"]
        assert isinstance(transitions, list)
        transitions.append({"from": "playing", "on": "play.jump"})
        scene = runtime["scene"]
        assert isinstance(scene, dict)
        rules = scene["rules"]
        assert isinstance(rules, list)
        rules.append(
            {
                "on": "play.jump",
                "do": [
                    {"op": "velocity", "entity": "player", "vx": 0, "vy": -2}
                ],
            }
        )
        result = self.smoke_values(values)
        self.assertFalse(result["ok"], result)
        self.assertTrue(
            any("即时可见反馈" in error and "play.jump" in error for error in result["errors"]),
            result,
        )

    def test_unreachable_score_rule_fails(self) -> None:
        values = shooter_fixture()
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        runtime["engine"] = "p4-bounded-runtime-v4"
        scene = runtime["scene"]
        assert isinstance(scene, dict)
        entities = scene["entities"]
        assert isinstance(entities, list)
        bullet = next(entity for entity in entities if entity["id"] == "bullet")
        enemy = next(entity for entity in entities if entity["id"] == "enemy")
        bullet["active"] = False
        enemy["active"] = False
        result = self.smoke_values(values)
        self.assertFalse(result["ok"], result)
        self.assertTrue(any("得分规则" in error for error in result["errors"]), result)

    def test_interactive_tool_scene_exercises_every_action_and_tick(self) -> None:
        package = WORKSPACE_ROOT / "pc" / "optional-clawpkgs" / "bloomfrog_companion"
        result = run_smoke_test(package)
        self.assertTrue(result["ok"], result)
        self.assertTrue(result["interactiveToolScene"], result)
        self.assertEqual(
            result["effectiveActions"],
            ["feed_pet", "move_down", "move_left", "move_right", "move_up", "pet_pet"],
        )
        self.assertTrue(result["tickAdvanced"], result)

        values: dict[str, object] = {}
        for relative in (
            "component.json",
            "negative-screen.json",
            "buttons.json",
            "runtime/widget.json",
            "share.json",
        ):
            values[relative] = json.loads((package / relative).read_text(encoding="utf-8"))
        values["assets/bloomfrog.png"] = (package / "assets" / "bloomfrog.png").read_bytes()
        for asset in (package / "assets").iterdir():
            if asset.is_file():
                values[f"assets/{asset.name}"] = asset.read_bytes()
        runtime = values["runtime/widget.json"]
        assert isinstance(runtime, dict)
        scene = runtime["scene"]
        assert isinstance(scene, dict)
        rules = scene["rules"]
        assert isinstance(rules, list)
        scene["rules"] = [rule for rule in rules if rule.get("on") != "feed_pet"]
        transitions = runtime["transitions"]
        assert isinstance(transitions, list)
        for transition in transitions:
            if transition.get("on") == "feed_pet":
                transition.pop("inc", None)
                transition.pop("set", None)
        broken = self.smoke_values(values)
        self.assertFalse(broken["ok"], broken)
        self.assertTrue(any("feed_pet" in error for error in broken["errors"]), broken)


def test_verified_native_wasm_uses_its_canvas_and_input_abi(tmp_path):
    source = WORKSPACE_ROOT / "pc" / "builtin-clawpkgs" / "wasm-2046"
    package = tmp_path / "wasm"
    shutil.copytree(source, package)
    widget_file = package / "runtime" / "widget.json"
    widget = json.loads(widget_file.read_text())
    widget["transitions"] = []
    widget["dashboard"]["visualStyle"] = "classic"
    for field in ("visualPalette", "visualLayout", "visualSprite", "eyebrow"):
        widget["dashboard"].pop(field, None)
    widget_file.write_text(json.dumps(widget))
    fallback_file = package / "negative-screen.json"
    fallback = json.loads(fallback_file.read_text())
    fallback["dashboard"]["eyebrow"] = "玩法"
    fallback_file.write_text(json.dumps(fallback))

    legacy_errors = VALIDATOR.validate_widget(package)
    assert any("未出现在 transitions" in error for error in legacy_errors)
    assert VALIDATOR.validate_widget(package, verified_wasm_gameplay=True) == []

    widget["hachiWasm"] = "0" * 64
    widget_file.write_text(json.dumps(widget))
    errors = VALIDATOR.validate_widget(package, verified_wasm_gameplay=True)
    assert any("WASM 摘要" in error for error in errors)
    assert any("未出现在 transitions" in error for error in errors)


if __name__ == "__main__":
    unittest.main()
