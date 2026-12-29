"""Exercise the installed Rile application with a new profile and no tools on PATH."""

from pathlib import Path
import json
import os
import struct
import subprocess
import sys
import tempfile
import zipfile


def check(root, work):
    cli = root / "rile.exe"
    system = Path(os.environ["SystemRoot"])
    env = dict(os.environ, PATH=os.pathsep.join(map(str, [system / "System32", system])),
               APPDATA=str(work), LOCALAPPDATA=str(work),
               TESSDATA_PREFIX=str(work / "missing"), MAGICK_HOME=str(work / "missing"))

    def run(*args):
        print("Testing", *args, flush=True)
        result = subprocess.run(args, capture_output=True, cwd=work, env=env, timeout=120)
        if result.returncode:
            raise RuntimeError(f"{result.returncode} {result.stderr.decode('utf-8', 'replace')}")
        return result.stdout

    def convert(source, target, folder, *options):
        dest = work / folder
        run(cli, "convert", source, "--to", target, "-o", dest, "--quiet", *options)
        out = dest / (source.stem + "." + target)
        if not out.is_file() or not out.stat().st_size:
            raise RuntimeError(f"No {out.name} in {dest}")
        return out

    tools = {item["id"]: Path(item["path"]) for item in json.loads(run(cli, "engines", "--json"))["engines"]
             if item["installed"] and item["bundled"]}
    check_media(work, cli, env, run, convert, tools)


def check_media(work, cli, env, run, convert, tools):
    clip = work / "motion.mp4"
    run(tools["ffmpeg"], "-nostdin", "-loglevel", "error", "-f", "lavfi", "-i",
        "testsrc2=s=160x120:r=25", "-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo",
        "-t", "0.6", "-c:v", "libx264", "-c:a", "aac", clip)
    for fmt in ("mp3 wav flac m4a aac ogg opus aiff ac3 eac3 wv tta w64 m4r wma "
                "mp4 webm mkv mov avi m4v flv wmv mpg ogv 3gp ts gif png jpg webp").split():
        flags = ("--frame-at", "0.2") if fmt in ("png", "jpg", "webp") else ()
        media = convert(clip, fmt, "media", *flags)
        run(tools["ffmpeg"], "-nostdin", "-v", "error", "-xerror", "-i", media,
            "-f", "null", "-")
    check_frames(clip, work, cli, env, run, tools["ffmpeg"])
    subtitles = work / "sample.srt"
    subtitles.write_text("1\n00:00:00,000 --> 00:00:00,500\nExample\n", encoding="utf-8")
    for fmt in ("vtt", "ass", "lrc"):
        if "Example" not in convert(subtitles, fmt, "subtitles").read_text(encoding="utf-8"):
            raise RuntimeError(f"Missing subtitle text in {fmt}")


def check_frames(clip, work, cli, env, run, ffmpeg):
    original = clip.read_bytes()
    for target, count, flags in [
            ("png", 15, ("--all-frames",)),
            ("jpg", 3, ("--every-seconds", "0.2")),
            ("webp", 5, ("--every-frames", "2", "--start", "0.08", "--end", "0.48"))]:
        dest = work / f"video {target}"
        run(cli, "convert", clip, "--to", target, "-o", dest, "--quiet", "--width", "80",
            "--quality", "82", *flags)
        folder = dest / (clip.stem + "_frames")
        frames = sorted(folder.iterdir())
        if [p.name for p in frames] != [f"frame_{n:06d}.{target}" for n in range(1, count + 1)]:
            raise RuntimeError(f"Unexpected {target} sequence: {frames}")
        run(ffmpeg, "-v", "error", "-xerror", "-i", folder / f"frame_%06d.{target}",
            "-f", "null", "-")
        if frames[0].read_bytes() == frames[-1].read_bytes():
            raise RuntimeError("Frame sequence contains duplicate stills")
        if target == "png" and struct.unpack(">II", frames[0].read_bytes()[16:24]) != (80, 60):
            raise RuntimeError("Frame scaling changed the aspect ratio")
    first = work / "video png" / (clip.stem + "_frames") / "frame_000001.png"
    keep = first.read_bytes()
    run(cli, "convert", clip, "--to", "png", "-o", first.parent.parent, "--all-frames",
        "--end", "0.08", "--overwrite")
    second = first.parent.with_name(clip.stem + "_frames (2)")
    if first.read_bytes() != keep or len(list(second.iterdir())) != 2:
        raise RuntimeError("Sequence collision damaged an existing output")
    still = work / "media" / (clip.stem + ".png")
    if still.read_bytes() == keep or not still.read_bytes().startswith(b"\x89PNG"):
        raise RuntimeError("Invalid individual frame")
    dest = work / "rejected"
    for args in [(), ("--frame-at", "20"), ("--every-frames", "0"),
                 ("--all-frames", "--start", "0.4", "--end", "0.1")]:
        res = subprocess.run([cli, "convert", clip, "-t", "jpg", "-o", dest, "--quiet", *args],
                             capture_output=True, cwd=work, env=env, timeout=60)
        if res.returncode == 0 or (dest.exists() and any(dest.iterdir())):
            raise RuntimeError(f"Invalid extraction produced output: {args}")
    if clip.read_bytes() != original:
        raise RuntimeError("Source video changed")
    print("Video timestamps, ranges, intervals, numbering, scaling and protection passed.")


if __name__ == "__main__":
    # Redirected Windows consoles may default to a legacy code page.
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    with tempfile.TemporaryDirectory(prefix="Rile check ") as tmp:
        check(Path(sys.argv[1]).resolve(), Path(tmp).resolve())
