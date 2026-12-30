# Rile

Convert files on your PC from the Windows tray, the batch editor or the command line. Hold **Ctrl** while dragging a file, then release over the format you want.

**[Download Rile v0.4.7 for Windows x64](https://github.com/kimo10000/Rile/releases/download/v0.4.7/Rile-0.4.7-Windows-x64-Setup.exe)** · [Updating Rile](#updating-rile) · [Optional engines](#optional-conversion-tools) · [CLI examples](#cli-examples) · [Video demo](assets/demo/rile-demo.mp4?raw=1)

### New in v0.4.7

**Check and fix Windows startup** in **Settings → General → Startup and tray**. Choose **Check now** to see which copy is registered and how Rile opened. If a repair is available, the panel explains what **Fix** will do.

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/images/startup.webp"><img src="docs/images/startup.webp" alt="Dark theme. Another copy is registered. Check now and Fix are visible."></a>
      <br><strong>Before repair</strong> · Fix switches to the current copy.
    </td>
    <td width="50%" valign="top">
      <a href="docs/images/ready.webp"><img src="docs/images/ready.webp" alt="Light theme. The entry is ready for sign-in after repair."></a>
      <br><strong>After repair</strong> · Verify the next launch from the tray.
    </td>
  </tr>
</table>

[Check Windows startup](#check-windows-startup) explains each status and how to verify it after a restart.

**Already on v0.4.6?** Use **Home → Check for updates → Update & restart** for the smaller download. Installed engines stay in place.

### New in v0.4.6

<table>
  <tr>
    <td width="215" align="center">
      <img src="docs/images/progress.png" width="184" alt="Rile converting a WAV to MP3 at 31% with a Cancel button">
    </td>
    <td>
      <p><strong>Track conversion progress.</strong> For audio and video, Rile measures the media time processed. Each job in a batch has equal weight. The ring spins when a percentage is unavailable. Conversions under 300 ms skip the circle.</p>
      <p><strong>Click Cancel</strong> to stop the drop, including queued files. Rile discards unfinished output and keeps originals and completed files.</p>
      <p><strong>Press Esc</strong> to hide the circle and let the job finish. Find the results in <strong>Home → Recent conversions</strong> or <strong>History</strong>.</p>
    </td>
  </tr>
</table>

### New in v0.4.4

**Choose the frames you want.** Drop a video on JPG, PNG or WebP. Preview a timestamp, save every frame, or sample at a time or frame interval. Rile estimates the count and space needed before you start.

**Manage the files Rile created.** Use the trash icon beside a result or select several outputs in **History**. Confirm the list before moving them to the Recycle Bin. **Remove from history** keeps the files on disk.

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/images/frames.webp"><img src="docs/images/frames.webp" alt="Video preview, interval, resolution, quality, frame count and size estimate"></a>
      <br><strong>Extract frames</strong> · Choose an interval and preview the first image
    </td>
    <td width="50%" valign="top">
      <a href="docs/images/history.webp"><img src="docs/images/history.webp" alt="Conversion history with two selected outputs and a separate Remove from history action"></a>
      <br><strong>History</strong> · Select outputs to recycle
    </td>
  </tr>
</table>

<a href="assets/demo/rile-demo.mp4?raw=1">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/demo/tray.png">
    <img src="assets/demo/tray-preview.gif" width="960" alt="Animated demo of Rile converting Lagoon.png to WebP, then canceling another drag in the center of the wheel. Open the full video.">
  </picture>
</a>

Rile is written in Rust. You do not need to install Python, .NET or 7-Zip. Your files stay on your device. Rile checks GitHub for updates by default. It asks before downloading an update or a missing engine.

## Screenshots

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/images/home.webp"><img src="docs/images/home.webp" alt="Home with recent results, Open, Show in folder and trash controls"></a>
      <br><strong>Home</strong> · Open, locate or recycle results
    </td>
    <td width="50%" valign="top">
      <a href="docs/images/wheel.webp"><img src="docs/images/wheel.webp" alt="Video conversion wheel and frame extraction controls in the batch editor"></a>
      <br><strong>Batch list</strong> · Choose a compatible action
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

## Start Rile

**Windows 10 or 11, x64** — Quit any previous copy from its tray menu. Run [Rile-0.4.7-Windows-x64-Setup.exe](https://github.com/kimo10000/Rile/releases/download/v0.4.7/Rile-0.4.7-Windows-x64-Setup.exe). Setup installs the desktop app and command line for your account without administrator rights. The installer is unsigned.

- Open Rile from the last page of Setup. [Built-in conversions](#built-in-conversions) work immediately offline. You can wait for a prompt or open **Engines** to add tools ahead of time.
- Launch **Rile** from the **Start menu** to open Home. Its tray icon appears beside the clock or under the hidden icons arrow. Click the tray icon to open or restore **Home**. Use **Ctrl+O** to browse for files. Running `rile-desktop.exe` directly without arguments starts quietly in the tray. The shortcut uses `--home` to open or restore the app.
- To start in the tray at sign-in, enable **Settings → General → Start with Windows**. See [Check Windows startup](#check-windows-startup) to verify a launch or repair an old entry.
- Hold **Ctrl** while dragging a file in Explorer or on the desktop. Release over a format to convert. For a drag without Ctrl, right-click the icon and choose **Show drop wheel**. The drop prompt waits for 20 seconds.
- Once the file reaches Rile, release in the center, between formats or outside the wheel to cancel. The canceled drag cannot drop through to Explorer and create a copy. **Esc** also cancels. Ordinary Ctrl clicks and keyboard shortcuts still work. Turn off **Ctrl + drag** in the tray menu for native Explorer copy drags everywhere.
- Right-click the icon for **Ctrl + drag**, **Open Home**, **Settings**, or **Quit Rile**. Closing Home returns to the tray. To edit a batch, open Home from the tray or launch Rile with file arguments.
- Settings, watch folders and history work in the background. **Settings → General** reports the current Ctrl state and last drag stage. If no files arrive, try an extracted local file and make sure Rile is running without administrator privileges.
- The default installation folder is `%LOCALAPPDATA%\Programs\Rile`. Run **rile.exe** there for the command line.
- Run Setup again to repair missing files. To uninstall, quit the tray app and remove Rile from **Windows Settings → Apps**. Preferences and history stay in your user profile.

## Updating Rile

Rile checks GitHub for stable releases at startup and every six hours. Click the tray notification or **Update available** in Home. You can also check manually under **Settings → General → Rile updates**.

1. Finish active conversions and clear the batch list.
2. Review the download size and choose **Update & restart**. Rile verifies the download, closes, installs the changes in the same folder and reopens.
3. Keep using your installed engines, preferences and saved history. No engine downloads are part of the app update.

**Which file do I need?**

| Current installation | How to install v0.4.7 |
| --- | --- |
| v0.4.6 | Use the update button. For an offline upgrade, quit Rile and run the [incremental update](https://github.com/kimo10000/Rile/releases/download/v0.4.7/Rile-0.4.7-Windows-x64-From-0.4.6.exe). |
| v0.4.5 or earlier, a new PC, or a damaged installation | Quit any running copy and use the [full installer](https://github.com/kimo10000/Rile/releases/download/v0.4.7/Rile-0.4.7-Windows-x64-Setup.exe). Install over an existing Setup installation to keep its engines. |

**Download only one EXE.** Choose the file ending in `-From-0.4.6.exe` for a matching v0.4.6 installation. The `-Setup.exe` file installs the complete app.

An incremental update skips identical files and sends binary differences for large changed files. Setup checks the original files and rebuilds the new files in a temporary folder. If their SHA-256 hashes do not match the release, the update stops before replacing anything. Use the full installer for repairs. Uninstalling first removes your installed engines.

Starting with v0.4.3, Rile shows how much you save when a smaller patch matches your installed version. If no compatible patch is available, the update window shows the full download size for approval. You can disable automatic checks by clearing **Check GitHub automatically every six hours**. **Check now** still works.

### Personalize Rile

Right-click the tray icon and choose **Settings**, or open **Settings** in the Home sidebar.

| Tab | Options |
| --- | --- |
| General | Enable **Start with Windows** to launch in the tray when you sign in. This is off by default and applies only to your Windows account. You can also manage updates, Ctrl + drag, batch collection and history. |
| Appearance | Choose a light or dark theme and one of six accent colors. The preview and Ctrl wheel reflect the selected color. |
| Saving | Choose **Next to the original file** or **In a selected folder**. This applies to quick drops and new batches. A preset can specify a different destination. **Save to** in the editor changes only the current batch. Watch folders keep their own output location. |

### Check Windows startup

Open **Settings → General** and click **Check now**. The panel shows when this copy of Rile started, how it was launched and the approximate Windows boot time. Checking leaves your startup settings unchanged.

| Status | What it means |
| --- | --- |
| Off | Startup is optional. Select **Start with Windows** or **Fix** to enable it for your account. |
| Another copy is registered · Startup opens Home | **Fix** points your startup entry to this copy and opens it quietly in the tray. |
| Older startup entry | Rile still accepts the older tray command. **Fix** adds a sign-in argument so Rile can identify future launches. |
| Disabled in Windows · Check Windows permission | **Fix** opens **Windows Startup apps**. Enable Rile there, then return and click **Check now**. |
| Launcher missing | **Fix** opens the release page. Run the full installer over your current installation. |
| Ready for sign-in | The entry is configured. The current session did not use the sign-in command. |
| Startup command active | This running copy matches the registered sign-in command. |

**Test after a restart.** Sign in and wait for the tray icon beside the clock or under the hidden icons arrow. Right-click it and choose **Settings**. Look for **Startup command active**. Opening Rile manually first can prevent a reliable test. The times are for comparison only.

Rile checks startup again when you return from Windows Settings. It leaves unrecognized commands, other applications and Windows approval settings untouched. Clear **Start with Windows** to remove Rile’s sign-in entry.

<details>
  <summary>View the startup controls, appearance and saving options</summary>
  <img src="docs/images/startup.webp" width="540" alt="General tab with the startup check and Fix button">
  <img src="assets/demo/appearance.png" width="900" alt="Appearance tab with dark theme, six accent colors and a live preview">
  <img src="assets/demo/saving.png" width="900" alt="Saving tab with the original folder selected and a button to choose another folder">
</details>

### 7z and RAR

Drop files or a folder on **7Z** or **RAR** to create an archive. Drop one archive on **Extract** to unpack it, or choose another archive format to repack its contents. Use **Tab** to reach additional formats. All three actions work offline without installing 7-Zip or WinRAR.

Use single-volume archives without passwords. The 7z and RAR readers limit decoder dictionaries to 256 MiB. Rile normally writes compressed RAR5. If a selection contains a zero-byte file, it writes an uncompressed RAR4 archive so readers that reject empty RAR5 members can still open it.

### Linux and macOS

**Linux** — Run `./rile` from the extracted folder. The portable x86-64 build targets glibc 2.39 or newer. Desktop mode needs X11 or Wayland, an OpenGL driver, and a desktop portal for file dialogs. Use the Home drop zone on Wayland.

**macOS** — Run `./rile` from a local build or the macOS Actions artifact. Use Option in place of Ctrl for the global drag gesture. On Linux or macOS, after extracting an Actions ZIP, run `chmod +x rile` if needed.

## Drop a file on a format

1. Start Rile. Hold **Ctrl** in Explorer or an X11 file manager, or **Option** in Finder. Start dragging one or more local files. The donut opens near the pointer.
2. Move onto an output format and release. **Tab** switches pages. Scrolling also changes pages when the system sends wheel events to the overlay. **Esc** cancels the gesture.
3. To abandon the drag, release over **Cancel** in the center. After conversion starts, click **Cancel** on the progress circle to stop the job or press **Esc** to let it finish in the background. The circle appears after 300 ms and closes when the last result is ready. Rile saves results beside the originals by default.
4. To use the same workflow inside the app, drop files on **Home** or click the drop zone to browse. Click a format to convert. Click the center to open **Batch list**. Press **Esc** to dismiss the picker.

## Choose a conversion

Rile prioritizes common outputs for the selected file type. Hover a target to see the operation. A mixed batch shows only targets that work for every selected input. Your custom toolbar order still takes priority.

| Input | Common actions |
| --- | --- |
| Video | Transcode or compress video, make a GIF, extract frames, or export an available audio or text subtitle track |
| Audio | Change audio formats or adjust the bitrate of supported lossy formats |
| Image | Convert, resize, create a PDF or recognize text with OCR |
| PDF | Export page images, extract text or rebuild selected pages |
| Document or spreadsheet | Save a document as PDF, render pages, or export table data to CSV, XLSX or JSON |
| Archive | Extract the contents, repack a single archive, or compress several files together |

### Export video frames

1. Choose **PNG**, **JPG** or **WebP** for a video. If FFmpeg is missing, use **Download & convert** to install it and continue. The picker opens from Home, Batch, Ctrl-drag and desktop watches.
2. Choose **Single frame** and set the timestamp for one image. For a sequence, choose **All frames**, **Every N seconds** or **Every N frames**. Start is inclusive. Enable **End** for an exclusive cutoff.
3. Set maximum dimensions. Auto preserves the source dimensions within the other limit. JPG and WebP use the quality slider. PNG stays lossless.
4. Review the preview, estimated count and size. The estimate uses the preview image and reported frame rate. Variable frame rates and scene changes can affect it. In a batch, the first video supplies the preview and the same settings apply to each video.
5. Choose **Save frame** or **Extract frames**. A single still uses the video name. A sequence goes into a new folder such as `Tour_frames` with names like `frame_000001.jpg`. Cancel discards the unfinished sequence. Completed jobs stay on disk.

<a href="docs/images/single.webp"><img src="docs/images/single.webp" width="630" alt="Single frame mode with the timestamp slider and a video preview"></a>

### Recycle outputs or clear history

Use **Home → Recent conversions → Manage** or open **History**. Select one or more results, choose **Delete selected**, review the paths and confirm **Move to Recycle Bin**. A numbered sequence or extracted folder counts as one set. The confirmation shows the number of files inside.

<a href="docs/images/confirm.webp"><img src="docs/images/confirm.webp" width="480" alt="Confirmation listing only the selected outputs and offering Cancel or Move to Recycle Bin"></a>

- **Remove from history** forgets one job. **Clear history** forgets all jobs. Neither changes any file on disk.
- Rile stores a file identity and content fingerprint for new desktop outputs. It checks again before recycling and skips replaced files, edited results, linked files and folders with changed contents. A moved or missing output is marked in the list.
- Entries from earlier versions lack this verification. They can be removed from history. Windows recycling is limited to local fixed drives. Other platforms use the system trash when available.

## Batch jobs and settings

- **Batch list** queues files for editing. Use the row arrows to change order. Select PDF with multiple files to merge them. Use **Crop** on a single supported image to draw a crop or choose a centered ratio. **Options** sets image size, rotation, grayscale, PDF range, split size or part count, DPI, output ZIP and file conflicts. Choose **Save to**, then **Convert files** or Ctrl+Enter (Cmd+Enter on macOS).
- **Settings → General** enables list collection for Home drops. Collected lists clear on success. Turn off recent history storage to keep records only in memory. **Clear history** removes records without touching outputs.
- **Donut toolbar** lets you rearrange formats for each input category by dragging or using the arrows. Only compatible targets are shown during a drop.
- **Presets** saves a named target, quality, dimensions, rotation, grayscale, DPI and destination. Select **Quick** to use it for that format on the donut. Use the same name with `rile convert --preset`. Presets omit batch page ranges, split, merge, ZIP, crop, and replacement of existing files.
- **Watch folders** automatically converts new or changed files after they settle for two seconds. Each watch writes into its own `converted` subfolder and resumes when Rile starts. It leaves the original files in place.
- **Recent conversions** displays thumbnails for supported images. Open the result or reveal its folder. **History** includes errors and individual page outputs.
- On first launch, Rile imports settings from the previous version if you have no Rile profile. The original settings file stays in place.
- Rile saves preferences, watch rules and up to 60 recent jobs locally in `Rile/settings.json` under the system configuration folder (`%APPDATA%`, `$XDG_CONFIG_HOME` or `~/.config`, or `~/Library/Application Support`).

## CLI examples

```sh
rile gui photo.jpg
rile formats png --json
rile engines
rile presets
rile convert "*.png" --to webp --quality 80 -o converted
rile convert photos --recursive --preset web-small
rile convert a.jpg b.png notes.txt --to pdf --merge
rile convert report.pdf --to png --pages "1-4,8" --dpi 160
rile convert report.pdf --to pdf --pages "odd reverse" --split-every 2
rile convert report.pdf --to pdf --split-parts 3 --zip
rile convert scans --to pdf --merge --sort name
rile convert photo.heic --to avif --quality 85
rile convert notes.txt --to epub
rile convert table.csv --to xlsx
rile convert report.docx --to txt --json
rile convert movie.mp4 --to mp3
rile convert movie.mp4 --to jpg --frame-at 12.5 --quality 90
rile convert movie.mp4 --to png --all-frames --start 5 --end 8
rile convert movie.mp4 --to webp --every-seconds 2 --width 1280
rile convert movie.mp4 --to jpg --every-frames 30 --zip
rile convert folder notes.txt --to zip
rile convert folder --to 7z
rile convert folder.7z --to rar
rile convert folder.rar --to extract
rile convert archive.tar.gz --to extract
rile watch inbox --to pdf --recursive --settle 5
rile help convert
```

Video-to-image commands require an explicit frame mode. Times are in seconds. The same flags work with CLI watches.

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
| Files and folders | Combine into ZIP, 7z, RAR, TAR or TAR.GZ, or gzip an individual file. Extract and repack ZIP-based archives, 7z, RAR, TAR, TAR.GZ and GZ. Extraction rejects unsafe paths and links and limits output to 4 GiB and 50,000 entries. |

## Optional conversion tools

When a conversion requires a missing engine, Rile shows the file or batch, output format, required tools and total download size. This works from Home, the batch editor, Ctrl + drag and desktop watch folders. A batch asks once for each distinct tool. Built-in routes such as PDF text extraction work without an extra download.

- **Download & convert** installs the listed tools and automatically continues the waiting conversion.
- **Cancel** or **Esc** stops the request without converting the source. An interrupted download can be retried. Completed tools remain installed.
- The interactive Windows CLI asks for confirmation before downloading a missing tool for `rile convert`. For scripts, use `--quiet` or `--json` and install the required tools ahead of time. Unattended CLI watches do not download tools.

<a href="docs/images/on-demand.webp"><img src="docs/images/on-demand.webp" width="480" alt="FFmpeg download prompt with the download size and controls to cancel or continue"></a>

Open **Engines** from Home. Each missing tool has a size and a **Download** button. Rile verifies the size and SHA-256 against the list installed by Setup, then installs the tool in its own directory. No separate installers or PATH changes are needed. **Ready** means the tool is available offline. The tray, Home and running watch folders pick up the new tool automatically. **Cancel** stops the current download and any remaining queue, keeping completed tools.

<a href="docs/images/engines.webp"><img src="docs/images/engines.webp" width="580" alt="Local engines after installing FFmpeg, with the other six optional tools available individually"></a>

**Offline installation** — Click **Manual downloads** or use the links below on another computer. Copy the selected .7z files to your PC. In Rile v0.4.7 choose **Engines → Install from file…** and select a pack without extracting it. The links below intentionally use the original v0.4.1 packs. The same verified files work in v0.4.1 through v0.4.7.

The Windows CLI supports `rile install-engine ffmpeg` and `rile install-engine ffmpeg --from Rile-0.4.1-ffmpeg-x64.7z`. Use `rile engines --json` for all seven IDs. Click **Scan again** if Rile was open while you added a pack through the CLI. See the [engine source archive](https://github.com/kimo10000/Rile/releases/download/v0.4.1/Sources-Rile-0.4.1-Engines.zip), [packaging script](packaging/engines.py) and [engine notices](packaging/ENGINES.txt).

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

## Build and test

Install the current stable Rust toolchain, Cargo, a C compiler for libwebp and standard platform build tools. Windows MSVC builds use the Visual Studio C++ tools. Linux builds use pkg-config and a C toolchain. macOS builds use Xcode command-line tools. The first build fetches dependencies from crates.io.

```sh
cargo build --release --locked
cargo run --release --locked -- gui
cargo run --release --locked -- convert photo.png --to webp
cargo build --release --locked --no-default-features --bin rile
cargo test --release --locked
cargo fmt --all -- --check
cargo clippy --release --locked --all-targets -- -D warnings
```

Use a normal default-feature build for the desktop app. The no-default-features build produces a CLI-only executable with the same name. The repository includes a GitHub Actions build matrix for Windows, Linux and macOS.

The Windows release uses [Inno Setup](https://jrsoftware.org/isinfo.php). Its solid LZMA2 archive contains both Rile executables, the engine index and license notices. Staging omits unrelated command-line tools, interactive editing resources, grammar checks, spelling suggestions and most toolbar themes. Seven separate engine packs keep the document filters, fonts, hyphenation files and both OCR models with the relevant tool. Setup requests NTFS compression for installed files where supported.

The [release workflow](.github/workflows/ci.yml) uses Windows x64, Python 3.11 or later, the Windows SDK, 7-Zip and Inno Setup with SHA-256 file verification. These tools run on the build machine. The [delta builder](packaging/build_delta.py) compares the staged payload with a clean installation of the pinned previous release. It uses Windows MSDelta to reconstruct and verify each changed binary before packaging. A release must pass a clean installation and an upgrade test. The upgrade checks the final contents against the full build, rejects a damaged base and verifies that unchanged application files and engine files keep their identities and timestamps. The public download test drives the update button in a test host inside an actual v0.4.6 installation.

For a new release, pin the previous **full** installer version and SHA-256 in [build_setup.py](packaging/build_setup.py) and update the release version in Cargo and the workflow. Subsequent patches follow the filename `Rile-<target>-Windows-x64-From-<base>.exe`. The complete installer uses `Rile-<target>-Windows-x64-Setup.exe`. Rile selects only a smaller patch with an exact version match and a verified GitHub release asset.

The tests check the format catalog, local presets, output protection, watcher behavior, simulated desktop input and cursor-wheel rendering. The Windows installer tests run two WAV-to-MP3 drops with the installed FFmpeg. They check that the percentage advances, the popup closes before History receives the result, and clicking Cancel leaves only the original WAV. They also decode exported media, check frame counts and dimensions, and verify that invalid ranges and name collisions leave existing files intact. Separate tests cover cancellation cleanup, file replacement, links, older history records and folders with extra user files. Windows tests toggle **Start with Windows**, detect and fix an outdated path in an isolated registry key, launch the repaired command twice, check that no windows appear and verify clean exit. Other tests cover disabled startup, missing files, conflicting commands and changed entries. They also cover closing to the tray, the native popup with simulated pointer input, the tray callback and a Shell data object passed through the OLE drop target. Tray registration and restart recovery are checked when the session has an Explorer tray. On an interactive GitHub-hosted Windows desktop, a separate test uses a disposable image to exercise Ctrl input, a canceled OLE drag outside the wheel and a successful JPEG conversion. It never sends input on a developer machine. Real Explorer sessions, multiple monitors and file dialogs still need desktop testing.

## Differences from upstream

Windows has a native tray and independent drop window. X11 and macOS use a floating viewport while the app stays open. Wayland uses Home. This version accepts local paths only. Conversion from arbitrary web URLs, Explorer context menus, cloud services, translations, signing, camera RAW development, legacy HWP, CAD, 3D and GIS converters are outside this release. Some conversions use text reflow and the programs listed above. The format catalog reports which routes are available on this machine.

## Source and credits

This implementation was written in Rust using [Filee](https://github.com/KnifeLemon/Filee/tree/9b9653ccd1a894c733f452b8b487d6acc26b9ea5) as a behavioral reference. It is an independent project. The Filee MIT notice is retained in LICENSE. The bundled DejaVu font license is in assets/DejaVu-LICENSE.txt. Dependency notices are in THIRD-PARTY-NOTICES.txt.
