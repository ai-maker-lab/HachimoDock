"""Offline paired P4 video experiment. Does not install assets or change export defaults.

Use the same video and frame window for both codecs. Keep the reference at the
desktop's full 640x480, 24 Hz custom profile. Never shrink to meet flash limits.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess

WIDTH, HEIGHT, FPS = 640, 480, 24
MAX_CLIP = 2 * 1024 * 1024
MAX_PACK = 8 * 1024 * 1024
MAX_JPEG = 512 * 1024


def validate_frames(sizes, length, frames, mjpeg):
    if (not 0 < frames <= 320 or len(sizes) != frames or sum(sizes) != length
            or min(sizes) < 1 or (mjpeg and max(sizes) > MAX_JPEG)):
        raise ValueError("incomplete clip or unsupported frame")
    return length <= MAX_CLIP


def run(*args):
    return subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, check=True, timeout=120).stdout


def compare(source, out, frames, encoder, ffmpeg="ffmpeg", ffprobe="ffprobe"):
    if not 0 < frames <= 320:
        raise ValueError("expected 1..320 frames")
    out.mkdir(parents=True, exist_ok=False)
    ref = out / "reference.yuv"
    run(ffmpeg, "-nostdin", "-v", "error", "-i", source, "-map", "0:V:0", "-an",
        "-vf", "fps=24,scale=640:480:force_original_aspect_ratio=decrease,"
        "pad=640:480:(ow-iw)/2:(oh-ih)/2:black,format=yuv420p",
        "-frames:v", str(frames), "-f", "rawvideo", ref)
    if ref.stat().st_size != frames * WIDTH * HEIGHT * 3 // 2:
        raise ValueError("source too short for paired test")
    raw = ["-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", "640x480", "-r", "24", "-i", ref]
    h264 = ["-c:v", encoder, "-level:v", "3.0", "-g", "320", "-bf", "0", "-refs", "1",
            "-b:v", "900k", "-maxrate", "1200k", "-bufsize", "2400k"]
    if encoder == "h264_videotoolbox":
        h264 += ["-profile:v", "constrained_baseline", "-pix_fmt", "nv12", "-allow_sw", "1",
                 "-realtime", "0", "-coder", "cavlc", "-bsf:v", "h264_metadata=aud=insert"]
    else:
        h264 += ["-profile:v", "baseline", "-x264-params", "aud=1:slices=1:repeat-headers=1"]
    result = {"frames": frames, "fps": FPS, "width": WIDTH, "height": HEIGHT, "encoder": encoder}
    for codec, args in [("h264", h264), ("mjpeg", ["-c:v", "mjpeg", "-threads:v", "1",
                         "-pix_fmt", "yuvj420p", "-q:v", "3", "-huffman", "optimal"])]:
        path = out / ("sample." + codec)
        run(ffmpeg, "-v", "error", "-nostdin", *raw, *args, "-f", codec, path)
        packet_sizes = json.loads(run(ffprobe, "-v", "error", "-f", codec,
            "-show_frames", "-show_entries", "frame=pkt_size,width,height", "-of", "json", path))["frames"]
        if any((r["width"], r["height"]) != (WIDTH, HEIGHT) for r in packet_sizes):
            raise ValueError("unexpected output dimensions")
        sizes = [int(r["pkt_size"]) for r in packet_sizes]
        size = path.stat().st_size
        fits = validate_frames(sizes, size, frames, codec == "mjpeg")
        # Normalize both streams to the reference's video range, and match by
        # frame index. Raw elementary streams do not carry reliable timestamps.
        output = run(ffmpeg, "-nostdin", *raw, "-f", codec, "-i", path,
                     "-filter_complex", "[0:v]settb=1/24,setpts=N[ref];"
                     "[1:v]scale=out_range=tv,format=yuv420p,settb=1/24,setpts=N[dec];"
                     "[dec][ref]ssim=shortest=1", "-f", "null", "-")
        score = float(re.findall(r"All:([0-9.]+)", output)[-1])
        result[codec] = {"bytes": size, "ssim": score, "fitsClip": fits, "frameSizes": sizes}
    ref.unlink()
    (out / "result.json").write_text(json.dumps(result))
    return result


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("source", type=Path)
    cli.add_argument("out", type=Path)
    cli.add_argument("--frames", type=int, default=120)
    cli.add_argument("--encoder", choices=["h264_videotoolbox", "libx264"], default="libx264")
    options = cli.parse_args()
    comparison = compare(**vars(options))
    for name in ["h264", "mjpeg"]:
        comparison[name].pop("frameSizes")
    print(json.dumps(comparison))
