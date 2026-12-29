"""Check the assets against the installed index and print the release page."""

import json
from pathlib import Path
from build_setup import NAME, VERSION, sha256
from reuse_packs import PACK_BASE, PACK_VERSION

BASE = f"https://github.com/kimo10000/Rile/releases/download/v{VERSION}"
NAMES = {
    "ffmpeg": ("FFmpeg", "Audio, video and subtitles"),
    "magick": ("ImageMagick", "Extra image formats"),
    "libreoffice": ("LibreOffice", "Office layouts, spreadsheets and slides"),
    "pandoc": ("Pandoc", "Rich documents and markup"),
    "calibre": ("calibre", "E-books including MOBI and AZW3"),
    "pdftotext": ("Poppler", "PDF text extraction"),
    "tesseract": ("Tesseract", "English and Arabic OCR"),
}


def link(asset, label):
    root = BASE if asset.suffix == ".exe" else PACK_BASE
    return f"[{label}]({root}/{asset.name})"


def main():
    setup = Path(f"{NAME}.exe")
    sources = Path(f"Sources-Rile-{PACK_VERSION}-Engines.zip")
    index = json.loads(Path("catalog/payload/engines/packs.json").read_text(encoding="utf-8"))
    packs = {key: Path("packs") / f"Rile-{PACK_VERSION}-{key}-x64.7z" for key in NAMES}
    if index != json.loads(Path("packaging/packs.json").read_text(encoding="utf-8")):
        raise RuntimeError("The installer index must match the frozen packs")
    if set(index) != NAMES.keys() or set(packs.values()) != set(Path("packs").glob("*.7z")):
        raise RuntimeError("Release assets do not match the installer")
    for key, path in packs.items():
        if index[key] != {"bytes": path.stat().st_size, "sha256": sha256(path)}:
            raise RuntimeError(f"Invalid pack {key}")
    total = sum(item["bytes"] for item in index.values()) / 1e6
    print("##", link(setup, "Download Rile Setup for Windows x64"))
    print(f"""
**{setup.stat().st_size / 1e6:.1f} MB** for Windows 10 or 11, x64. The installer is unsigned.

**Upgrading from v0.4.1** — Quit Rile from the tray and run Setup in the same folder. Keep the existing installation in place. Rile reuses your installed tools and the .7z files you saved.

### Download and continue

Choose a format as usual. If a tool is missing, Rile shows the name and download size. **Download & convert** installs only the required tools, then continues your conversion with the same settings and destination. **Cancel** leaves the original alone.

### App updates

Future stable releases appear in the tray and inside Rile. Choose **Update & restart** to install the app without downloading the engine packs again. In **Settings → General → Rile updates**, you can check manually or turn off automatic checks.

### Optional engines

These are the original v{PACK_VERSION} packs ({total:.1f} MB combined). Rile v{VERSION} uses them unchanged. For offline installation, save a pack and use **Engines → Install from file…**. Leave it compressed.

| Download | Adds | Size |
| --- | --- | ---: |""")
    for key, path in packs.items():
        label, purpose = NAMES[key]
        print(f"| {link(path, label)} | {purpose} | {index[key]['bytes'] / 1e6:.1f} MB |")
    print(f"""
The previous portable folder stays intact. If you enabled startup there, use **Settings → General → Use this copy**. The {link(sources, 'engine source archive')} is for developers.

<details>
<summary>SHA-256 checksums</summary>

```text""")
    print(sha256(setup), setup.name, sep="  ")
    for key, path in packs.items():
        print(index[key]["sha256"], path.name, sep="  ")
    print("```\n\n</details>")


if __name__ == "__main__":
    main()
