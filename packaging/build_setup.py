"""Build a lightweight Inno Setup EXE and optional conversion engine packs."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE if (HERE / "Cargo.toml").is_file() else HERE.parent
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
# v0.4.2 can only request the exact Setup.exe name. Give its updater the
# delta for this transition. Later releases use explicit From-<version> names.
BASE_VERSION = "0.4.7"
BASE_SHA256 = "fb43aa9a2f898f384ae8270ff0826583448bd723e59fb20749358a166fd599b2"
PREFIX = f"Rile-{VERSION}-Windows-x64"
BRIDGE = (BASE_VERSION, VERSION) == ("0.4.2", "0.4.3")
NAME = f"{PREFIX}-Full" if BRIDGE else f"{PREFIX}-Setup"
PATCH_NAME = f"{PREFIX}-Setup" if BRIDGE else f"{PREFIX}-From-{BASE_VERSION}"
OLD_ZIP_BYTES = 1_197_946_619


def footprint(path):
    return sum(f.stat().st_size for f in path.rglob("*") if f.is_file())


def trim(engines):
    # The MSI and ZIP packages can mark data files read-only. Ordinary
    # users must also be able to repair or uninstall the staged copies.
    for path in engines.rglob("*"):
        if path.stat().st_file_attributes & stat.FILE_ATTRIBUTE_READONLY:
            path.chmod(stat.S_IWRITE)
    # Only the helper programs named below are called by Rile. Preserve their
    # DLLs, delegates, fonts, text models, codecs and language data.
    for subdir, command in (("magick", "magick.exe"),
                            ("poppler/Library/bin", "pdftotext.exe"),
                            ("tesseract", "tesseract.exe")):
        folder = engines / subdir
        if not (folder / command).is_file():
            raise RuntimeError(f"Missing {command}")
        for exe in folder.glob("*.exe"):
            if exe.name != command:
                exe.unlink()

    # Rile does not run the calibre editor, grammar checker or web server.
    # Keep the Qt web renderer, its resources, Python and all output plugins.
    for relative in ("calibre/app/resources/langtool", "calibre/app/resources/content-server",
                     "calibre/app/resources/test-data", "calibre/app/resources/editor-help",
                     "poppler/Library/include", "poppler/Library/lib", "ffmpeg/doc",
                     "libreoffice/help", "libreoffice/share/gallery"):
        d = engines / relative
        if d.is_dir():
            shutil.rmtree(d)

    office = engines / "libreoffice"
    # Headless conversion doesn't show a themed toolbar. Keep the default
    # icon set and the complete document filters, templates and page fonts.
    for theme in (office / "share/config").glob("images_*.zip"):
        if not theme.name.startswith("images_colibre"):
            theme.unlink()
    # Preserve hyphenation dictionaries for line wrapping in every language.
    # Spelling suggestions and thesauri are only used during interactive editing.
    for directory in (office / "share/extensions").glob("dict-*"):
        for data in directory.rglob("*"):
            if not data.is_file():
                continue
            name = data.name.lower()
            if (name.endswith(".aff") or
                    (name.endswith(".dic") and "hyph" not in name) or
                    (name.startswith("th_") and name.endswith((".dat", ".idx")))):
                data.unlink()
    # These are translated menus, dialogs, wizards and editor help, not
    # the localized spreadsheet formulas, text filters, or document data.
    ui = {"basctl", "cui", "dba", "dkt", "fps", "pcr", "rpt", "uui", "wiz"}
    for mo in (office / "program/resource").glob("*/LC_MESSAGES/*.mo"):
        if mo.stem in ui and mo.parents[1].name not in {"en", "en-US", "ar"}:
            mo.unlink()


# Use Rile's engine identifiers for release URLs. Packs keep the original
# engine folder as their only top-level directory.
TOOLS = {"ffmpeg": "ffmpeg", "magick": "magick", "libreoffice": "libreoffice",
         "pandoc": "pandoc", "calibre": "calibre", "pdftotext": "poppler",
         "tesseract": "tesseract"}


def sha256(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def stage_packs(engines, out):
    """Create independent downloads. Only the index and notices enter Setup."""
    trim(engines)
    catalog = out / "catalog"
    payload = catalog / "payload"
    metadata = payload / "engines"
    metadata.mkdir(parents=True)
    packs = out / "packs"
    packs.mkdir()
    shutil.copy2(HERE / "ENGINES.txt", metadata)
    shutil.copytree(engines / "licenses", metadata / "licenses")
    subprocess.run([engines / "magick/magick.exe", "-background", "none", "-density", "384",
                    ROOT / "assets/rile.svg", "-define", "icon:auto-resize=256,128,64,48,32,24,16",
                    payload / "rile.ico"], check=True)
    if (payload / "rile.ico").read_bytes()[:4] != b"\x00\x00\x01\x00":
        raise RuntimeError("Invalid Rile icon")
    index = {}
    for key, folder in TOOLS.items():
        archive = packs / f"Rile-{VERSION}-{key}-x64.7z"
        # LZMA2 without executable filters works with the same bounded
        # 7z reader used by Rile for ordinary archive conversions.
        subprocess.run(["7z", "a", "-t7z", "-mx=5", "-m0=LZMA2", "-md=32m",
                        "-ms=128m", "-mf=off", "-bso0", archive, folder],
                       cwd=engines, check=True)
        index[key] = dict(bytes=archive.stat().st_size, sha256=sha256(archive))
        print("Pack", key, index[key], flush=True)
    write_cleanup(engines, catalog)
    (metadata / "packs.json").write_text(json.dumps(index, indent=2), encoding="utf-8")
    print("All packs combined:", sum(pack["bytes"] for pack in index.values()), flush=True)


def write_cleanup(engines, catalog):
    cleanup = []
    for folder in TOOLS.values():
        # Exact filenames only. Never recursively delete a folder that
        # might contain unrelated files added by the user.
        directory = engines / folder
        content = sorted(directory.rglob("*"), key=lambda p: len(p.parts), reverse=True)
        for path in [*content, directory]:
            relative = str(path.relative_to(engines)).replace("{", "{{")
            kind = "dirifempty" if path.is_dir() else "files"
            cleanup.append(f'Type: {kind}; Name: "{{app}}\\engines\\{relative}"')
    (catalog / "cleanup.iss").write_text("\n".join(cleanup) + "\n", encoding="utf-8-sig")


def build(catalog, dist):
    folder = catalog / "payload"
    index = json.loads((folder / "engines/packs.json").read_text(encoding="utf-8"))
    if set(index) != set(TOOLS) or any((folder / "engines" / d).exists() for d in TOOLS.values()):
        raise RuntimeError("Setup must contain the complete index and no engine binaries")
    dist.mkdir(exist_ok=True)
    for source in (ROOT / "LICENSE", ROOT / "THIRD-PARTY-NOTICES.txt",
                   ROOT / "assets/DejaVu-LICENSE.txt", HERE / "START-HERE.txt"):
        shutil.copy2(source, folder)
    for exe in ("rile-desktop.exe", "rile.exe"):
        if not (folder / exe).is_file():
            raise RuntimeError(f"Missing {exe}")
    installer = compile_setup(catalog, dist, NAME)
    size = installer.stat().st_size
    print(f"Full installer: {size:,} bytes. Smaller by {1 - size / OLD_ZIP_BYTES:.1%}.", flush=True)
    if size > 16_000_000 or list(dist.glob("*.bin")):
        raise RuntimeError("Expected one lightweight full installer")


def compile_setup(catalog, dist, name, delta=None):
    env = dict(os.environ, RILE_VERSION=VERSION, RILE_PAYLOAD=str(catalog / "payload"),
               RILE_DIST=str(dist), RILE_NAME=name, RILE_BASE=BASE_VERSION,
               RILE_CLEANUP=str(catalog / "cleanup.iss"),
               RILE_DELTA_FILES=str(delta / "files.iss") if delta else "",
               RILE_DELTA_CODE=str(delta / "stage.iss") if delta else "")
    subprocess.run(["ISCC.exe", "/Q", HERE / "Rile.iss"], check=True, env=env)
    installer = dist / f"{name}.exe"
    installer.with_suffix(".exe.sha256").write_bytes(f"{sha256(installer)}  {installer.name}\n".encode())
    return installer


if __name__ == "__main__":
    build(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
