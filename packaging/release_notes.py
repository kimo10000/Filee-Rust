"""Check the assets against the installed index and print the release page."""

import json
from pathlib import Path
from build_setup import NAME, VERSION, sha256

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
    return f"[{label}]({BASE}/{asset.name})"


def main():
    setup = Path(f"{NAME}.exe")
    sources = Path(f"Sources-Rile-{VERSION}-Engines.zip")
    index = json.loads(Path("catalog/payload/engines/packs.json").read_text(encoding="utf-8"))
    packs = {key: Path("packs") / f"Rile-{VERSION}-{key}-x64.7z" for key in NAMES}
    if set(index) != NAMES.keys() or set(packs.values()) != set(Path("packs").glob("*.7z")):
        raise RuntimeError("Release assets do not match the installer")
    for key, path in packs.items():
        if index[key] != {"bytes": path.stat().st_size, "sha256": sha256(path)}:
            raise RuntimeError(f"Invalid pack {key}")
    total = sum(item["bytes"] for item in index.values()) / 1e6
    print("##", link(setup, "Download Rile Setup for Windows x64"))
    print(f"""
**{setup.stat().st_size / 1e6:.1f} MB** for the app and built-in conversions. Windows 10 or 11, x64. The installer is unsigned.

1. Quit any older copy from the tray and run Setup. Choose **Open Rile and choose optional engines** on the last page.
2. Click **Download** beside a tool or **Download all** ({total:.1f} MB). Close the panel to skip everything. You can reopen **Engines** from Home at any time.
3. When a tool says **Ready**, use it immediately. Each download is checked and installed by Rile. Conversions stay on your computer and work offline.

### Optional downloads

To install from a file, click a link below, then choose **Engines → Install from file…** in Rile v{VERSION} and select the saved pack. Leave it compressed.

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
    print(sha256(sources), sources.name, sep="  ")
    print("```\n\n</details>")


if __name__ == "__main__":
    main()
