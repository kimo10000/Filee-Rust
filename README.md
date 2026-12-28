# Filee-Rust

An independent Rust implementation of the local conversion workflow from [KnifeLemon/Filee](https://github.com/KnifeLemon/Filee). Version 0.1.0 shares one conversion library between the native desktop app and the command line. The app processes local files, has no upload service and does not download engines or send telemetry.

![Desktop view of a mixed image batch](assets/desktop.png)

## Run the portable release

**Windows 10 or 11, x64** — Extract the entire ZIP and open `filee-desktop.exe`. Keep `filee.exe` in the same folder. The launcher starts that program without opening a terminal. For PowerShell commands use `.\filee.exe`. These binaries are unsigned. They were cross-compiled from Linux and have not been run on Windows.

**Linux, x86-64** — Extract the tarball and run `./filee` from the extracted folder. The supplied build targets glibc 2.39 or newer. Desktop mode needs X11 or Wayland, an OpenGL driver, and a desktop portal for file dialogs. On a server use the command line. Build from source for older distributions.

## Convert files

1. Drop files in the middle of the wheel or choose **Browse files**. Filee shows compatible targets for the entire queue. Dragging a local file directly onto a wheel segment starts the conversion immediately when the platform reports the pointer position.
2. Select an output on the wheel. Use Tab, the mouse wheel or the arrows for additional pages. The **Convert to** field opens a searchable list. The empty wheel shows example targets.
3. Set **Save to** and **Options**, then press **Convert files** or Ctrl+Enter. On macOS use Cmd+Enter. Ctrl+O or Cmd+O opens the file picker.
4. Click the saved count to reveal the folder. **History** lists the last 60 jobs in the current session, including errors. Closing the app clears that list and resets the controls.

Select PDF with multiple inputs to enable **Merge into one PDF**. Reorder items with the row arrows before merging. **Folder** adds a directory for archiving. To convert all the files inside a directory use the CLI.

On Windows, **Options** contains an experimental Ctrl+drag wheel. Enable it and keep Filee open with an empty queue. Hold Ctrl, drag files in Explorer and release on a format. Dropping in the middle adds them to the main queue. The option resets when Filee closes. Multi-monitor scaling and Explorer drag handling have not been verified on a Windows machine.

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
| PNG, JPEG, WebP, GIF, BMP, TIFF, ICO, QOI, TGA, PPM, PGM, PAM, farbfeld, HDR | Convert between the listed formats or to PDF. Also reads SVG, SVGZ, DDS and PBM. SVG and SVGZ can be repacked. Raster output uses one frame or layer. EXIF orientation is applied. JPEG and image PDFs use a white background under transparency. |
| PDF | Render selected pages to images, extract a text layer into TXT, DOCX, ODT, Markdown or HTML, merge, reorder, split and export page ranges. Page numbers start at 1. Image-only scans need OCR for text. Encrypted PDFs are unsupported. Rebuilt PDFs can lose bookmarks, forms and document-level metadata. |
| Text, Markdown, HTML, logs and common source files | Text, HTML, basic DOCX, ODT and PDF. Markdown tables and headings render in HTML. Text input uses UTF-8. A bundled DejaVu Sans font supports Latin and Arabic. Glyph coverage is limited to that font. |
| DOCX, PPTX, ODT, ODP, HWPX, EPUB | Extract paragraphs and reflow the text into another document. Complex layout, embedded graphics, styles and exact reading order can be lost. |
| CSV, TSV, XLSX, XLS, XLSB, XLSM, ODS | First worksheet to CSV, TSV, XLSX, JSON records, JSON Lines, YAML, TOML, HTML, Markdown, text or simple text PDF. Tables need unique, nonempty headers. CSV fields stay strings. XLSX export writes formula-like text as literal cells. Spreadsheet styles and formulas are not preserved. |
| JSON, JSON Lines, YAML and TOML | Convert structured values between these encodings. An array of objects can become a table. Top-level arrays are wrapped in a rows key for TOML. Some types, including nulls, cannot be represented in TOML. |
| Files and folders | Combine into ZIP, TAR or TAR.GZ, or gzip an individual file. Extract and repack ZIP-based archives, TAR, TAR.GZ and GZ. Extraction rejects unsafe paths and links and limits output to 4 GiB and 50,000 entries. |

## Optional local engines

Open **Engines** to check installed programs or run `filee formats <extension>` to check a specific route. Filee looks for executables in an `engines` folder beside the binary, on PATH and in selected standard installation directories. Choose **Scan again** after adding one. Codec support, templates, fonts and tool-specific security settings depend on the local installation. These tools are not bundled.

| Program | Enables |
| --- | --- |
| FFmpeg | Video and audio transcoding, audio extraction, video stills, GIF and subtitle conversion. GIF defaults to 12 fps and at most 480 pixels wide. |
| ImageMagick 7 (magick) | HEIC, AVIF, JPEG XL, Photoshop and camera formats where the corresponding delegates are installed. |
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

The Linux test suite covers the shared library, CLI, folder watching and simulated desktop input. Native platform file dialogs, Windows gesture delivery and macOS runtime behavior require platform testing. No claim of full upstream parity is made. This release omits upstream installers, engine downloads, cloud features, shell integration, browser URLs, persistent custom profiles, translation packs, visual cropping and signing, legacy HWP, CAD, 3D, GIS and other specialist converters.

## Source and credits

This implementation was written in Rust using [Filee](https://github.com/KnifeLemon/Filee/tree/9b9653ccd1a894c733f452b8b487d6acc26b9ea5) as a behavioral reference. It is an independent project. The Filee MIT notice is retained in LICENSE. The bundled DejaVu font license is in assets/DejaVu-LICENSE.txt. Dependency notices are in THIRD-PARTY-NOTICES.txt.
