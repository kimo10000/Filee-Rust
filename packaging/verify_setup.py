"""Install and remove the published EXE on a disposable Windows Actions runner."""

import ctypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
import winreg

from reuse_packs import PACK_VERSION, previous_installer

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
SETUP = ROOT / f"Rile-{VERSION}-Windows-x64-Setup.exe"
QUIET = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
UNINSTALL = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Kimo10000.Rile_is1"


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def registration():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL) as key:
            return {name: winreg.QueryValueEx(key, name)[0] for name in
                    ("DisplayVersion", "InstallLocation", "UninstallString")}
    except FileNotFoundError:
        return None


def sizes(folder):
    # Logical size and compressed storage can differ on an NTFS volume.
    size = ctypes.WinDLL("kernel32", use_last_error=True).GetCompressedFileSizeW
    size.argtypes = [ctypes.c_wchar_p, ctypes.POINTER(ctypes.c_uint32)]
    size.restype = ctypes.c_uint32
    logical = stored = 0
    for file in folder.rglob("*"):
        if file.is_file():
            logical += file.stat().st_size
            high = ctypes.c_uint32()
            low = size(str(file), ctypes.byref(high))
            if low == 0xffffffff and ctypes.get_last_error():
                raise ctypes.WinError(ctypes.get_last_error())
            stored += low + (high.value << 32)
    print(f"Installed bytes: {logical:,}. Storage reported by Windows: {stored:,}.", flush=True)


def check_engines(dest, work, live):
    cli = dest / "rile.exe"
    folder = dest / "engines"
    index = json.loads((folder / "packs.json").read_text(encoding="utf-8"))
    ids = ["tesseract", "pdftotext", "pandoc", "magick", "ffmpeg", "calibre", "libreoffice"]
    require(set(index) == set(ids), "Unexpected engine list")
    system = Path(os.environ["SystemRoot"])
    env = dict(os.environ, PATH=os.pathsep.join(map(str, [system / "System32", system])),
               APPDATA=str(work), LOCALAPPDATA=str(work))

    def run(*args, check=True):
        p = subprocess.run([cli, *args], env=env, cwd=work, capture_output=True, timeout=600)
        if check and p.returncode:
            raise RuntimeError(p.stderr.decode("utf-8", "replace"))
        return p

    def verify(expected):
        engines = json.loads(run("engines", "--json").stdout)["engines"]
        require({e["id"] for e in engines} == set(ids), "Incomplete engine report")
        for item in engines:
            installed = item["id"] in expected
            require(item["installed"] == installed and item["bundled"] == installed,
                    f"Unexpected engine status: {item}")
            if installed:
                require(Path(item["path"]).resolve().is_relative_to(folder.resolve()),
                        "Engine escaped the installation")
        require(not list(folder.glob(".rile-*")), "Staging directory remains")

    verify([])
    require(not any(folder.rglob("*.exe")), "Found an unrequested engine")
    sample = work / "core.txt"
    sample.write_text("Built-in conversion", encoding="utf-8")
    run("convert", sample, "--to", "pdf")
    require(sample.with_suffix(".pdf").read_bytes().startswith(b"%PDF"), "Core conversion failed")
    verify([])
    print("Built-in conversion passed with zero engines.", flush=True)
    if not live:
        bad = work / "wrong.7z"
        with bad.open("wb") as stream:
            stream.truncate(index["tesseract"]["bytes"])
        result = run("install-engine", "tesseract", "--from", bad, check=False)
        require(result.returncode and b"Verification failed" in result.stderr,
                "Installer did not reject a same-size corrupted pack")
        verify([])
        print("Invalid pack rejected without leaving any files.", flush=True)
    for n, key in enumerate(ids):
        if live:
            for attempt in range(3):
                result = run("install-engine", key, check=False)
                if not result.returncode:
                    break
                print(result.stderr.decode("utf-8", "replace"), flush=True)
                verify(ids[:n])
                if attempt == 2:
                    raise RuntimeError(f"Cannot download {key}")
                time.sleep(10)
        else:
            pack = ROOT / "packs" / f"Rile-{PACK_VERSION}-{key}-x64.7z"
            run("install-engine", key, "--from", pack)
        verify(ids[:n + 1])
        print(f"Verified {'public download' if live else 'offline pack'}: {key}", flush=True)
    sizes(dest)


def snapshot(folder):
    # File identity and timestamps detect replacements even with identical bytes.
    return {str(f.relative_to(folder)): (s.st_ino, s.st_size, s.st_mtime_ns)
            for f in folder.rglob("*") if f.is_file() and len(f.relative_to(folder).parts) > 1
            and f.relative_to(folder).parts[0] != "licenses" and (s := f.stat())}


def check_install(work, live, upgrade):
    dest = work / "Rile installed تحويل"
    shortcut = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Rile.lnk"
    require(registration() is None and not shortcut.exists(), "Expected a clean Windows account")
    with SETUP.open("rb") as exe:
        digest = hashlib.file_digest(exe, "sha256").hexdigest()
    require(digest == SETUP.with_suffix(".exe.sha256").read_text().split()[0], "Wrong EXE digest")
    print(f"Testing {SETUP.name} ({SETUP.stat().st_size:,} bytes), SHA-256 {digest}", flush=True)
    log = work / "install.log"
    if upgrade:
        old = previous_installer(work)
        subprocess.run([old, *QUIET, f"/DIR={dest}"], timeout=240, check=True)
        require(registration()["DisplayVersion"] == PACK_VERSION, "Wrong starting version")
        check_engines(dest, work, live)
        before = snapshot(dest / "engines")
        require(before, "Upgrade must start with installed tools")
    try:
        if upgrade and live:
            host = dest / "upgrade-test.exe"
            shutil.copy2(ROOT / "engine-test.exe", host)
            subprocess.run([host, "hosted_install_public_update", "--nocapture"],
                           timeout=420, check=True, env=dict(os.environ, RILE_TEST_UPGRADE="yes"))
            host.unlink()
        else:
            mode = ["/RILEUPDATE=1", "/NOLAUNCH=1", "/NOCLOSEAPPLICATIONS"] if upgrade else []
            subprocess.run([SETUP, *QUIET, *mode, f"/DIR={dest}", f"/LOG={log}"], timeout=780, check=True)
    except Exception:
        if log.is_file():
            print(log.read_text(encoding="utf-8", errors="replace")[-2400:])
        raise
    app = dest / "rile-desktop.exe"
    reg = registration()
    require(reg and reg["DisplayVersion"] == VERSION, "Missing Windows uninstall entry")
    require(Path(reg["InstallLocation"]).resolve() == dest.resolve(), "Incorrect install path")
    uninstaller = Path(reg["UninstallString"].strip('"'))
    require(uninstaller.is_file() and uninstaller.parent.resolve() == dest.resolve(),
            "Incorrect uninstall command")
    require(shortcut.is_file() and (dest / "rile.ico").is_file(), "Missing shortcut or icon")
    # Shell links expand 8.3 aliases such as RUNNER~1. Compare the actual
    # Windows file identity, including when the two Unicode paths differ.
    link = json.loads(subprocess.check_output([
        "pwsh.exe", "-NoProfile", "-NonInteractive", "-Command",
        "$shell = New-Object -ComObject Shell.Application;"
        "$s = $shell.NameSpace((Split-Path $env:RILE_LINK)).ParseName('Rile.lnk').GetLink;"
        "@{target=$s.Path; arguments=$s.Arguments} | ConvertTo-Json -Compress -EscapeHandling EscapeNonAscii"
    ], env=dict(os.environ, RILE_LINK=str(shortcut)), timeout=45))
    print(f"Shortcut: {link} for {app}", flush=True)
    require(Path(link["target"]).samefile(app) and link["arguments"] == "--home",
            "Incorrect shortcut target or arguments")
    sizes(dest)
    version = subprocess.check_output([dest / "rile.exe", "--version"], timeout=30)
    require(VERSION.encode() in version, f"Wrong CLI version {version!r}")
    subprocess.run([ROOT / "tray-test.exe", "--nocapture"], check=True, timeout=90,
                   env=dict(os.environ, RILE_PACKAGED_EXE=str(app)))
    if upgrade:
        require(before == snapshot(dest / "engines"), "Upgrade rewrote installed engine files")
        print(f"Upgraded {PACK_VERSION} to {VERSION}. All {len(before)} engine files unchanged.", flush=True)
    else:
        check_engines(dest, work, live)
    subprocess.run([sys.executable, ROOT / "packaging/check_windows.py", dest], check=True,
                   timeout=900)
    # Uninstall must leave unrelated files alone, including files added after setup.
    unrelated = dest / "personal-test.txt"
    unrelated.write_text("keep", encoding="utf-8")
    custom = dest / "engines/ffmpeg/personal-test.txt"
    custom.write_text("keep", encoding="utf-8")
    subprocess.run([uninstaller, *QUIET], check=True, timeout=420)
    require(not app.exists() and not (dest / "rile.exe").exists(), "Installed binaries remain")
    require(not any((dest / "engines").rglob("*.exe")), "Engine executables remain")
    require(not shortcut.exists() and registration() is None, "Shortcut or registry entry remains")
    require(all(p.read_text(encoding="utf-8") == "keep" for p in (unrelated, custom)),
            "Unrelated file changed")
    print("EXE installation, shortcut, tray, conversions and uninstall passed.", flush=True)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    require(os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.environ.get("GITHUB_ACTIONS") == "true", "Use a disposable Actions runner")
    with tempfile.TemporaryDirectory(prefix="Rile test ", ignore_cleanup_errors=True) as scratch:
        check_install(Path(scratch), "--live" in sys.argv, "--upgrade" in sys.argv)
