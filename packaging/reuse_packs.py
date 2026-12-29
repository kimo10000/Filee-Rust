"""Build the app-only release from the frozen, published engine set on CI."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from build_setup import HERE, TOOLS, write_cleanup
from engines import download

PACK_VERSION = "0.4.1"
PACK_BASE = f"https://github.com/kimo10000/Rile/releases/download/v{PACK_VERSION}"
PREVIOUS_SETUP = f"Rile-{PACK_VERSION}-Windows-x64-Setup.exe"
PREVIOUS_SHA = "0cf0d0c6517c19c3cff678d97d783926c5f186e8354aaf4de36f843bb186445d"


def previous_installer(folder):
    path = folder / PREVIOUS_SETUP
    download(path, f"{PACK_BASE}/{PREVIOUS_SETUP}", PREVIOUS_SHA)
    return path


def prepare(out):
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted" or os.name != "nt":
        raise RuntimeError("Use a fresh Windows Actions runner")
    packs = out / "packs"
    payload = out / "catalog/payload"
    metadata = payload / "engines"
    metadata.mkdir(parents=True)
    packs.mkdir()
    index = json.loads((HERE / "packs.json").read_text(encoding="utf-8"))
    if set(index) != set(TOOLS):
        raise RuntimeError("Engine list mismatch")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        work = Path(tmp).resolve()
        old = work / "previous"
        installer = previous_installer(work)
        flags = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
        subprocess.run([installer, *flags, f"/DIR={old}"], check=True, timeout=200)
        try:
            original = json.loads((old / "engines/packs.json").read_text(encoding="utf-8"))
            if original != index:
                raise RuntimeError("Engine set changed since the previous installation")
            shutil.copytree(old / "engines/licenses", metadata / "licenses")
            shutil.copy2(old / "rile.ico", payload)
        finally:
            subprocess.run([old / "unins000.exe", *flags], check=True, timeout=200)
        for file in ("ENGINES.txt", "packs.json"):
            shutil.copy2(HERE / file, metadata)
        unpacked = work / "runtime"
        for key, folder in TOOLS.items():
            archive = packs / f"Rile-{PACK_VERSION}-{key}-x64.7z"
            download(archive, f"{PACK_BASE}/{archive.name}", index[key]["sha256"])
            if archive.stat().st_size != index[key]["bytes"]:
                raise RuntimeError(f"Invalid pack length for {key}")
            subprocess.run(["7z", "x", "-y", "-bso0", archive, f"-o{unpacked}"], check=True)
            if not (unpacked / folder).is_dir():
                raise RuntimeError(f"Missing {folder}")
        write_cleanup(unpacked, out / "catalog")
        print("Reused all seven original engine packs without repacking.")


if __name__ == "__main__":
    prepare(Path(sys.argv[1]).resolve())
