"""Build a verified, release-pair-specific Windows update on a disposable runner."""

import ctypes
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from build_setup import (BASE_SHA256, BASE_VERSION, NAME, PATCH_NAME, TOOLS,
                         VERSION, compile_setup, sha256)
from engines import download

QUIET = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]


def base_installer(folder):
    suffix = "Full" if BASE_VERSION == "0.4.3" else "Setup"
    name = f"Rile-{BASE_VERSION}-Windows-x64-{suffix}.exe"
    url = f"https://github.com/kimo10000/Rile/releases/download/v{BASE_VERSION}/{name}"
    download(folder / name, url, BASE_SHA256)
    return folder / name


class DeltaInput(ctypes.Structure):
    _fields_ = [("data", ctypes.c_void_p), ("size", ctypes.c_size_t), ("editable", ctypes.c_int)]


def make_delta(old, new, patch):
    # Use the original msdelta.h file types compatible with Windows 10.
    api = ctypes.WinDLL("msdelta.dll", use_last_error=True)
    text = ctypes.c_wchar_p
    flags = ctypes.c_int64
    create = api.CreateDeltaW
    create.argtypes = [flags, flags, flags, text, text, text, text, DeltaInput,
                       ctypes.c_void_p, ctypes.c_uint32, text]
    apply = api.ApplyDeltaW
    apply.argtypes = [flags, text, text, text]
    test = patch.with_suffix(".check")
    # Evaluate raw and PE-aware compression against the exact installed file.
    for types in ([1, 15] if new.suffix.lower() == ".exe" else [1]):
        candidate = patch.with_suffix(".candidate")
        if not create(types, 0, 0, str(old), str(new), None, None, DeltaInput(),
                      None, 0, str(candidate)):
            print(f"MSDelta mode {types} unavailable, error {ctypes.get_last_error()}")
            candidate.unlink(missing_ok=True)
            continue
        if (apply(0, str(old), str(candidate), str(test)) and sha256(test) == sha256(new)
                and (not patch.exists() or candidate.stat().st_size < patch.stat().st_size)):
            candidate.replace(patch)
        test.unlink(missing_ok=True)
        candidate.unlink(missing_ok=True)
    if not patch.is_file():
        raise RuntimeError(f"Cannot reconstruct {new.name} exactly")


def inventory(root):
    # Enumerate only clean, installer-owned payloads on the build machine.
    result = {}
    for file in sorted(root.rglob("*")):
        if not file.is_file():
            continue
        rel = file.relative_to(root)
        if len(rel.parts) == 1 and file.name.startswith("unins000."):
            continue
        if (rel.parts[0].lower() == "engines" and len(rel.parts) > 1
                and rel.parts[1].lower() in TOOLS.values()):
            raise RuntimeError(f"Engine data cannot be shipped in an update: {rel}")
        if any(char in str(rel) for char in "'\"{};\r\n") or file.is_symlink():
            raise RuntimeError(f"Unexpected installer path {rel}")
        result[rel.as_posix()] = sha256(file)
    return result


def prepare(old, new, stage):
    previous, target = inventory(old), inventory(new)
    removed = previous.keys() - target.keys()
    if removed:
        raise RuntimeError(f"Review obsolete files before creating a patch: {sorted(removed)}")
    inputs, outputs, checks, changes = [], [], [], []
    changed = {}
    for index, (name, digest) in enumerate(target.items()):
        rel = name.replace("/", "\\")
        before = previous.get(name)
        if before:
            checks.append(f"CheckSource('{rel}', '{before}');")
        if before == digest:
            continue
        item = f"rile-{index}"
        src = new / name
        size = src.stat().st_size
        dest = "{app}"
        if "\\" in rel:
            dest += "\\" + rel.rsplit("\\", 1)[0]
        flags = "ignoreversion setntfscompression uninsremovereadonly"
        if before and size >= 4096:
            patch = stage / f"{item}.delta"
            make_delta(old / name, src, patch)
            if patch.stat().st_size < size:
                inputs.append(f'Source: "{patch}"; Flags: dontcopy')
                changes.append(f"StageChange('{rel}', '{item}', '{digest}');")
                outputs.append(f'Source: "{{tmp}}\\{item}.new"; DestDir: "{dest}"; '
                               f'DestName: "{src.name}"; ExternalSize: {size}; '
                               f'Hash: "{digest}"; Flags: external {flags}')
                changed[name] = "delta"
                print(f"Delta {name}: {patch.stat().st_size:,} bytes for {size:,} bytes", flush=True)
                continue
        # New or tiny changed files are more efficient in the solid archive.
        outputs.append(f'Source: "{src}"; DestDir: "{dest}"; Hash: "{digest}"; Flags: {flags}')
        changed[name] = "replace"
        print(f"Changed file {name}: {size:,} bytes", flush=True)
    if not changed:
        raise RuntimeError("No changes to publish")
    for filename, lines in [("files.iss", inputs + outputs), ("stage.iss", checks + changes)]:
        (stage / filename).write_text("\n".join(lines) + "\n", encoding="utf-8-sig")
    print(f"Skipped {len(target)-len(changed)} unchanged payload files.", flush=True)
    return dict(base=BASE_VERSION, version=VERSION, target=target, changed=changed)


def build(catalog, dist):
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted" or os.name != "nt":
        raise RuntimeError("Use a fresh Windows Actions runner")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        stage = Path(tmp).resolve()
        old = stage / "reference"
        subprocess.run([base_installer(stage), *QUIET, f"/DIR={old}"], check=True, timeout=200)
        try:
            report = prepare(old, catalog / "payload", stage)
        finally:
            subprocess.run([old / "unins000.exe", *QUIET], check=True, timeout=200)
        patch = compile_setup(catalog, dist, PATCH_NAME, stage)
    compressed = patch.stat().st_size
    full = (dist / f"{NAME}.exe").stat().st_size
    print(f"Update {BASE_VERSION} to {VERSION}: {compressed:,} bytes, "
          f"{1-compressed/full:.1%} smaller than full Setup ({full:,} bytes).", flush=True)
    if compressed >= full:
        raise RuntimeError("A delta must be smaller than the complete application")
    (dist / "update-report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")


if __name__ == "__main__":
    build(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
