# Filee-Rust

Filee converts files locally from the Windows system tray, the batch editor, or the command line. Hold **Ctrl** while dragging a file and release over a format to convert it. Release in the center of the wheel to cancel without opening Home.

**[Download for Windows x64](https://github.com/kimo10000/Filee-Rust/releases/download/v0.2.4/Filee-Rust-0.2.4-Windows-x64-Tray.zip)** · **[Video demo (18 seconds, MP4)](https://raw.githubusercontent.com/kimo10000/Filee-Rust/main/assets/demo/filee-demo.mp4)** · [Screenshots](#screenshots) · [CLI examples](#cli-examples)

<a href="https://raw.githubusercontent.com/kimo10000/Filee-Rust/main/assets/demo/filee-demo.mp4">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/demo/tray.png">
    <img src="assets/demo/tray-preview.gif" width="960" alt="Animated demo of Filee converting Lagoon.png to WebP, then canceling another drag in the center of the wheel. Open the full video.">
  </picture>
</a>

Filee-Rust is an independent Rust port of [KnifeLemon/Filee](https://github.com/KnifeLemon/Filee). It runs without .NET. Version 0.2.4 has no upload service, telemetry or automatic engine downloads.

## Screenshots

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="assets/home.png"><img src="assets/home.png" alt="Home with tray controls, a drop zone and four recent conversions"></a>
      <br><strong>Home</strong> · Open recent results
    </td>
    <td width="50%" valign="top">
      <a href="assets/desktop.png"><img src="assets/desktop.png" alt="Batch editor with three PNGs queued for WebP conversion at 85% quality"></a>
      <br><strong>Batch list</strong> · Set the format and quality
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="assets/picker.png"><img src="assets/picker.png" alt="Home format wheel with WebP highlighted on the first page"></a>
      <br><strong>Format wheel</strong> · Convert a PNG to WebP
    </td>
    <td width="50%" valign="top">
      <a href="assets/demo/crop.png"><img src="assets/demo/crop.png" alt="Crop editor showing the lagoon image, a grid and preset aspect ratios"></a>
      <br><strong>Crop</strong> · Choose the area to keep
    </td>
  </tr>
</table>

## Start Filee

**Windows 10 or 11, x64** — Download the Windows tray ZIP from [Releases](https://github.com/kimo10000/Filee-Rust/releases). Quit any older version using **Quit Filee**. Extract the archive and run **filee-desktop.exe** as a regular user. The portable build is unsigned.

- Filee starts in the **system tray**. Look beside the clock or under the hidden icons arrow. Opening the executable again leaves the running instance in the tray.
- Hold **Ctrl** while dragging a file in Explorer or on the desktop. Release over a format to convert. Left-click the tray icon to open the drop wheel for 20 seconds without a shortcut.
- Release in the center, between formats, or over the blank rim to cancel. Filee stays in the tray and leaves the batch list untouched.
- Right-click the icon for **Ctrl + drag**, **Open Home**, or **Quit Filee**. Closing Home returns to the tray. To edit a batch, open Home from the tray or launch Filee with file arguments.
- Settings, watch folders and history work in the background. **General** reports the current Ctrl state and last drag stage. If no files arrive, try an extracted local file and make sure Filee is running without administrator privileges.
- The tray release contains one executable and does not register for automatic startup. The separate **filee.exe** CLI remains available from the full Windows Actions artifact and from source. Use `filee gui` for an explicit Home request.

**Linux** — Run `./filee` from the extracted folder. The portable x86-64 build targets glibc 2.39 or newer. Desktop mode needs X11 or Wayland, an OpenGL driver, and a desktop portal for file dialogs. Use the Home drop zone on Wayland.

**macOS** — Run `./filee` from a local build or the macOS Actions artifact. Use Option in place of Ctrl for the global drag gesture. On Linux or macOS, after extracting an Actions ZIP, run `chmod +x filee` if needed.

## Drop a file on a format

1. Start Filee. Hold **Ctrl** in Explorer or an X11 file manager, or **Option** in Finder. Start dragging one or more local files. The donut opens near the pointer.
2. Move onto an output format and release. **Tab** switches pages. Scrolling also changes pages when the system sends wheel events to the overlay. **Esc** cancels the gesture.
3. The result is saved beside the original by default. On Windows, the popup shows progress and completion. Only a drop on a visible format starts a conversion. To cancel after hovering over a format, move back to **Cancel** in the center and release.
4. To use the same workflow inside the app, drop files on **Home** or click the drop zone to browse. Click a format to convert. Click the center to open **Batch list**. Press **Esc** to dismiss the picker.

## Batch jobs and settings

- **Batch list** queues files for editing. Use the row arrows to change order. Select PDF with multiple files to merge them. Use **Crop** on a single supported image to draw a crop or choose a centered ratio. **Options** sets image size, rotation, grayscale, PDF range, split size or part count, DPI, output ZIP and file conflicts. Choose **Save to**, then **Convert files** or Ctrl+Enter (Cmd+Enter on macOS).
- **General** enables list collection for Home drops. Collected lists clear on success. Turn off recent history storage to keep records only in memory. **Clear** removes records without touching outputs.
- **Donut toolbar** lets you rearrange formats for each input category by dragging or using the arrows. Only compatible targets are shown during a drop.
- **Presets** saves a named target, quality, dimensions, rotation, grayscale, DPI and destination. Select **Quick** to use it for that format on the donut. Use the same name with `filee convert --preset`. Presets omit batch page ranges, split, merge, ZIP, crop, and replacement of existing files.
- **Watch folders** automatically converts new or changed files after they settle for two seconds. Each watch writes into its own `converted` subfolder and resumes when Filee starts. It leaves the original files in place.
- **Recent conversions** displays thumbnails for supported images. Open the result or reveal its folder. **History** includes errors and individual page outputs.
- Filee saves preferences, watch rules and up to 60 recent jobs locally in `Filee-Rust/settings.json` under the system configuration folder (`%APPDATA%`, `$XDG_CONFIG_HOME` or `~/.config`, or `~/Library/Application Support`).

## CLI examples

```sh
filee gui photo.jpg
filee formats png --json
filee engines
filee presets
filee convert "*.png" --to webp --quality 80 -o converted
filee convert photos --recursive --preset web-small
filee convert a.jpg b.png notes.txt --to pdf --merge
filee convert report.pdf --to png --pages "1-4,8" --dpi 160
filee convert report.pdf --to pdf --pages "odd reverse" --split-every 2
filee convert report.pdf --to pdf --split-parts 3 --zip
filee convert scans --to pdf --merge --sort name
filee convert photo.heic --to avif --quality 85
filee convert notes.txt --to epub
filee convert table.csv --to xlsx
filee convert report.docx --to txt --json
filee convert movie.mp4 --to mp3
filee convert folder notes.txt --to zip
filee convert archive.tar.gz --to extract
filee watch inbox --to pdf --recursive --settle 5
filee help convert
```

By default the output goes next to the source. A collision adds a number starting at `(2)`. Use `--skip` to leave existing results untouched or `--overwrite` to replace existing output files. Batch inputs are protected, including same-format conversions. A temporary directory in the destination holds work in progress. Each completed file is published separately. An interruption can leave already published outputs in place.

`--jobs` accepts 1 to 16 workers, default 2. Use `--keep-dates` to copy the source modification time. A width or height of zero in the desktop options means no limit. The CLI accepts positive pixel limits. Resizing keeps the aspect ratio and never enlarges. Quality 100 selects lossless WebP and lossless RGB embedding for image PDFs.

`convert --json` prints a final report on stdout with per-job completion events on stderr. Add `--quiet` to suppress the events. A combined archive or merged PDF counts as one job. Exit codes are 0 for success or skips, 1 for failed or cancelled jobs, 2 for usage or input errors and 3 for no matching files.

The watcher waits for new or changed files to settle and mirrors subfolders into `converted` or `-o`. It excludes output and originals folders and skips common partial-download names. `--existing` includes current files at launch. `--move-originals` also processes existing files and explicitly moves successfully converted sources to `originals` using hard links. If linking fails or a destination exists, the source remains in place. Stop with Ctrl+C. Watch mode emits line-delimited events with `--json`.

## Built-in conversions

| Input | Output and limits |
| --- | --- |
| PNG, JPEG, WebP, HEIC/HEIF, AVIF, GIF, BMP, TIFF, ICO, QOI, TGA, PPM, PGM, PAM, farbfeld, HDR | Convert between the listed formats or to PDF. HEIF input uses the primary image and HEIC output uses the HEIC extension. Also reads SVG, SVGZ, DDS and PBM. SVG and SVGZ can be repacked. Raster output uses one frame or layer. EXIF orientation is applied. JPEG and image PDFs use a white background under transparency. |
| PDF | Render selected pages to images, extract a text layer into TXT, DOCX, ODT, EPUB, RTF, Markdown or HTML, merge, reorder, split and export page ranges. Page numbers start at 1. Image-only scans need OCR for text. Encrypted PDFs are unsupported. Rebuilt PDFs can lose bookmarks, forms and document-level metadata. |
| Text, Markdown, HTML, logs and common source files | Text, HTML, basic DOCX, ODT, RTF, single-chapter EPUB, PDF and page images. Markdown tables and headings render in HTML. Text input uses UTF-8. A bundled DejaVu Sans font supports Latin and Arabic. Glyph coverage is limited to that font. |
| DOCX, PPTX, ODT, ODP, HWPX, EPUB | Extract paragraphs and reflow the text into another document or page images. Complex layout, embedded graphics, styles and exact reading order can be lost. |
| CSV, TSV, XLSX, XLS, XLSB, XLSM, ODS | First worksheet to CSV, TSV, XLSX, JSON records, JSON Lines, YAML, TOML, HTML, Markdown, text or simple text PDF. Tables need unique, nonempty headers. CSV fields stay strings. XLSX export writes formula-like text as literal cells. Spreadsheet styles and formulas are not preserved. |
| JSON, JSON Lines, YAML and TOML | Convert structured values between these encodings. An array of objects can become a table. Top-level arrays are wrapped in a rows key for TOML. Some types, including nulls, cannot be represented in TOML. |
| Files and folders | Combine into ZIP, TAR or TAR.GZ, or gzip an individual file. Extract and repack ZIP-based archives, TAR, TAR.GZ and GZ. Extraction rejects unsafe paths and links and limits output to 4 GiB and 50,000 entries. |

## Optional local engines

Open **Engines** to check installed programs or run `filee formats <extension>` to check a specific route. Filee looks for executables in an `engines` folder beside the binary, on PATH and in selected standard installation directories. Choose **Scan again** after adding one. Codec support, templates, fonts and tool-specific security settings depend on the local installation. These tools are not bundled.

| Program | Enables |
| --- | --- |
| FFmpeg | Video and audio transcoding, audio extraction, video stills, GIF and subtitle conversion. GIF defaults to 12 fps and at most 480 pixels wide. |
| ImageMagick 7 (magick) | JPEG XL, Photoshop and camera formats where the corresponding delegates are installed. |
| LibreOffice (soffice) | Layout-aware Office exports, older Office formats and slide or page images via PDF. |
| Pandoc | Additional markup, document and e-book routes. Runs in sandbox mode. Some installations restrict template-based exports. |
| calibre (ebook-convert) | Additional e-book formats, including MOBI and AZW3. |
| Poppler (pdftotext) | Enhanced whole-document text extraction. Native extraction remains available without it. |
| Tesseract | Text recognition from supported raster images using the local default language. |

Use trusted files and up-to-date engines. External applications run with the current user's permissions. Conversion does not sanitize active content. An engine being present does not guarantee every codec, profile or input variant works.

## Build and test

Install the current stable Rust toolchain, Cargo, a C compiler for libwebp and standard platform build tools. Windows MSVC builds use the Visual Studio C++ tools. Linux builds use pkg-config and a C toolchain. macOS builds use Xcode command-line tools. The first build fetches dependencies from crates.io.

```sh
cargo build --release --locked
cargo run --release --locked -- gui
cargo run --release --locked -- convert photo.png --to webp
cargo build --release --locked --no-default-features --bin filee
cargo test --release --locked
cargo fmt --all -- --check
cargo clippy --release --locked --all-targets -- -D warnings
```

Use a normal default-feature build for the desktop app. The no-default-features build produces a CLI-only executable with the same name. The repository includes a GitHub Actions build matrix for Windows, Linux and macOS.

The tests cover native conversions, local presets, output protection, watcher behavior, simulated desktop input and cursor-wheel rendering. Windows tests launch the standalone executable twice, check that no windows appear and verify clean exit. They also cover closing to the tray, the native popup with simulated pointer input, the tray callback and a Shell data object passed through the OLE drop target. Tray registration and restart recovery are checked when the session has an Explorer tray. On an interactive GitHub-hosted Windows desktop, a separate test uses a disposable image to exercise Ctrl input, a Windows OLE drag and the resulting conversion. It never sends input on a developer machine. Real Explorer sessions, multiple monitors and file dialogs still need desktop testing.

## Differences from upstream

Windows has a native tray and independent drop window. X11 and macOS use a floating viewport while the app stays open. Wayland uses Home. This version accepts local paths only. Browser URL downloads, automatic engine installation, Explorer context menus, cloud services, translations, signing, camera RAW development, legacy HWP, CAD, 3D and GIS converters are outside this release. Some conversions use text reflow and the optional engines listed above. The format catalog reports which routes are available on this machine.

## Source and credits

This implementation was written in Rust using [Filee](https://github.com/KnifeLemon/Filee/tree/9b9653ccd1a894c733f452b8b487d6acc26b9ea5) as a behavioral reference. It is an independent project. The Filee MIT notice is retained in LICENSE. The bundled DejaVu font license is in assets/DejaVu-LICENSE.txt. Dependency notices are in THIRD-PARTY-NOTICES.txt.
