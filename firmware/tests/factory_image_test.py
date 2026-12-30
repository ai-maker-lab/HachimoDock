"""
[Input] Factory image sources, built-in Terrier media, and built-in and optional P4 packages.
[Output] Contract checks for hashing, H.264, sprite, WASM and audio preload/control
mappings, layout, and export settings.
[Pos] Unit coverage for ESP32-P4 factory provisioning.
[Sync] If this file changes, update firmware/.folder.md.
"""

import importlib.util
import hashlib
import json
import re
import struct
import subprocess

import pytest
from pathlib import Path


RUNTIME = Path(__file__).resolve().parents[1]
REPOSITORY = RUNTIME.parent
TOOL_PATH = RUNTIME / "tools" / "build_factory_image.py"
SPEC = importlib.util.spec_from_file_location("build_factory_image", TOOL_PATH)
factory = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(factory)


def test_factory_hashes_match_firmware_filenames():
    assert factory.slot_file_name(0, "p4/manifest.json") == "s0_a8b42b148f04d84d"
    assert factory.slot_file_name(0, "p4/audio/done.wav") == "s0_add0927412aafb15"
    assert (
        factory.slot_file_name(
            0, "p4/families/sha256-0123456789abcdef01234567.h264"
        )
        == "s0_42234cdda81680ab"
    )


def test_factory_h264_parser_requires_the_proven_minimal_sps():
    sps = factory.p4_minimal_h264_sps(640, 480)
    assert sps.hex() == "6742c01eda0280f440"
    stream = (
        b"\x00\x00\x00\x01"
        + sps
        + b"\x00\x00\x00\x01\x68\xce\x3c\x80"
        + b"\x00\x00\x00\x01\x09\xf0"
        + b"\x00\x00\x00\x01\x65\x88\x84"
    )
    assert factory.parse_p4_h264_stream(stream, 640, 480) == (1, len(stream))
    multi_slice = stream + b"\x00\x00\x00\x01\x65\x88\x84"
    try:
        factory.parse_p4_h264_stream(multi_slice, 640, 480)
    except ValueError as error:
        assert "exactly one slice" in str(error)
    else:
        raise AssertionError("multi-slice H.264 was accepted")
    incompatible = stream.replace(sps, sps[:-1] + b"\x41", 1)
    try:
        factory.parse_p4_h264_stream(incompatible, 640, 480)
    except ValueError as error:
        assert "SPS" in str(error)
    else:
        raise AssertionError("incompatible H.264 SPS was accepted")


def test_factory_config_matches_desktop_export_contract_and_media():
    config = json.loads((RUNTIME / "factory-config.json").read_text(encoding="utf-8"))
    appearance = config["appearance"]
    desktop = (REPOSITORY / "pc" / "src-tauri" / "src" / "usb_serial.rs").read_text(
        encoding="utf-8"
    )
    expected = {
        "width": "P4_APPEARANCE_WIDTH",
        "height": "P4_APPEARANCE_HEIGHT",
        "codedHeight": "P4_WIDE_CODED_HEIGHT",
        "h264Crf": "P4_BUILTIN_H264_CRF",
    }
    for key, constant in expected.items():
        match = re.search(rf"const {constant}: u32 = (\d+);", desktop)
        assert match, constant
        assert appearance[key] == int(match.group(1))
    profile = re.search(r"const P4_BUILTIN_READY_PROFILE: P4ReadyProfile = P4ReadyProfile \{([^}]+)", desktop)
    assert profile
    values = dict(re.findall(r"(version|fps|max_frames): (\d+)", profile.group(1)))
    assert appearance["fps"] == int(values["fps"])
    assert appearance["maxFrames"] == int(values["max_frames"])
    assert appearance["readyProfile"] == (
        f"v{values['version']}-{appearance['width']}x{appearance['height']}-"
        f"{appearance['fps']}fps-{appearance['maxFrames']}f-h264-crf{appearance['h264Crf']}"
    )
    assert re.fullmatch(r"[0-9a-f]{64}", appearance["packId"])

    clips = (RUNTIME / appearance["clipsDir"]).resolve()
    videos = sorted(clips.glob("*.mp4"))
    assert len(videos) == 16
    assert {"welcome", "idle.playing", "working.thinking", "done"} <= {
        path.stem for path in videos
    }
    assert all(path.stat().st_size > 0 for path in videos)


def test_factory_reuses_the_desktop_bundled_p4_ready_pack(tmp_path):
    config = json.loads((RUNTIME / "factory-config.json").read_text(encoding="utf-8"))
    appearance = config["appearance"]
    ready_root = (
        RUNTIME / appearance["clipsDir"] / "p4-ready" / appearance["readyProfile"]
    ).resolve()
    ready_manifest = json.loads(
        (ready_root / "p4" / "manifest.json").read_text(encoding="utf-8")
    )
    ready_metadata = json.loads(
        (ready_root / "ready-meta.json").read_text(encoding="utf-8")
    )
    source_durations = {
        item["family"]: item["durationMs"] for item in ready_metadata["sourceAssets"]
    }
    assert ready_metadata["schemaVersion"] == 4
    assert ready_manifest["format"] == "p4-h264-v1"
    assert ready_manifest["codec"] == "h264"
    assert ready_manifest["container"] == "annex-b"
    assert ready_manifest["packId"] == appearance["packId"]
    assert ready_metadata["packId"] == appearance["packId"]
    for family in ready_manifest["families"]:
        assert 0 < family["frames"] <= appearance["maxFrames"]
        assert family["fps"] == appearance["fps"] == 24
        assert family["frames"] == round(source_durations[family["family"]] * 24 / 1000)
        assert family["frameDurationMs"] > 0
        playback_ms = family["frames"] * family["frameDurationMs"]
        source_ms = source_durations[family["family"]]
        assert playback_ms >= source_ms
        assert playback_ms - source_ms < family["frames"]
        stream_path = ready_root / family["path"]
        frames, stream_bytes = factory.parse_p4_h264_stream(
            stream_path.read_bytes(), appearance["width"], appearance["codedHeight"]
        )
        assert frames == family["frames"]
        assert stream_bytes == family["streamBytes"]

    summary = factory.build_default_appearance_tree(
        RUNTIME,
        tmp_path,
        config,
    )

    assert (summary["tree"] / "bubble32-v1.fpk").read_bytes() == (RUNTIME / "assets/fonts/bubble32-v1.fpk").read_bytes()
    assert summary["readyProfile"] == appearance["readyProfile"]
    assert summary["packId"] == ready_manifest["packId"]
    assert summary["families"] == 16
    stored_manifest = (
        summary["tree"]
        / factory.slot_file_name(appearance["slot"], factory.P4_MANIFEST_LOGICAL_PATH)
    )
    assert json.loads(stored_manifest.read_text(encoding="utf-8")) == ready_manifest
    ready_marker = summary["tree"] / factory.SLOT_READY_MARKER_TEMPLATE.format(
        slot=appearance["slot"]
    )
    assert ready_marker.read_text(encoding="ascii") == f"{ready_manifest['packId']}\n"

    mismatched = json.loads(json.dumps(config))
    mismatched["appearance"]["packId"] = "0" * 64
    try:
        factory.build_default_appearance_tree(RUNTIME, tmp_path, mismatched)
    except ValueError as error:
        assert "packId mismatch" in str(error)
    else:
        raise AssertionError("factory accepted a ready pack that differs from its pin")


def test_factory_components_match_current_builtin_catalog_and_device_files(tmp_path):
    config = json.loads((RUNTIME / "factory-config.json").read_text(encoding="utf-8"))
    expected_ids = [
        "city-radio",
        "qiaoqiao-typing-cat",
        "yuzu-onsen",
        "wooden-fish",
        "stock-watchlist",
        "inkline-gomoku",
        "wasm-piano",
        "cozy-pop-stars",
        "xiangqi",
        "snake-turn",
        "wasm-2046",
        "cloud-hop",
        "today-meal-menu",
        "chengyu-jian",
        "fresh-fruit-slice",
        "book-pocket",
        "block-combo",
        "tomato-clock",
        "flappy-bird",
        "hachimi-learn",
        "hachimi-sounds",
        "two-key-pong",
        "computer-status",
        "hachimi-notes",
        "decision-capsule",
        "answer-book",
    ]
    assert config["components"]["ids"] == expected_ids
    assert len(expected_ids) == 26
    visible = {p.parent.name for p in (REPOSITORY / "pc/builtin-clawpkgs").glob("*/component.json")}
    visible -= {"music-player", "hachimi-agent", "hachimi-desk"}
    assert set(expected_ids) == visible | set(config["components"]["firmwareOnlyIds"])
    for widget_id in ("drink-reminder", "token-usage", "hope-train"):
        manifest = REPOSITORY / "pc/optional-clawpkgs" / widget_id / "component.json"
        assert json.loads(manifest.read_text(encoding="utf-8"))["id"] == widget_id
        assert widget_id not in visible
    assert config["components"]["maxInstalled"] == 40
    assert config["components"]["widgetMaxBytes"] == 8191
    assert "falling-catch" not in config["components"]["ids"]
    assert "slack-off-countdown" not in config["components"]["ids"]
    assert "ten-second-tap" not in config["components"]["ids"]

    spiffs_tree = tmp_path / "factory-spiffs"
    spiffs_tree.mkdir()
    summary = factory.build_builtin_component_tree(RUNTIME, config, spiffs_tree)
    assert summary["count"] == len(expected_ids)
    assert summary["defaultActiveId"] == "city-radio"
    assert summary["wasmFiles"] == 8
    assert summary["spriteFiles"] == len(list(spiffs_tree.glob("p4s*-0-*.bin"))) - summary["wasmFiles"]
    assert summary["audioFiles"] == 2
    assert summary["payloadBytes"] < 3 * 1024 * 1024
    assert summary["payloadBytes"] == sum(file.stat().st_size for file in spiffs_tree.iterdir())
    assert summary["physicalFiles"] == len(list(spiffs_tree.iterdir()))
    assert not (spiffs_tree / "p4-miniapp-id.txt").exists()

    catalog = json.loads(
        (spiffs_tree / "p4-miniapps-0.json").read_text(encoding="utf-8")
    )
    assert catalog["version"] == 3
    assert catalog["sequence"] == 1
    assert catalog["activeWidgetId"] == "city-radio"
    assert [item["widgetId"] for item in catalog["items"]] == expected_ids
    assert [item["slot"] for item in catalog["items"]] == list(range(len(expected_ids)))
    assert [item["packageGeneration"] for item in catalog["items"]] == [0] * len(expected_ids)
    assert all(re.fullmatch(r"[0-9a-f]{8}", item["widgetChecksum"]) for item in catalog["items"])
    assert all(re.fullmatch(r"[0-9a-f]{8}", item["buttonsChecksum"]) for item in catalog["items"])
    assert all(re.fullmatch(r"[0-9a-f]{8}", item["spritesChecksum"]) for item in catalog["items"])
    for item in catalog["items"]:
        slot = item["slot"]
        manifest = json.loads((REPOSITORY / "pc/builtin-clawpkgs" / item["widgetId"] / "component.json").read_text())
        assert (item["packageVersion"], item["packageKind"]) == (manifest["version"], manifest["kind"])
        assert item["widgetChecksum"] == (
            f"{factory.fnv1a32_bytes((spiffs_tree / f'p4w{slot:02d}.json').read_bytes()):08x}"
        )
        assert item["buttonsChecksum"] == (
            f"{factory.fnv1a32_bytes((spiffs_tree / f'p4b{slot:02d}.json').read_bytes()):08x}"
        )
    wasm_ids = {"xiangqi", "wasm-2046", "wasm-piano", *config["components"]["factoryWasmIds"]}
    assert len(wasm_ids) == summary["wasmFiles"]
    for widget_id in wasm_ids:
        slot = expected_ids.index(widget_id)
        module = (spiffs_tree / f"p4s{slot:02d}-0-254.bin").read_bytes()
        assert module == (REPOSITORY / "pc/builtin-clawpkgs" / widget_id / "runtime/app.wasm").read_bytes()
        widget = json.loads((spiffs_tree / f"p4w{slot:02d}.json").read_text())
        assert hashlib.sha256(module).hexdigest() == widget["hachiWasm"]
        packed = b"\0" + struct.pack("<I", len(module)) + module
        assert catalog["items"][slot]["spritesChecksum"] == f"{factory.fnv1a32_bytes(packed):08x}"
    assert b"hachi-keyboard-view-v1" in (spiffs_tree / "p4s01-0-254.bin").read_bytes()
    for slot, widget_id, title, version in (
        (1, "qiaoqiao-typing-cat", "敲敲猫", "1.3.13"),
        (2, "yuzu-onsen", "柚子汤屋", "1.1.5"),
    ):
        assert widget_id in config["components"]["factoryWasmIds"]
        item = catalog["items"][slot]
        assert (item["widgetId"], item["title"], item["packageVersion"]) == (widget_id, title, version)
        bank = (spiffs_tree / f"p4m{slot:02d}-0-a0.bin").read_bytes()
        assert bank == (REPOSITORY / "pc/builtin-clawpkgs" / widget_id / "assets/speech.hab").read_bytes()
        widget = json.loads((spiffs_tree / f"p4w{slot:02d}.json").read_text())
        assert hashlib.sha256(bank).hexdigest() == widget["hachiAudioSha256"]
    assert all(item["title"] for item in catalog["items"])
    assert all(
        (spiffs_tree / f"p4w{slot:02d}.json").is_file()
        for slot in range(len(expected_ids))
    )
    assert all(
        (spiffs_tree / f"p4b{slot:02d}.json").is_file()
        for slot in range(len(expected_ids))
    )

    stock_widget = json.loads((spiffs_tree / f"p4w{expected_ids.index('stock-watchlist'):02d}.json").read_text(encoding="utf-8"))
    assert stock_widget["data"]["source"] == "stocks.watchlist"
    assert stock_widget["dashboard"]["headline"] == "等待数据"
    assert "hk01810" not in json.dumps(stock_widget)
    two_key_widget = json.loads(
        (spiffs_tree / f"p4w{expected_ids.index('two-key-pong'):02d}.json").read_text(encoding="utf-8")
    )
    two_key_buttons = json.loads(
        (spiffs_tree / f"p4b{expected_ids.index('two-key-pong'):02d}.json").read_text(encoding="utf-8")
    )
    assert two_key_widget["engine"] == "p4-bounded-runtime-v4"
    assert two_key_widget["scene"]["grid"] == {"width": 16, "height": 16}
    assert [binding["action"] for binding in two_key_buttons] == [
        "start",
        "shift_left",
        "shift_right",
        "session.pause",
    ]
    assert [binding["event"] for binding in two_key_buttons] == [
        "button.sw1.short_press",
        "knob.rotate_ccw",
        "knob.rotate_cw",
        "button.sw2.short_press",
    ]


def test_optional_token_usage_compaction_strips_desktop_fields(tmp_path):
    config = json.loads((RUNTIME / "factory-config.json").read_text(encoding="utf-8"))
    source = REPOSITORY / "pc/optional-clawpkgs/token-usage/runtime/widget.json"
    widget = json.loads(source.read_text(encoding="utf-8"))
    widget.update(readers=[{}], fetchers=[{}])
    fixture = tmp_path / "widget.json"
    fixture.write_text(json.dumps(widget), encoding="utf-8")
    packed, token_widget = factory.compact_p4_component_json(
        "token-usage", "runtime/widget.json", fixture, config["components"]["widgetMaxBytes"]
    )
    assert json.loads(packed) == token_widget
    assert "readers" not in token_widget
    assert "fetchers" not in token_widget


@pytest.mark.parametrize("widget_id", ["qiaoqiao-typing-cat", "yuzu-onsen"])
def test_factory_audio_rejects_missing_mismatched_and_malformed_banks(tmp_path, widget_id):
    package = REPOSITORY / "pc/builtin-clawpkgs" / widget_id
    widget = json.loads((package / "runtime/widget.json").read_text())
    wasm = factory.read_component_wasm(package, widget)
    bank = tmp_path / "assets/speech.hab"
    bank.parent.mkdir()
    with pytest.raises(ValueError, match="missing"):
        factory.read_component_audio(tmp_path, widget, wasm)
    bank.write_bytes(b"bad")
    with pytest.raises(ValueError, match="SHA-256 mismatch"):
        factory.read_component_audio(tmp_path, widget, wasm)
    widget["hachiAudioSha256"] = hashlib.sha256(bank.read_bytes()).hexdigest()
    with pytest.raises(ValueError):
        factory.read_component_audio(tmp_path, widget, wasm)
    with pytest.raises(ValueError, match="unused"):
        factory.read_component_audio(tmp_path, {}, None)


def test_factory_platformio_targets_and_partition_contract():
    platformio = (RUNTIME / "platformio.ini").read_text(encoding="utf-8")
    integration = (
        RUNTIME / "scripts" / "platformio_factory_image.py"
    ).read_text(encoding="utf-8")
    assert "scripts/platformio_factory_image.py" in platformio
    assert 'name="factory"' in integration
    assert 'name="factory_upload"' in integration
    assert factory.FACTORY_FORMAT == "pet-manager-p4-factory-v1"

    config = json.loads((RUNTIME / "factory-config.json").read_text(encoding="utf-8"))
    offset, size = factory.partition_entry(
        RUNTIME / "partitions.csv", config["spiffs"]["partitionLabel"]
    )
    assert offset == 0x620000
    assert size == 0x8E0000
    builtin_offset, builtin_size = factory.partition_entry(
        RUNTIME / "partitions.csv", factory.BUILTIN_APPEARANCE_PARTITION_LABEL
    )
    custom_offset, custom_size = factory.partition_entry(
        RUNTIME / "partitions.csv", factory.CUSTOM_APPEARANCE_PARTITION_LABEL
    )
    assert (builtin_offset, builtin_size) == (0xF00000, 0x880000)
    assert (custom_offset, custom_size) == (0x1780000, 0x880000)


def test_factory_esptool_prefers_the_active_platformio_core(tmp_path, monkeypatch):
    core = tmp_path / "pio-core"
    esptool = core / "penv" / "Scripts" / "esptool.exe"
    esptool.parent.mkdir(parents=True)
    esptool.write_bytes(b"launcher")
    monkeypatch.delenv("ESPTOOL", raising=False)
    monkeypatch.delenv("HACHIMO_PLATFORMIO_CORE_DIR", raising=False)
    monkeypatch.setenv("PLATFORMIO_CORE_DIR", str(core))

    assert factory.resolve_esptool(None) == esptool


def test_factory_spiffsgen_prefers_the_active_platformio_core(tmp_path, monkeypatch):
    core = tmp_path / "pio-core"
    spiffsgen = (
        core
        / "packages"
        / "framework-espidf"
        / "components"
        / "spiffs"
        / "spiffsgen.py"
    )
    spiffsgen.parent.mkdir(parents=True)
    spiffsgen.write_text("# factory fixture\n", encoding="utf-8")
    monkeypatch.delenv("SPIFFSGEN", raising=False)
    monkeypatch.delenv("IDF_PATH", raising=False)
    monkeypatch.delenv("HACHIMO_PLATFORMIO_CORE_DIR", raising=False)
    monkeypatch.setenv("PLATFORMIO_CORE_DIR", str(core))

    assert factory.resolve_spiffsgen(None) == spiffsgen


CURRENT_PARTITIONS = {
    "nvs": (1, 2, 0x9000, 0x6000),
    "phy_init": (1, 1, 0xF000, 0x1000),
    "ota_0": (0, 0x10, 0x10000, 0x300000),
    "ota_1": (0, 0x11, 0x310000, 0x300000),
    "otadata": (1, 0, 0x610000, 0x2000),
    "storage": (1, 0x82, 0x620000, 0x8E0000),
    "appearance0": (1, 0x40, 0xF00000, 0x880000),
    "appearance1": (1, 0x41, 0x1780000, 0x880000),
}


def partition_table(entries):
    body = b"".join(struct.pack("<HBBII16sI", 0x50AA, kind, subtype, offset,
        size, name.encode(), 0) for name, (kind, subtype, offset, size) in entries.items())
    return body + b"\xeb\xeb" + b"\xff" * 14 + hashlib.md5(body).digest() + b"\xff" * 32


@pytest.mark.parametrize('mutation', ['digest', 'missing-md5', 'truncated', 'padding', 'unexpected-partition'])
def test_factory_layout_rejects_unverified_table_integrity(tmp_path, mutation):
    entries = dict(CURRENT_PARTITIONS)
    if mutation == 'unexpected-partition':
        entries['overlap'] = (1, 0x42, 0x10000, 0x1000)
    data = bytearray(partition_table(entries))
    marker = 32 * len(entries)
    if mutation == 'digest':
        data[marker + 16] ^= 1
    elif mutation == 'missing-md5':
        data = data[:marker] + b'\xff' * 32
    elif mutation == 'truncated':
        data = data[:-1]
    elif mutation == 'padding':
        data[-1] = 0
    (tmp_path / 'partitions.bin').write_bytes(data)
    with pytest.raises(ValueError):
        factory.validate_factory_partition_layout(RUNTIME, tmp_path)


def test_factory_layout_v2_exact_table_and_32m_bounds(tmp_path):
    for name, (_, _, offset, size) in CURRENT_PARTITIONS.items():
        assert factory.partition_entry(RUNTIME / "partitions.csv", name) == (offset, size)
        assert offset % 4096 == size % 4096 == 0
    spans=sorted((offset,offset+size) for _,_,offset,size in CURRENT_PARTITIONS.values())
    assert all(a[1]<=b[0] for a,b in zip(spans,spans[1:]))
    assert spans[-1][1] == 0x2000000
    assert CURRENT_PARTITIONS['storage'][3] - 0x6E0000 == 2 * 1024 * 1024
    (tmp_path / "partitions.bin").write_bytes(partition_table(CURRENT_PARTITIONS))
    layout=factory.validate_factory_partition_layout(RUNTIME,tmp_path)
    assert layout['id']=='p4-storage-plus2m-ota3m-appearance17m-v2'
    assert layout['appearanceBytes']==17*1024*1024
    assert layout['otaUpdatesPartitionTable'] is False
    assert layout['legacyMigrationRequired'] is True


@pytest.mark.parametrize('legacy_mib', [20,18])
def test_factory_layout_v2_rejects_real_legacy_generated_tables(tmp_path,legacy_mib):
    entries={**CURRENT_PARTITIONS,
        'ota_0':(0,0x10,0x10000,0x280000),
        'ota_1':(0,0x11,0x290000,0x280000),
        'otadata':(1,0,0x510000,0x2000),
        'storage':(1,0x82,0x520000,0x6E0000 if legacy_mib==20 else 0x8E0000),
        'appearance0':(1,0x40,0xC00000 if legacy_mib==20 else 0xE00000,0xA00000 if legacy_mib==20 else 0x900000),
        'appearance1':(1,0x41,0x1600000 if legacy_mib==20 else 0x1700000,0xA00000 if legacy_mib==20 else 0x900000)}
    (tmp_path/'partitions.bin').write_bytes(partition_table(entries))
    with pytest.raises(ValueError,match='OTA cannot migrate layouts'):
        factory.validate_factory_partition_layout(RUNTIME,tmp_path)


@pytest.mark.parametrize('mutation', ['offset','type','flags','missing','duplicate'])
def test_factory_layout_v2_rejects_stale_or_malformed_generated_table(tmp_path,mutation):
    data=bytearray(partition_table(CURRENT_PARTITIONS))
    if mutation=='offset':struct.pack_into('<I',data,4,0xA000)
    if mutation=='type':data[2]=0
    if mutation=='flags':struct.pack_into('<I',data,28,1)
    if mutation=='missing':data=data[32:]
    if mutation=='duplicate':data=data[:32]+data
    (tmp_path/'partitions.bin').write_bytes(data)
    with pytest.raises(ValueError):factory.validate_factory_partition_layout(RUNTIME,tmp_path)


def test_factory_packager_recognizes_v2_and_both_legacy_layouts():
    source=(REPOSITORY/'pc/scripts/package-factory-release.mjs').read_text()
    block=source[source.index('const currentLayout ='):source.index('for (const segment of manifest.segments || []) {')]
    script="const check=new Function('manifest','storageSegment','appearanceSegment','basename',"+json.dumps(block+";return layoutLabel;")+""" );
const assert=require('node:assert/strict');
const partitions="""+json.dumps({k:{'offset':hex(v[2]),'bytes':v[3]} for k,v in CURRENT_PARTITIONS.items()})+""";
const current={partitionLayout:{id:'p4-storage-plus2m-ota3m-appearance17m-v2',appearanceBytes:0x1100000,otaUpdatesPartitionTable:false,partitions}};
const segment=(offset,bytes)=>({offset,bytes,path:'resource.bin'});
const run=(m,s,a)=>check(m,s,a,p=>p);
assert.match(run(current,segment('0x620000',0x8e0000),segment('0xf00000',0x880000)),/双3 MiB OTA/);
assert.match(run({partitionLayout:{id:'p4-storage-plus2m-appearance18m-v1'}},segment('0x520000',0x8e0000),segment('0xe00000',0x900000)),/legacy 18 MiB/);
assert.match(run({},segment('0x520000',0x6e0000),segment('0xc00000',0xa00000)),/legacy 20 MiB/);
const bad=structuredClone(current);bad.partitionLayout.partitions.ota_1.bytes=0x280000;
assert.throws(()=>run(bad,segment('0x620000',0x8e0000),segment('0xf00000',0x880000)));
assert.throws(()=>run({},segment('0x620000',0x8e0000),segment('0xf00000',0x880000)));
assert.throws(()=>run(current,segment('0x520000',0x8e0000),segment('0xf00000',0x880000)));
"""
    subprocess.run(['node','-e',script],check=True)


def test_factory_packager_rejects_missing_or_mismatched_board_identity():
    source=(REPOSITORY/'pc/scripts/package-factory-release.mjs').read_text()
    block=source[source.index('const board = manifest.boardModel;'):source.index('const firmwareVersion =')]
    script="const check=new Function('manifest',"+json.dumps(block+";return board;")+");"+r"""
const assert=require('node:assert/strict');
for (const board of ['pico','wifi6']) for (const chip of ['v1','v3']) {
  assert.equal(check({boardModel:board,version:'0.7.103-p4-r279-'+board,chipFamily:chip}),board);
  assert.throws(()=>check({boardModel:board,version:'0.7.103-p4-r279-'+(board==='pico'?'wifi6':'pico'),chipFamily:chip}));
}
for (const board of [undefined,null,'','ESP32-P4']) assert.throws(()=>check({boardModel:board,version:'0.7.103-p4-r279-pico'}));
assert.throws(()=>check({boardModel:'pico',version:null}));
"""
    subprocess.run(['node','-e',script],check=True)


@pytest.mark.parametrize('suffix,expected', [('pico','pico'),('wifi6','wifi6'),('unknown',None)])
def test_factory_board_metadata_uses_application_descriptor(tmp_path,suffix,expected):
    image=bytearray(112);image[32:36]=bytes.fromhex('3254cdab')
    label=('0.7.103-p4-r279-'+suffix).encode();image[48:48+len(label)]=label
    (tmp_path/'firmware.bin').write_bytes(image)
    assert factory.application_board_model(tmp_path)==expected


@pytest.mark.parametrize("profile,programmed", [("nv3049", False), ("nv3049-no-touch", False), (None, True)])
def test_public_packager_refuses_provisioned_display_before_export(tmp_path, profile, programmed):
    image = bytearray(b"\xff" * 0x10000)
    if programmed:
        image[0x9000] = 0
    (tmp_path / "pet-manager-p4-factory.bin").write_bytes(image)
    (tmp_path / "factory-spiffs").mkdir()
    manifest = dict(format=factory.FACTORY_FORMAT, completeInstall=True, chip="esp32p4",
                    flashOffset="0x0", bytes=len(image), sha256=hashlib.sha256(image).hexdigest())
    if profile:
        manifest["displayProfile"] = profile
    (tmp_path / "pet-manager-p4-factory.json").write_text(json.dumps(manifest))
    output = tmp_path / "release"
    result = subprocess.run(["node", str(REPOSITORY / "pc/scripts/package-factory-release.mjs"),
                             "--build-dir", str(tmp_path), "--output", str(output)],
                            capture_output=True, text=True)
    assert result.returncode != 0 and "erased device NVS" in result.stderr
    assert not output.exists()


def test_factory_panel_provisioning_is_opt_in_and_board_independent(tmp_path, monkeypatch):
    base = ["--build-dir", "."]
    assert factory.parse_args(base).display_profile is None
    profile = ["--display-profile", "nv3049"]
    with pytest.raises(SystemExit):
        factory.parse_args(base + profile)
    args = factory.parse_args(base + profile + ["--nvs-generator", "generator.py"])
    assert args.display_profile == "nv3049" and args.verified_board_model is None

    def generate(command):
        csv, output, size = command[-3:]
        assert Path(csv).read_text().splitlines() == [
            "key,type,encoding,value", "pet_lcd,namespace,,", "profile,data,u8,1"]
        Path(output).write_bytes(bytes(int(size, 0)))

    monkeypatch.setattr(factory, "run_checked", generate)
    assert factory.generate_factory_nvs(tmp_path, args.nvs_generator, None, None, 0x6000, args.display_profile).is_file()


@pytest.mark.parametrize("old_profile", ["nv3049-no-touch", "hd28142c22"])
def test_retired_factory_profiles_rejected_before_generation(tmp_path, old_profile):
    with pytest.raises(SystemExit):
        factory.parse_args(["--build-dir", ".", "--display-profile", old_profile,
                            "--nvs-generator", "generator.py"])
    with pytest.raises(ValueError, match="unknown factory display profile"):
        factory.generate_factory_nvs(tmp_path, Path("generator.py"), None, None, 0x6000, old_profile)
    assert not list(tmp_path.iterdir())


def test_public_packager_rejects_profile_option_before_opening_inputs(tmp_path):
    result = subprocess.run(
        ["node", str(REPOSITORY / "pc/scripts/package-factory-release.mjs"),
         "--build-dir", str(tmp_path), "--output", str(tmp_path / "out"),
         "--display-profile", "hd28142c22"],
        capture_output=True, text=True,
    )
    assert result.returncode != 0 and "unexpected argument: --display-profile" in result.stderr
    assert not list(tmp_path.iterdir())
