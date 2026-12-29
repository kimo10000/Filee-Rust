"""Assemble the pinned Windows x64 tools in CI. Never run on an end user's PC."""

from concurrent.futures import ThreadPoolExecutor
from hashlib import file_digest
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile
import zipfile


# Each key names an isolated runtime directory. Check before extracting any
# archive, including the two administrative MSI images. No machine installs.
TOOLS = {
    "ffmpeg": (
        "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-full_build.7z",
        "1a86f2c8b51b4990ae9a0b0f8bd4f345f5c79389d293ac3fda128a58ec507b16",
        "bin/ffmpeg.exe",
    ),
    "magick": (
        "https://github.com/ImageMagick/ImageMagick/releases/download/7.1.2-39/ImageMagick-7.1.2-39-portable-Q16-HDRI-x64.7z",
        "5b7190371cac57d7670bab39b2b7b346149e918e86462519fcc0f1e1f917a895",
        "magick.exe",
    ),
    "libreoffice": (
        "https://download.documentfoundation.org/libreoffice/stable/26.8.4/win/x86_64/LibreOffice_26.8.4_Win_x86-64.msi",
        "ee44cbdb322e78eb730ccc4f6a3363443f71918b8ac7970dd3297a44da4588db",
        "program/soffice.exe",
    ),
    "pandoc": (
        "https://github.com/jgm/pandoc/releases/download/3.15/pandoc-3.15-windows-x86_64.zip",
        "e2a4ef90759932b574f4e4afcf624b7f8b9b14cbba8744e86266a9096d351247",
        "pandoc.exe",
    ),
    "calibre": (
        "https://github.com/kovidgoyal/calibre/releases/download/v9.21.0/calibre-64bit-9.21.0.msi",
        "7cf0b104dc427adebd89284b6d3324da687be29a14a956ec734c14557d9d682c",
        "ebook-convert.exe",
    ),
    "poppler": (
        "https://github.com/oschwartz10612/poppler-windows/releases/download/v26.09.0-0/Release-26.09.0-0.zip",
        "7a6f256a0ddf7536182246a5733331bf4677cbcc34f4663774947ad34556c8d0",
        "Library/bin/pdftotext.exe",
    ),
    "tesseract": (
        "https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/tesseract-ocr-w64-setup-5.5.6.20261219.exe",
        "094084a2c183be3b2d834ae5e15a942ebb85695ea164b1364e50d650c931d7e8",
        "tesseract.exe",
    ),
}
DATA = "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/65727574dfcd264acbb0c3e07860e4e9e9b22185/"
SOURCES = {
    "ffmpeg-9.1.tar.gz": "https://codeload.github.com/FFmpeg/FFmpeg/tar.gz/refs/tags/n9.1",
    "pandoc-3.15.tar.gz": "https://codeload.github.com/jgm/pandoc/tar.gz/refs/tags/3.15",
    "calibre-9.21.0.tar.xz": "https://github.com/kovidgoyal/calibre/releases/download/v9.21.0/calibre-9.21.0.tar.xz",
    "poppler-26.09.0.tar.xz": "https://poppler.freedesktop.org/poppler-26.09.0.tar.xz",
    "poppler-windows.tar.gz": "https://codeload.github.com/oschwartz10612/poppler-windows/tar.gz/refs/tags/v26.09.0-0",
    "tesseract-5.5.6.tar.gz": "https://codeload.github.com/tesseract-ocr/tesseract/tar.gz/refs/tags/5.5.6",
    "ImageMagick-7.1.2-39.tar.gz": "https://codeload.github.com/ImageMagick/ImageMagick/tar.gz/refs/tags/7.1.2-39",
}


def download(dest, url, expected=None):
    print("Fetching", dest.name, flush=True)
    subprocess.run(["curl.exe", "-fsSL", "--proto", "=https", "--proto-redir", "=https",
                    "--retry", "3", "--connect-timeout", "25", "--max-time", "360",
                    "-o", dest, url], check=True, timeout=800)
    with dest.open("rb") as stream:
        digest = file_digest(stream, "sha256").hexdigest()
    if expected and digest != expected:
        raise ValueError(f"Hash mismatch for {dest.name}: {digest}")
    print(digest, dest.name, flush=True)
    return digest


def unpack(name, archive, folder, dest):
    print("Unpacking", name, flush=True)
    folder.mkdir()
    if archive.suffix == ".msi":
        subprocess.run(["msiexec.exe", "/a", archive, "/qn", "/norestart",
                        f"TARGETDIR={folder}"], check=True, timeout=420)
    else:
        subprocess.run(["7z", "x", "-y", "-bso0", archive, f"-o{folder}"], check=True)
    entry = Path(TOOLS[name][2])
    (exe,) = folder.rglob(str(entry))
    root = exe.parents[len(entry.parts) - 1]
    for installer in root.glob("*.msi"):
        installer.unlink()
    if name == "libreoffice":
        fonts = folder / "Fonts"
        if fonts.exists():
            shutil.copytree(fonts, root / "share/fonts/truetype", dirs_exist_ok=True)
        for other in ("Fonts", "System", "System32", "System64"):
            if (root / other).exists():
                shutil.rmtree(root / other)
    if name == "ffmpeg":
        for extra in ("ffplay.exe", "ffprobe.exe"):
            (root / "bin" / extra).unlink(missing_ok=True)
    if name == "tesseract":
        for other in ("$PLUGINSDIR", "$TEMP"):
            if (root / other).exists():
                shutil.rmtree(root / other)
        models = root / "tessdata"
        models.mkdir(exist_ok=True)
        for file in ("eng.traineddata", "ara.traineddata", "LICENSE"):
            download(models / file, DATA + file)
    shutil.move(root, dest)
    if not (dest / entry).is_file():
        raise RuntimeError(f"Could not stage {entry}")


def bundle(tmp, out):
    engines = tmp / "engines"
    engines.mkdir()
    sources = tmp / "sources"
    sources.mkdir()
    notice = Path(__file__).with_name("ENGINES.txt")
    shutil.copy2(notice, engines)
    shutil.copy2(notice, sources)
    shutil.copy2(__file__, sources)
    archives = {}
    with ThreadPoolExecutor(4) as pool:
        for name, (url, sha, _) in TOOLS.items():
            file = tmp / url.split("/")[-1]
            archives[name] = file, pool.submit(download, file, url, sha)
        src = {file: pool.submit(download, sources / file, url) for file, url in SOURCES.items()}
        for name, (file, checked) in archives.items():
            checked.result()
            unpack(name, file, tmp / f"extract-{name}", engines / name)
        (sources / "SHA256SUMS").write_text(
            "".join(f"{job.result()}  {file}\n" for file, job in src.items()), encoding="utf-8")
    # Reuse the app-local CRT distributed with the office/book suites. Do
    # not pull libraries from the runner's system directory or developer SDK.
    for dll in ("vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll",
                "msvcp140_2.dll", "msvcp140_atomic_wait.dll", "concrt140.dll"):
        copies = list(engines.rglob(dll))
        print(dll, [str(p.relative_to(engines)) for p in copies])
        if copies:
            for name in ("libreoffice", "poppler", "magick"):
                dest = (engines / name / TOOLS[name][2]).with_name(dll)
                if not dest.exists():
                    shutil.copy2(copies[0], dest)
    for name, (_, _, relative) in TOOLS.items():
        exe = engines / name / relative
        arg = {"ffmpeg": "-version", "poppler": "-v"}.get(name, "--version")
        probe = subprocess.run([exe, arg], timeout=45, text=True, errors="replace",
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        print(name, probe.returncode, probe.stdout[:300], flush=True)
        probe.check_returncode()
    out.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out / "engine-sources.zip", "w") as z:
        for file in sorted(sources.iterdir()):
            z.write(file, file.name)
    subprocess.run(["7z", "a", "-tzip", "-mx=5", "-bso0", out / "engines.zip", "engines"],
                   cwd=tmp, check=True)


if __name__ == "__main__":
    if os.name != "nt":
        sys.exit("Use a Windows x64 build host with 7-Zip.")
    with tempfile.TemporaryDirectory() as directory:
        bundle(Path(directory).resolve(), Path(sys.argv[1]).resolve())
