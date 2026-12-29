"""Exercise the extracted Rile ZIP with a new profile and no tools on PATH."""

from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile
import traceback
import zipfile


def set_ocr_utf8(exe, scratch):
    # Tesseract 5.5.6 canonicalizes model paths through the process code page.
    # Request UTF-8 for this executable only, preserving its existing manifest.
    sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
    mt = max(sdk.glob("10.*/x64/mt.exe"))
    original = scratch / "tesseract-original.manifest"
    utf8 = scratch / "tesseract-utf8.manifest"
    utf8.write_text("""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
</assembly>""", encoding="utf-8")
    read = subprocess.run([mt, "-nologo", f"-inputresource:{exe};#1", f"-out:{original}"],
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    print("Tesseract manifest", read.returncode, read.stdout, flush=True)
    if read.returncode == 0:
        print(original.read_bytes()[:1500], flush=True)
    inputs = [original, utf8] if read.returncode == 0 else [utf8]
    subprocess.run([mt, "-nologo", "-manifest", *inputs, f"-outputresource:{exe};#1"], check=True)


def check(root, work):
    cli = root / "rile.exe"
    system = Path(os.environ["SystemRoot"])
    env = dict(os.environ, PATH=os.pathsep.join(map(str, [system / "System32", system])),
               APPDATA=str(work), LOCALAPPDATA=str(work),
               TESSDATA_PREFIX=str(work / "missing"), MAGICK_HOME=str(work / "missing"))

    def run(*args):
        print("Testing", Path(args[0]).name, *args[1:], flush=True)
        result = subprocess.run(args, capture_output=True, cwd=work, env=env, timeout=120)
        if result.returncode:
            raise RuntimeError(f"{result.returncode} {result.stderr.decode('utf-8', 'replace')}")
        return result.stdout

    def convert(source, target, folder):
        dest = work / folder
        run(cli, "convert", source, "--to", target, "-o", dest, "--quiet")
        out = dest / (source.stem + "." + target)
        if not out.is_file() or not out.stat().st_size:
            raise RuntimeError(f"No {out.name} in {dest}")
        return out

    tools = {item["id"]: Path(item["path"]) for item in json.loads(run(cli, "engines", "--json"))["engines"]
             if item["installed"] and item["bundled"]}
    expected = {"ffmpeg", "magick", "libreoffice", "pandoc", "calibre", "pdftotext", "tesseract"}
    if tools.keys() != expected or not all(p.resolve().is_relative_to(root / "engines") for p in tools.values()):
        raise RuntimeError(f"External or missing program: {tools}")

    sample = work / "Rile sample.txt"
    sample.write_text("Portable conversion test\nRile sample document\n", encoding="utf-8")
    png = convert(convert(sample, "pdf", "native"), "png", "raster")
    exe = tools["tesseract"]
    set_ocr_utf8(exe, work)
    source = work / "صورة.png"
    source.write_bytes(png.read_bytes())
    ocr = work / "النتيجة.txt"
    import ctypes, shutil
    def short(path):
        buffer = ctypes.create_unicode_buffer(2048)
        ctypes.windll.kernel32.GetShortPathNameW(str(path), buffer, 2048)
        return buffer.value or str(path)
    datadir = exe.parent / "tessdata"
    temp = work / "tessdata"
    temp.mkdir()
    for file in ("ara.traineddata", "eng.traineddata"):
        shutil.copyfile(datadir / file, temp / file)
    print("Short names",short(exe),short(datadir), short(work), flush=True)
    tasks = [
        ("relative",exe,exe.parent,"./tessdata",False),
        ("relative-env",exe,exe.parent,"tessdata",True),
        ("absolute",exe,exe.parent,temp,False),
        ("temp",exe,work,"./tessdata",False),
        ("temp-env",exe,work,temp,True),
        ("short",exe,short(exe.parent),short(datadir),False),
        ("short-env",exe,work,short(datadir),True),
        ("short-full",short(exe),work,short(datadir),False),
        ("short-cwd",exe,work,short(datadir),False),
        ("plain",exe,work,temp,False),
    ]
    passed=[]
    for label, binary, cwd, models, prefix in tasks:
        args=[binary, "stdin", "stdout", "-l", "eng+ara"]
        settings = env.copy()
        if prefix:
            settings["TESSDATA_PREFIX"] = str(models)
        else:
            settings.pop("TESSDATA_PREFIX", None)
            args.extend(["--tessdata-dir", str(models)])
        with source.open("rb") as image, ocr.open("wb") as stream:
            res=subprocess.run(args, cwd=cwd, stdin=image, stdout=stream, stderr=subprocess.PIPE, timeout=30,env=settings)
        print(label, res.returncode, ocr.read_bytes()[:60], res.stderr[:400], flush=True)
        if "portable" in ocr.read_text(encoding="utf-8").lower():
            passed.append(label)
    print("OCR successes", passed)
    if not passed:
        raise RuntimeError("No successful OCR route")


if __name__ == "__main__":
    # A redirected Windows console may default to a legacy code page.
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    with tempfile.TemporaryDirectory(prefix="Rile check ") as tmp:
        check(Path(sys.argv[1]).resolve(), Path(tmp).resolve())
