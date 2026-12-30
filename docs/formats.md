# Formats and engines

[← Back to README](../README.md)

## Built-in conversions

| Input | Output and limits |
| --- | --- |
| PNG, JPEG, WebP, HEIC/HEIF, AVIF, GIF, BMP, TIFF, ICO, QOI, TGA, PPM, PGM, PAM, farbfeld, HDR | Convert between the listed formats or to PDF. HEIF input uses the primary image and HEIC output uses the HEIC extension. Also reads SVG, SVGZ, DDS and PBM. SVG and SVGZ can be repacked. Raster output uses one frame or layer. EXIF orientation is applied. JPEG and image PDFs use a white background under transparency. |
| PDF | Render selected pages to images, extract a text layer into TXT, DOCX, ODT, EPUB, RTF, Markdown or HTML, merge, reorder, split and export page ranges. Page numbers start at 1. Image-only scans need OCR for text. Encrypted PDFs are unsupported. Rebuilt PDFs can lose bookmarks, forms and document-level metadata. |
| Text, Markdown, HTML, logs and common source files | Text, HTML, basic DOCX, ODT, RTF, single-chapter EPUB, PDF and page images. Markdown tables and headings render in HTML. Text input uses UTF-8. A bundled DejaVu Sans font supports Latin and Arabic. Glyph coverage is limited to that font. |
| DOCX, PPTX, ODT, ODP, HWPX, EPUB | Extract paragraphs and reflow the text into another document or page images. Complex layout, embedded graphics, styles and exact reading order can be lost. |
| CSV, TSV, XLSX, XLS, XLSB, XLSM, ODS | First worksheet to CSV, TSV, XLSX, JSON records, JSON Lines, YAML, TOML, HTML, Markdown, text or simple text PDF. Tables need unique, nonempty headers. CSV fields stay strings. XLSX export writes formula-like text as literal cells. Spreadsheet styles and formulas are not preserved. |
| JSON, JSON Lines, YAML and TOML | Convert structured values between these encodings. An array of objects can become a table. Top-level arrays are wrapped in a rows key for TOML. Some types, including nulls, cannot be represented in TOML. |
| Files and folders | Combine into ZIP, 7z, RAR, TAR or TAR.GZ, or gzip an individual file. Extract and repack ZIP-based archives, 7z, RAR, TAR, TAR.GZ and GZ. Extraction rejects unsafe paths and links and limits output to 4 GiB and 50,000 entries. |

## Optional conversion tools

When a conversion requires a missing engine, Rile shows the file or batch, output format, required tools and total download size. This works from Home, the batch editor, Ctrl + drag and desktop watch folders. A batch asks once for each distinct tool. Built-in routes such as PDF text extraction work without an extra download.

- **Download & convert** installs the listed tools and automatically continues the waiting conversion.
- **Cancel** or **Esc** stops the request without converting the source. An interrupted download can be retried. Completed tools remain installed.
- The interactive Windows CLI asks for confirmation before downloading a missing tool for `rile convert`. For scripts, use `--quiet` or `--json` and install the required tools ahead of time. Unattended CLI watches do not download tools.

<a href="images/on-demand.webp"><img src="images/on-demand.webp" width="480" alt="FFmpeg download prompt with the download size and controls to cancel or continue"></a>

Open **Engines** from Home. Each missing tool has a size and a **Download** button. Rile verifies the size and SHA-256 against the list installed by Setup, then installs the tool in its own directory. No separate installers or PATH changes are needed. **Ready** means the tool is available offline. The tray, Home and running watch folders pick up the new tool automatically. **Cancel** stops the current download and any remaining queue, keeping completed tools.

<a href="images/engines.webp"><img src="images/engines.webp" width="580" alt="Local engines after installing FFmpeg, with the other six optional tools available individually"></a>

**Offline installation** — Click **Manual downloads** or use the links below on another computer. Copy the selected .7z files to your PC. In Rile v0.4.8 choose **Engines → Install from file…** and select a pack without extracting it. The links below intentionally use the original v0.4.1 packs. The same verified files work in v0.4.1 through v0.4.8.

The Windows CLI supports `rile install-engine ffmpeg` and `rile install-engine ffmpeg --from Rile-0.4.1-ffmpeg-x64.7z`. Use `rile engines --json` for all seven IDs. Click **Scan again** if Rile was open while you added a pack through the CLI. See the [engine source archive](https://github.com/kimo10000/Rile/releases/download/v0.4.1/Sources-Rile-0.4.1-Engines.zip), [packaging script](https://github.com/kimo10000/Rile/blob/main/packaging/engines.py) and [engine notices](https://github.com/kimo10000/Rile/blob/main/packaging/ENGINES.txt).

For standalone source builds, Linux, macOS and the smaller developer artifacts, Rile can also discover local executables in a flat `engines` directory, on PATH or in standard installation directories.

| Program | Enables |
| --- | --- |
| [FFmpeg](https://github.com/kimo10000/Rile/releases/download/v0.4.1/Rile-0.4.1-ffmpeg-x64.7z) | Video and audio transcoding, audio extraction, frame sequences, GIF and subtitle conversion. GIF defaults to 12 fps and at most 480 pixels wide. |
| [ImageMagick 7 (magick)](https://github.com/kimo10000/Rile/releases/download/v0.4.1/Rile-0.4.1-magick-x64.7z) | JPEG XL, Photoshop, JPEG 2000, EXR, PCX and camera formats supported by the packaged decoders. |
| [LibreOffice (soffice)](https://github.com/kimo10000/Rile/releases/download/v0.4.1/Rile-0.4.1-libreoffice-x64.7z) | Layout-aware Office exports, older Office formats and slide or page images via PDF. |
| [Pandoc](https://github.com/kimo10000/Rile/releases/download/v0.4.1/Rile-0.4.1-pandoc-x64.7z) | Additional markup, document and e-book routes. Runs in sandbox mode. Some installations restrict template-based exports. |
| [calibre (ebook-convert)](https://github.com/kimo10000/Rile/releases/download/v0.4.1/Rile-0.4.1-calibre-x64.7z) | Additional e-book formats, including MOBI and AZW3. |
| [Poppler (pdftotext)](https://github.com/kimo10000/Rile/releases/download/v0.4.1/Rile-0.4.1-pdftotext-x64.7z) | Enhanced whole-document text extraction. Native extraction remains available without it. |
| [Tesseract](https://github.com/kimo10000/Rile/releases/download/v0.4.1/Rile-0.4.1-tesseract-x64.7z) | Text recognition from supported raster images. The Tesseract pack includes English and Arabic models. |

Use trusted files and up-to-date engines. External applications run with the current user's permissions. Conversion does not sanitize active content. An engine being present does not guarantee every codec, profile or input variant works.
