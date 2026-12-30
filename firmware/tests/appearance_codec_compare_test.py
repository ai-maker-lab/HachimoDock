import importlib.util
from pathlib import Path
import shutil
import subprocess
import pytest

spec = importlib.util.spec_from_file_location("pair", Path(__file__).parents[1] / "tools/appearance_codec_compare.py")
pair = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pair)


def test_probe_rejects_bad_index_and_reports_over_budget_without_resizing():
    for sizes, length in [([1, 1], 3), ([2], 2), ([0, 1], 1), ([1, pair.MAX_JPEG+1], pair.MAX_JPEG+2)]:
        with pytest.raises(ValueError):
            pair.validate_frames(sizes, length, 2, True)
    assert pair.validate_frames([pair.MAX_JPEG]*4, pair.MAX_CLIP, 4, True)
    assert not pair.validate_frames([pair.MAX_JPEG]*5, pair.MAX_CLIP+pair.MAX_JPEG, 5, True)


def test_same_full_frame_window(tmp_path):
    if not shutil.which("ffmpeg") or not shutil.which("ffprobe"):
        pytest.skip("needs FFmpeg tools")
    if "libx264" not in pair.run("ffmpeg", "-encoders"):
        pytest.skip("needs system libx264 or run the VideoToolbox probe on macOS")
    source = tmp_path / "test.mkv"
    subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                    "testsrc2=size=640x480:rate=24", "-frames:v", "12", "-c:v", "ffv1", source], check=True)
    result = pair.compare(source, tmp_path / "pair", 12, "libx264")
    assert result["fps"] == 24 and result["frames"] == 12
    for name in ("h264", "mjpeg"):
        assert 0 < result[name]["ssim"] <= 1 and result[name]["fitsClip"]
        assert len(result[name]["frameSizes"]) == 12
