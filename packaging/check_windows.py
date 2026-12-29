"""Exercise the installed Rile application with a new profile and no tools on PATH."""

from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile
import zipfile


def check(root, work):
    cli = root / "rile.exe"
    system = Path(os.environ["SystemRoot"])
    env = dict(os.environ, PATH=os.pathsep.join(map(str, [system / "System32", system])),
               APPDATA=str(work), LOCALAPPDATA=str(work),
               TESSDATA_PREFIX=str(work / "missing"), MAGICK_HOME=str(work / "missing"))

    def run(*args):
        print("Testing", *args, flush=True)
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
    docx = convert(sample, "docx", "documents")
    pdf = convert(docx, "pdf", "office")
    if not pdf.read_bytes().startswith(b"%PDF"):
        raise RuntimeError("Invalid Office PDF")
    text = convert(pdf, "txt", "text")
    raw = run(tools["pdftotext"], "-enc", "UTF-8", pdf, "-")
    if b"Portable" not in raw or "Portable" not in text.read_text(encoding="utf-8"):
        raise RuntimeError("PDF text was not preserved")
    # Exercise the document, spreadsheet and presentation filters after
    # removing editor-only resources from the headless office package.
    odt = convert(docx, "odt", "office")
    with zipfile.ZipFile(odt) as document:
        if b"Portable" not in document.read("content.xml"):
            raise RuntimeError("Office document text changed")
    table = work / "Inventory.csv"
    table.write_text("Product,Count\nPencil,17\n", encoding="utf-8")
    xlsx = convert(table, "xlsx", "sheets")
    ods = convert(xlsx, "ods", "sheets")
    restored = convert(ods, "csv", "round-trip")
    if "Pencil" not in restored.read_text(encoding="utf-8"):
        raise RuntimeError("Spreadsheet data was not preserved")
    png = convert(convert(sample, "pdf", "native"), "png", "raster")
    # Check the installation directory, the source and the output for
    # accidental use of a legacy Windows code page by the OCR engine.
    scan = work / "صورة.png"
    scan.write_bytes(png.read_bytes())
    ocr = convert(scan, "txt", "نص")
    if "portable" not in ocr.read_text(encoding="utf-8").lower():
        raise RuntimeError(f"OCR did not recover sample text: {ocr.read_bytes()!r}")
    for fmt in ("psd", "jxl", "jp2", "exr", "pcx"):
        image = convert(png, fmt, "images")
        if not convert(image, "png", "from-" + fmt).read_bytes().startswith(b"\x89PNG"):
            raise RuntimeError(f"Invalid {fmt} round trip")
    md = work / "slides.md"
    md.write_text("# Rile\n\nPortable slide test\n", encoding="utf-8")
    convert(md, "rst", "markup")
    slides = convert(md, "pptx", "slides")
    with zipfile.ZipFile(slides) as deck:
        deck.getinfo("ppt/presentation.xml")
    if not convert(slides, "pdf", "slides").read_bytes().startswith(b"%PDF"):
        raise RuntimeError("Invalid presentation PDF")
    book = convert(sample, "epub", "books")
    for fmt in ("mobi", "azw3"):
        if b"BOOKMOBI" not in convert(book, fmt, "books").read_bytes()[:100]:
            raise RuntimeError(f"Invalid {fmt} e-book")
    with zipfile.ZipFile(convert(book.with_suffix(".mobi"), "epub", "round-trip")) as epub:
        epub.getinfo("META-INF/container.xml")
    clip = work / "silent.mp4"
    run(tools["ffmpeg"], "-nostdin", "-loglevel", "error", "-f", "lavfi", "-i",
        "color=c=blue:s=160x120:r=25", "-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo",
        "-t", "0.6", "-c:v", "libx264", "-c:a", "aac", clip)
    for fmt in ("mp3 wav flac m4a aac ogg opus aiff ac3 eac3 wv tta w64 m4r wma "
                "mp4 webm mkv mov avi m4v flv wmv mpg ogv 3gp ts gif png jpg webp").split():
        convert(clip, fmt, "media")
    subtitles = work / "sample.srt"
    subtitles.write_text("1\n00:00:00,000 --> 00:00:00,500\nExample\n", encoding="utf-8")
    for fmt in ("vtt", "ass", "lrc"):
        convert(subtitles, fmt, "subtitles")
    if sample.read_text(encoding="utf-8").splitlines()[0] != "Portable conversion test":
        raise RuntimeError("Source changed")
    print("All seven packaged tools passed with a system-only PATH.")


if __name__ == "__main__":
    # Redirected Windows consoles may default to a legacy code page.
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    with tempfile.TemporaryDirectory(prefix="Rile check ") as tmp:
        check(Path(sys.argv[1]).resolve(), Path(tmp).resolve())
