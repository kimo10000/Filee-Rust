"""Install and remove the published EXE on a disposable Windows Actions runner."""

import ctypes
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
import winreg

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


def check_install(work):
    dest = work / "Rile installed تحويل"
    shortcut = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Rile.lnk"
    require(registration() is None and not shortcut.exists(), "Expected a clean Windows account")
    with SETUP.open("rb") as exe:
        digest = hashlib.file_digest(exe, "sha256").hexdigest()
    require(digest == SETUP.with_suffix(".exe.sha256").read_text().split()[0], "Wrong EXE digest")
    print(f"Testing {SETUP.name} ({SETUP.stat().st_size:,} bytes), SHA-256 {digest}", flush=True)
    log = work / "install.log"
    try:
        subprocess.run([SETUP, *QUIET, f"/DIR={dest}", f"/LOG={log}"], timeout=780, check=True)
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
    subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                    "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:RILE_LINK);"
                    "if ($s.TargetPath -ne $env:RILE_TARGET -or $s.Arguments -ne '--home') {exit 1}"],
                   env=dict(os.environ, RILE_LINK=str(shortcut), RILE_TARGET=str(app)), check=True)
    sizes(dest)
    version = subprocess.check_output([dest / "rile.exe", "--version"], timeout=30)
    require(VERSION.encode() in version, f"Wrong CLI version {version!r}")
    subprocess.run([ROOT / "tray-test.exe", "--nocapture"], check=True, timeout=90,
                   env=dict(os.environ, RILE_PACKAGED_EXE=str(app)))
    subprocess.run([sys.executable, ROOT / "packaging/check_windows.py", dest], check=True,
                   timeout=900)
    # Uninstall must leave unrelated files alone, including files added after setup.
    unrelated = dest / "personal-test.txt"
    unrelated.write_text("keep", encoding="utf-8")
    subprocess.run([uninstaller, *QUIET], check=True, timeout=420)
    require(not app.exists() and not (dest / "rile.exe").exists(), "Installed binaries remain")
    require(not any((dest / "engines").rglob("*.exe")), "Engine executables remain")
    require(not shortcut.exists() and registration() is None, "Shortcut or registry entry remains")
    require(unrelated.read_text(encoding="utf-8") == "keep", "Unrelated file changed")
    print("EXE installation, shortcut, tray, conversions and uninstall passed.", flush=True)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    require(os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.environ.get("GITHUB_ACTIONS") == "true", "Use a disposable Actions runner")
    with tempfile.TemporaryDirectory(prefix="Rile test ", ignore_cleanup_errors=True) as scratch:
        check_install(Path(scratch))
