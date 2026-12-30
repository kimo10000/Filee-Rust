"""Install and remove the published EXE on a disposable Windows Actions runner."""

import ctypes
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import winreg

from build_delta import QUIET, base_installer
from build_setup import BASE_VERSION, NAME, PATCH_NAME, ROOT, VERSION, sha256
from reuse_packs import PACK_VERSION

SETUP = ROOT / f"{NAME}.exe"
PATCH = ROOT / f"{PATCH_NAME}.exe"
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


RUN = r"Software\Microsoft\Windows\CurrentVersion\Run"


VERB = r"Software\Classes\*\shell\Rile.Convert"
CLASS_ID = "{5D72D13F-719D-44C0-B2A2-B27D0C2D570C}"
SERVER = rf"Software\Classes\CLSID\{CLASS_ID}"


def check_explorer(folder=None):
    def read(path, name=""):
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as key:
            value, kind = winreg.QueryValueEx(key, name)
            require(kind == winreg.REG_SZ, f"Unexpected Explorer value type in {path}")
            return value

    if folder is None:
        for path in (VERB, SERVER):
            try:
                with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path):
                    raise RuntimeError(f"Unexpected Explorer registration at {path}")
            except FileNotFoundError:
                pass
        return
    require(read(VERB) == "Convert with Rile", "Wrong Explorer verb")
    require(read(VERB, "MultiSelectModel") == "Player", "Expected one batch per selection")
    require(read(VERB, "Icon") == f'"{folder / "rile.ico"}"', "Wrong Explorer icon")
    require(read(VERB + r"\DropTarget", "CLSID") == CLASS_ID, "Wrong Explorer class")
    require(read(SERVER + r"\LocalServer32") == legacy_command(folder) + " --explorer",
            "Wrong Explorer launcher or arguments")
    print("Per-user Explorer verb, icon and multi-file handler verified.", flush=True)


def startup_value():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN) as key:
            return winreg.QueryValueEx(key, "Rile")
    except FileNotFoundError:
        return None


def legacy_command(folder):
    return f'"{folder / "rile-desktop.exe"}"'


def seed_legacy_startup(folder):
    # Only the disposable hosted test account may exercise Setup's real
    # per-user upgrade path. Never replace an existing startup command.
    require(os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.environ.get("GITHUB_ACTIONS") == "true", "Use a disposable Actions runner")
    require(startup_value() is None and (folder / "rile-desktop.exe").is_file(),
            "Expected an installed launcher with startup off")
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, RUN) as key:
        winreg.SetValueEx(key, "Rile", 0, winreg.REG_SZ, legacy_command(folder))


def require_migration(folder):
    expected = legacy_command(folder) + " --startup"
    require(startup_value() == (expected, winreg.REG_SZ), "Startup command was not upgraded")
    print("Enabled legacy startup migrated automatically before opening Home.", flush=True)


def check_full_startup(work, setup):
    """Exercise a manual full upgrade, including an account with startup off."""
    require(os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.environ.get("GITHUB_ACTIONS") == "true", "Use a disposable Actions runner")
    require(registration() is None and startup_value() is None, "Expected a clean test account")
    check_explorer()
    old = base_installer(work)
    for enabled in [False, True]:
        dest = work / f"Rile full upgrade {enabled} تحويل"
        subprocess.run([old, *QUIET, f"/DIR={dest}"], timeout=240, check=True)
        require(registration()["DisplayVersion"] == BASE_VERSION, "Wrong original version")
        if enabled:
            seed_legacy_startup(dest)
        subprocess.run([setup, *QUIET, f"/DIR={dest}"], timeout=300, check=True)
        require(registration()["DisplayVersion"] == VERSION, "Wrong upgrade version")
        check_explorer(dest)
        if enabled:
            require_migration(dest)
        else:
            require(startup_value() is None, "Full upgrade turned startup on")
            print("Full upgrade kept startup off.", flush=True)
        uninstall = Path(registration()["UninstallString"].strip('"'))
        require(uninstall.parent.resolve() == dest.resolve(), "Incorrect uninstall path")
        subprocess.run([uninstall, *QUIET], timeout=240, check=True)
        require(registration() is None and startup_value() is None, "Uninstall left a startup entry")
        check_explorer()


def check_startup(app, version):
    print(f"Checking Start with Windows for the installed v{version} launcher.", flush=True)
    if version == BASE_VERSION:
        # Check that the previous launcher can still start without arguments.
        subprocess.run([ROOT / "tray-test.exe", "--nocapture"], check=True, timeout=90,
                       env=dict(os.environ, RILE_PACKAGED_EXE=str(app)))
        return
    # Exercise the checkbox, Check now and Fix against disposable registry keys.
    # Run the repaired command twice against the installed launcher.
    startup = subprocess.run(
        [ROOT / "engine-test.exe", "startup_checkbox_controls_the_tray_launcher", "--nocapture"],
        timeout=90, stdout=subprocess.PIPE, env=dict(os.environ, RILE_TEST_STARTUP=str(app)),
    )
    print(startup.stdout.decode("utf-8", "replace"), flush=True)
    startup.check_returncode()
    require(b"Registered launcher opened in tray" in startup.stdout, "Missing startup or tray test")
    require(b"Check now found a stale path and Fix restored the startup command" in startup.stdout,
            "Missing startup repair test")


def check_install(work, live, upgrade):
    dest = work / "Rile installed تحويل"
    shortcut = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Rile.lnk"
    require(registration() is None and not shortcut.exists() and startup_value() is None,
            "Expected a clean Windows account")
    check_explorer()
    report = json.loads((ROOT / "update-report.json").read_text(encoding="utf-8"))
    require(report["base"] == BASE_VERSION and report["version"] == VERSION,
            "Update report targets the wrong release")
    require(PATCH.stat().st_size < SETUP.stat().st_size, "Patch is no smaller than Setup")
    for exe in (PATCH, SETUP):
        digest = sha256(exe)
        require(digest == exe.with_suffix(".exe.sha256").read_text().split()[0], "Wrong EXE digest")
        print(f"Testing {exe.name} ({exe.stat().st_size:,} bytes), SHA-256 {digest}", flush=True)
    log = work / "install.log"
    mode = ["/RILEUPDATE=1", "/NOLAUNCH=1", "/NOCLOSEAPPLICATIONS"]
    if upgrade:
        old = base_installer(work)
        subprocess.run([old, *QUIET, f"/DIR={dest}"], timeout=240, check=True)
        require(registration()["DisplayVersion"] == BASE_VERSION, "Wrong starting version")
        check_startup(dest / "rile-desktop.exe", BASE_VERSION)
        seed_legacy_startup(dest)
        if not live:
            # An incompatible source must fail before the first replacement.
            victim = dest / "rile.exe"
            saved = work / "original.exe"
            victim.rename(saved)
            try:
                victim.write_bytes(b"invalid test base")
                original = {name: sha256(dest / name) for name in report["target"]
                            if (dest / name).is_file()}
                rejected = subprocess.run([PATCH, *QUIET, *mode, f"/DIR={dest}", f"/LOG={log}"],
                                          timeout=120)
                require(rejected.returncode and registration()["DisplayVersion"] == BASE_VERSION,
                        "The patch accepted a different base")
                require(all(sha256(dest / name) == digest for name, digest in original.items()),
                        "A failed update replaced installed files")
                require(startup_value() == (legacy_command(dest), winreg.REG_SZ),
                        "Failed upgrade changed the startup command")
                check_explorer()
                print("Damaged base rejected without changing files or startup.", flush=True)
            finally:
                saved.replace(victim)
        check_engines(dest, work, live)
        unchanged = {}
        for name in report["target"].keys() - report["changed"].keys():
            stat = (dest / name).stat()
            unchanged[name] = (stat.st_ino, stat.st_mtime_ns)
        before = snapshot(dest / "engines")
        require(before, "Upgrade must start with installed tools")
    try:
        if upgrade and live:
            host = dest / "upgrade-test.exe"
            shutil.copy2(ROOT / "engine-test.exe", host)
            subprocess.run([host, "hosted_install_public_update", "--nocapture"],
                           timeout=420, check=True, env=dict(os.environ, RILE_TEST_UPGRADE="yes",
                                                         RILE_TEST_BASE=BASE_VERSION,
                                                         RILE_TEST_PATCH_SHA256=sha256(PATCH)))
            host.unlink()
        else:
            command = [PATCH, *QUIET, *mode] if upgrade else [SETUP, *QUIET]
            subprocess.run([*command, f"/DIR={dest}", f"/LOG={log}"], timeout=780, check=True)
    except Exception:
        if log.is_file():
            print(log.read_text(encoding="utf-8", errors="replace")[-2400:])
        raise
    check_explorer(dest)
    if upgrade:
        require_migration(dest)
    else:
        require(startup_value() is None, "Fresh install enabled startup")
        print("Fresh install kept startup off.", flush=True)
    for name, expected in report["target"].items():
        require(sha256(dest / name) == expected, f"Wrong installed content: {name}")
    print(f"All {len(report['target'])} application files match the full build.", flush=True)
    if upgrade:
        for name, signature in unchanged.items():
            stat = (dest / name).stat()
            require((stat.st_ino, stat.st_mtime_ns) == signature, f"Unnecessary write: {name}")
        print(f"Retained {len(unchanged)} unchanged application files. "
              f"Updated only {report['changed']}.", flush=True)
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
    check_startup(app, VERSION)
    if upgrade:
        require(before == snapshot(dest / "engines"), "Upgrade rewrote installed engine files")
        print(f"Upgraded {BASE_VERSION} to {VERSION}. All {len(before)} engine files unchanged.", flush=True)
    else:
        check_engines(dest, work, live)
    # Exercise the actual Windows drop target with the installed FFmpeg.
    progress = subprocess.run(
        [ROOT / "engine-test.exe", "hosted_mp3_progress_closes_on_publication", "--nocapture"],
        timeout=120, stdout=subprocess.PIPE,
        env=dict(os.environ, RILE_TEST_FFMPEG=str(dest / "engines/ffmpeg/bin/ffmpeg.exe")),
    )
    print(progress.stdout.decode("utf-8", "replace"), flush=True)
    progress.check_returncode()
    require(b"Cancel click to worker exit and cleanup" in progress.stdout, "Missing MP3 cancel test")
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
    require(startup_value() is None, "Uninstall left a startup entry")
    check_explorer()
    require(all(p.read_text(encoding="utf-8") == "keep" for p in (unrelated, custom)),
            "Unrelated file changed")
    print("EXE installation, shortcut, tray, conversions and uninstall passed.", flush=True)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    require(os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.environ.get("GITHUB_ACTIONS") == "true", "Use a disposable Actions runner")
    with tempfile.TemporaryDirectory(prefix="Rile test ", ignore_cleanup_errors=True) as scratch:
        if "--upgrade" not in sys.argv:
            check_full_startup(Path(scratch), SETUP)
        check_install(Path(scratch), "--live" in sys.argv, "--upgrade" in sys.argv)
