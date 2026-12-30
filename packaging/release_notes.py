"""Check the assets against the installed index and print the release page."""

import json
from pathlib import Path
from build_setup import BASE_VERSION, NAME, PATCH_NAME, VERSION, sha256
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
    patch = Path(f"{PATCH_NAME}.exe")
    report = json.loads(Path("update-report.json").read_text(encoding="utf-8"))
    if report["base"] != BASE_VERSION or report["version"] != VERSION:
        raise RuntimeError("Invalid update pair")
    for binary in ("rile.exe", "rile-desktop.exe"):
        if report["target"][binary] != sha256(Path("portable") / binary):
            raise RuntimeError(f"Wrong build in patch report: {binary}")
    full_size = setup.stat().st_size
    patch_size = patch.stat().st_size
    if not 0 < patch_size < full_size:
        raise RuntimeError("Invalid incremental update size")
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
    print("##", link(setup, "Download Rile for Windows x64"))
    print(f"""
**Already on v{BASE_VERSION}?** Open **Home → Check for updates → Update & restart**. Rile downloads **{patch_size / 1e6:.2f} MB** for this update, saving **{1 - patch_size / full_size:.1%}** compared with the full installer. Your engines, settings and history stay in place.

| Your PC | Download | Size |
| --- | --- | ---: |
| Rile v{BASE_VERSION} installed | {link(patch, 'Incremental update')} | {patch_size / 1e6:.2f} MB |
| New install, other version or repair | {link(setup, 'Full installer')} | {full_size / 1e6:.2f} MB |

Download one EXE. For manual installation, quit Rile from the tray and run the matching file in the same location. Both packages are unsigned and support Windows 10 and 11 x64.

### What changed

Open **Settings → General → Startup and tray**.

<img src="https://raw.githubusercontent.com/kimo10000/Rile/v{VERSION}/docs/images/startup.webp" width="515" alt="Another copy is registered. The Fix button switches startup to the current copy.">

- **Check now** shows the launcher status, the Windows startup setting and how this session opened. Compare the approximate Windows boot time with the time Rile started.
- **Fix** can enable a missing entry, switch from a moved or older copy, or restore a quiet tray launch. If Windows disabled Rile, Fix opens **Startup apps** for you to enable it. If the launcher is missing, Fix opens the full installer page.
- **Verify the next sign-in.** After signing in, right-click Rile in the tray and open **Settings**. Look for **Startup command active**. A manual launch can show **Ready for sign-in** without confirming automatic startup.

Startup remains optional. Upgrading leaves existing entries alone. Choose **Fix** on an older entry to turn on launch verification.

[Using Ctrl + drag](https://github.com/kimo10000/Rile#drop-a-file-on-a-format) · [Screenshots](https://github.com/kimo10000/Rile#screenshots)

### Updating from v{BASE_VERSION}

- This update contains changes to {len(report['changed'])} app files. Rile uses your installed files to rebuild the new versions, checks them before replacing anything and leaves unchanged files alone.
- If the installed files no longer match, the patch stops. Use the full installer to repair the app without uninstalling.
- For future updates, Rile shows the savings when a smaller patch matches your version. If there is no matching patch, you see the full download size before deciding.

### Download and convert

Missing a tool? **Download & convert** installs only what the current conversion requires and resumes it automatically.

### Optional engines

These are the original v{PACK_VERSION} packs ({total:.1f} MB combined). Rile v{VERSION} uses them unchanged. For offline installation, save a pack and use **Engines → Install from file…**. Leave it compressed.

| Download | Adds | Size |
| --- | --- | ---: |""")
    for key, path in packs.items():
        label, purpose = NAMES[key]
        print(f"| {link(path, label)} | {purpose} | {index[key]['bytes'] / 1e6:.1f} MB |")
    print(f"""
The previous portable folder stays intact. If you enabled startup there, use **Settings → General → Fix**. The {link(sources, 'engine source archive')} is for developers.

<details>
<summary>SHA-256 checksums</summary>

```text""")
    print(sha256(setup), setup.name, sep="  ")
    print(sha256(patch), patch.name, sep="  ")
    for key, path in packs.items():
        print(index[key]["sha256"], path.name, sep="  ")
    print("```\n\n</details>")


if __name__ == "__main__":
    main()
