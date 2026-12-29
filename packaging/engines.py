"""Assemble the pinned Windows x64 tools in CI. Never run on an end user's PC."""

from concurrent.futures import ThreadPoolExecutor
from hashlib import file_digest
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile
import tarfile
import tomllib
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


CHECKSUMS = {
    "ImageMagick-7.1.2-39.tar.gz": "963130f248a8282fc5caa3cb65b1dada8cd6092229b08976839a24c9ee5a5f74",
    "LICENSE": "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
    "ara.traineddata": "e3206d3dc87fd50c24a0fb9f01838615911d25168f4e64415244b67d2bb3e729",
    "calibre-9.21.0.tar.xz": "758a730cb57dc8e4f3e0e0ab342e6cd8e11028fdb69d0c25a05181e1602acf33",
    "eng.traineddata": "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2",
    "ffmpeg-9.1.tar.gz": "0ac7c9b9806b58eda00a528dcba316a2f33d291d949438900efa811d04b051bd",
    "pandoc-3.15.tar.gz": "c41e209961b9efa4323996253178e2f649920c780539de7f4625db49c31cbb50",
    "poppler-26.09.0.tar.xz": "8059eadb6805340768f138c465b57f8164c92b4a0773c37ef031ea6c0d987b2e",
    "poppler-windows.tar.gz": "6dee4abc16b41f441a7d50219fc3092bc5696fc83041f8e44c15fe3e73502dbe",
    "tesseract-5.5.6.tar.gz": "0344a7f4dee60cb59aa3898537db71e704657e7ed5d1ab3d4abf21f15c8a6cdd",
}


def download(dest, url, expected=None):
    if expected is None:
        expected = CHECKSUMS[dest.name]
    print("Fetching", dest.name, flush=True)
    subprocess.run(["curl.exe", "-fsSL", "--proto", "=https", "--proto-redir", "=https",
                    "--retry", "3", "--connect-timeout", "25", "--max-time", "360",
                    "-o", dest, url], check=True, timeout=800)
    with dest.open("rb") as stream:
        digest = file_digest(stream, "sha256").hexdigest()
    if digest != expected:
        raise ValueError(f"Hash mismatch for {dest.name}: {digest}")
    print(digest, dest.name, flush=True)
    return digest


def set_ocr_utf8(exe, scratch):
    # Tesseract 5.5.6 canonicalizes model paths through the process code page.
    # The pinned executable has no manifest. Request UTF-8 for this process
    # only, without changing the user's Windows language or system locale.
    sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
    mt = max(sdk.glob("10.*/x64/mt.exe"))
    utf8 = scratch / "tesseract-utf8.manifest"
    utf8.write_text("""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
</assembly>""", encoding="utf-8")
    subprocess.run([mt, "-nologo", "-manifest", utf8, f"-outputresource:{exe};#1"], check=True)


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
        set_ocr_utf8(exe, folder.parent)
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
    # Compress directly into the release layout. The packaging job can
    # append the two tested executables without recompressing every tool.
    manifest = Path(__file__).resolve().with_name("Cargo.toml")
    if not manifest.is_file():
        manifest = manifest.parent.parent / "Cargo.toml"
    version = tomllib.loads(manifest.read_text(encoding="utf-8"))["package"]["version"]
    package = f"Rile-{version}-Windows-x64-Tray"
    engines = tmp / package / "engines"
    engines.mkdir(parents=True)
    sources = tmp / "sources"
    sources.mkdir()
    notice = Path(__file__).with_name("ENGINES.txt")
    shutil.copy2(notice, engines)
    shutil.copy2(notice, sources)
    shutil.copy2(__file__, sources)
    shutil.copy2(manifest, sources)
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
    # Put license texts in the application ZIP as well as the source archives.
    licenses = engines / "licenses"
    licenses.mkdir()
    for archive, license_name in (("ffmpeg-9.1.tar.gz", "COPYING.GPLv3"),
                                  ("poppler-26.09.0.tar.xz", "COPYING"),
                                  ("ImageMagick-7.1.2-39.tar.gz", "LICENSE")):
        with tarfile.open(sources / archive) as tar:
            member = next(m for m in tar if m.isfile() and m.name.endswith("/" + license_name))
            (licenses / (archive.split("-")[0] + "-" + license_name + ".txt")).write_bytes(
                tar.extractfile(member).read())
    shutil.copy2(engines / "tesseract/tessdata/LICENSE", licenses / "Apache-2.0.txt")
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
        args = [exe, arg]
        if name == "libreoffice":
            # The GUI launcher shows a dialog for --version on Windows.
            sample = tmp / "sample.txt"
            sample.write_text("Rile Office", encoding="utf-8")
            args = [exe, f"-env:UserInstallation={(tmp / 'profile').as_uri()}",
                    "--headless", "--norestore", "--nodefault", "--convert-to", "pdf",
                    "--outdir", tmp, sample]
        probe = subprocess.run(args, timeout=90, text=True, errors="replace",
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        print(name, probe.returncode, probe.stdout[:600], flush=True)
        probe.check_returncode()
        if name == "libreoffice" and not (tmp / "sample.pdf").read_bytes().startswith(b"%PDF"):
            raise RuntimeError("No LibreOffice PDF")
    out.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out / "engine-sources.zip", "w") as z:
        for file in sorted(sources.iterdir()):
            z.write(file, file.name)
    subprocess.run(["7z", "a", "-tzip", "-mx=5", "-bso0", out / "engines.zip", package],
                   cwd=tmp, check=True)


if __name__ == "__main__":
    if os.name != "nt":
        sys.exit("Use a Windows x64 build host with 7-Zip and Windows SDK tools.")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as directory:
        bundle(Path(directory).resolve(), Path(sys.argv[1]).resolve())
