# User guide

[← Back to README](../README.md)

## Start Rile

**Windows 10 or 11, x64** — Quit any previous copy from its tray menu. Run [Rile-0.4.8-Windows-x64-Setup.exe](https://github.com/kimo10000/Rile/releases/download/v0.4.8/Rile-0.4.8-Windows-x64-Setup.exe). Setup installs the desktop app and command line for your account without administrator rights. The installer is unsigned.

- Open Rile from the last page of Setup. [Built-in conversions](formats.md#built-in-conversions) work immediately offline. You can wait for a prompt or open **Engines** to add tools ahead of time.
- Launch **Rile** from the **Start menu** to open Home. Its tray icon appears beside the clock or under the hidden icons arrow. Click the tray icon to open or restore **Home**. Use **Ctrl+O** to browse for files. Running `rile-desktop.exe` directly without arguments starts quietly in the tray. The shortcut uses `--home` to open or restore the app.
- To start in the tray at sign-in, enable **Settings → General → Start with Windows**. See [Check Windows startup](#check-windows-startup) to verify a launch or repair an old entry.
- To open a batch, select one or more files in File Explorer, right-click and choose **Convert with Rile**. On Windows 11, open **Show more options** or press **Shift+F10**. The selected files appear in one batch list. If Rile is running in the tray, the selection joins the current list. If a conversion is running, Rile waits until it finishes before adding files. Choose an output format and start the conversion when ready. The installer adds this command for your account and removes it on uninstall. Portable builds leave Explorer unchanged.
- Hold **Ctrl** while dragging a file in Explorer or on the desktop. Release over a format to convert. For a drag without Ctrl, right-click the icon and choose **Show drop wheel**. The drop prompt waits for 20 seconds.
- Once the file reaches Rile, release in the center, between formats or outside the wheel to cancel. The canceled drag cannot drop through to Explorer and create a copy. **Esc** also cancels. Ordinary Ctrl clicks and keyboard shortcuts still work. Turn off **Ctrl + drag** in the tray menu for native Explorer copy drags everywhere.
- Right-click the icon for **Ctrl + drag**, **Open Home**, **Settings**, or **Quit Rile**. Closing Home returns to the tray. To edit a batch, open Home from the tray or launch Rile with file arguments.
- Settings, watch folders and history work in the background. **Settings → General** reports the current Ctrl state and last drag stage. If no files arrive, try an extracted local file and make sure Rile is running without administrator privileges.
- The default installation folder is `%LOCALAPPDATA%\Programs\Rile`. Run **rile.exe** there for the command line.
- Run Setup again to repair missing files. To uninstall, quit the tray app and remove Rile from **Windows Settings → Apps**. Preferences and history stay in your user profile.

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

## Export video frames

1. Choose **PNG**, **JPG** or **WebP** for a video. If FFmpeg is missing, use **Download & convert** to install it and continue. The picker opens from Home, Batch, Ctrl-drag and desktop watches.
2. Choose **Single frame** and set the timestamp for one image. For a sequence, choose **All frames**, **Every N seconds** or **Every N frames**. Start is inclusive. Enable **End** for an exclusive cutoff.
3. Set maximum dimensions. Auto preserves the source dimensions within the other limit. JPG and WebP use the quality slider. PNG stays lossless.
4. Review the preview, estimated count and size. The estimate uses the preview image and reported frame rate. Variable frame rates and scene changes can affect it. In a batch, the first video supplies the preview and the same settings apply to each video.
5. Choose **Save frame** or **Extract frames**. A single still uses the video name. A sequence goes into a new folder such as `Tour_frames` with names like `frame_000001.jpg`. Cancel discards the unfinished sequence. Completed jobs stay on disk.

<a href="images/single.webp"><img src="images/single.webp" width="630" alt="Single frame mode with the timestamp slider and a video preview"></a>

## Batch jobs and settings

- **Batch list** queues files for editing. Use the row arrows to change order. Select PDF with multiple files to merge them. Use **Crop** on a single supported image to draw a crop or choose a centered ratio. **Options** sets image size, rotation, grayscale, PDF range, split size or part count, DPI, output ZIP and file conflicts. Choose **Save to**, then **Convert files** or Ctrl+Enter (Cmd+Enter on macOS).
- **Settings → General** enables list collection for Home drops. Collected lists clear on success. Turn off recent history storage to keep records only in memory. **Clear history** removes records without touching outputs.
- **Donut toolbar** lets you rearrange formats for each input category by dragging or using the arrows. Only compatible targets are shown during a drop.
- **Presets** saves a named target, quality, dimensions, rotation, grayscale, DPI and destination. Select **Quick** to use it for that format on the donut. Use the same name with `rile convert --preset`. Presets omit batch page ranges, split, merge, ZIP, crop, and replacement of existing files.
- **Watch folders** automatically converts new or changed files after they settle for two seconds. Each watch writes into its own `converted` subfolder and resumes when Rile starts. It leaves the original files in place.
- **Recent conversions** displays thumbnails for supported images. Open the result or reveal its folder. **History** includes errors and individual page outputs.
- On first launch, Rile imports settings from the previous version if you have no Rile profile. The original settings file stays in place.
- Rile saves preferences, watch rules and up to 60 recent jobs locally in `Rile/settings.json` under the system configuration folder (`%APPDATA%`, `$XDG_CONFIG_HOME` or `~/.config`, or `~/Library/Application Support`).

## Recycle outputs or clear history

Use **Home → Recent conversions → Manage** or open **History**. Select one or more results, choose **Delete selected**, review the paths and confirm **Move to Recycle Bin**. A numbered sequence or extracted folder counts as one set. The confirmation shows the number of files inside.

<a href="images/confirm.webp"><img src="images/confirm.webp" width="480" alt="Confirmation listing only the selected outputs and offering Cancel or Move to Recycle Bin"></a>

- **Remove from history** forgets one job. **Clear history** forgets all jobs. Neither changes any file on disk.
- Rile stores a file identity and content fingerprint for new desktop outputs. It checks again before recycling and skips replaced files, edited results, linked files and folders with changed contents. A moved or missing output is marked in the list.
- Entries from earlier versions lack this verification. They can be removed from history. Windows recycling is limited to local fixed drives. Other platforms use the system trash when available.

## Personalize Rile

Right-click the tray icon and choose **Settings**, or open **Settings** in the Home sidebar.

| Tab | Options |
| --- | --- |
| General | Enable **Start with Windows** to launch in the tray when you sign in. This is off by default and applies only to your Windows account. You can also manage updates, Ctrl + drag, batch collection and history. |
| Appearance | Choose a light or dark theme and one of six accent colors. The preview and Ctrl wheel reflect the selected color. |
| Saving | Choose **Next to the original file** or **In a selected folder**. This applies to quick drops and new batches. A preset can specify a different destination. **Save to** in the editor changes only the current batch. Watch folders keep their own output location. |

## Check Windows startup

When upgrading in place, both the full installer and the smaller update check for the older tray command. If this copy already starts with Windows, Setup updates the command automatically so Rile can verify the next sign-in. You can leave **Fix** alone. Setup keeps startup off if it was off and respects Windows Startup apps. It skips unknown permissions, other copies and custom commands.

Open **Settings → General** and click **Check now**. The panel shows when this copy of Rile started, how it was launched and the approximate Windows boot time. Checking leaves your startup settings unchanged.

| Status | What it means |
| --- | --- |
| Off | Startup is optional. Select **Start with Windows** or **Fix** to enable it for your account. |
| Another copy is registered · Startup opens Home | **Fix** points your startup entry to this copy and opens it quietly in the tray. |
| Older startup entry | If the older tray command remains after an update, **Fix** can add the sign-in argument manually. |
| Disabled in Windows · Check Windows permission | **Fix** opens **Windows Startup apps**. Enable Rile there, then return and click **Check now**. |
| Launcher missing | **Fix** opens the release page. Run the full installer over your current installation. |
| Ready for sign-in | The entry is configured. The current session did not use the sign-in command. |
| Startup command active | This running copy matches the registered sign-in command. |

**Test after a restart.** Sign in and wait for the tray icon beside the clock or under the hidden icons arrow. Right-click it and choose **Settings**. Look for **Startup command active**. Opening Rile manually first can prevent a reliable test. The times are for comparison only.

Rile checks startup again when you return from Windows Settings. It leaves unrecognized commands, other applications and Windows approval settings untouched. Clear **Start with Windows** to remove Rile’s sign-in entry.

<details>
  <summary>View the startup controls, appearance and saving options</summary>
  <img src="images/startup.webp" width="540" alt="General tab with the startup check and Fix button">
  <img src="../assets/demo/appearance.png" width="900" alt="Appearance tab with dark theme, six accent colors and a live preview">
  <img src="../assets/demo/saving.png" width="900" alt="Saving tab with the original folder selected and a button to choose another folder">
</details>

## 7z and RAR

Drop files or a folder on **7Z** or **RAR** to create an archive. Drop one archive on **Extract** to unpack it, or choose another archive format to repack its contents. Use **Tab** to reach additional formats. All three actions work offline without installing 7-Zip or WinRAR.

Use single-volume archives without passwords. The 7z and RAR readers limit decoder dictionaries to 256 MiB. Rile normally writes compressed RAR5. If a selection contains a zero-byte file, it writes an uncompressed RAR4 archive so readers that reject empty RAR5 members can still open it.

## Updating Rile

Rile checks GitHub for stable releases at startup and every six hours. Click the tray notification or **Update available** in Home. You can also check manually under **Settings → General → Rile updates**.

1. Finish active conversions and clear the batch list.
2. Review the download size and choose **Update & restart**. Rile verifies the download, closes, installs the changes in the same folder and reopens.
3. Keep using your installed engines, preferences and saved history. No engine downloads are part of the app update.

**Which file do I need?**

| Current installation | How to install v0.4.8 |
| --- | --- |
| v0.4.7 | Use the update button. For an offline upgrade, quit Rile and run the [incremental update](https://github.com/kimo10000/Rile/releases/download/v0.4.8/Rile-0.4.8-Windows-x64-From-0.4.7.exe). |
| v0.4.6 or earlier, a new PC, or a damaged installation | Quit any running copy and use the [full installer](https://github.com/kimo10000/Rile/releases/download/v0.4.8/Rile-0.4.8-Windows-x64-Setup.exe). Install over an existing Setup installation to keep its engines. |

**Download only one EXE.** Choose the file ending in `-From-0.4.7.exe` for a matching v0.4.7 installation. The `-Setup.exe` file installs the complete app.

An incremental update skips identical files and sends binary differences for large changed files. Setup checks the original files and rebuilds the new files in a temporary folder. If their SHA-256 hashes do not match the release, the update stops before replacing anything. Use the full installer for repairs. Uninstalling first removes your installed engines.

Starting with v0.4.3, Rile shows how much you save when a smaller patch matches your installed version. If no compatible patch is available, the update window shows the full download size for approval. You can disable automatic checks by clearing **Check GitHub automatically every six hours**. **Check now** still works.

## Linux and macOS

**Linux** — Run `./rile` from the extracted folder. The portable x86-64 build targets glibc 2.39 or newer. Desktop mode needs X11 or Wayland, an OpenGL driver, and a desktop portal for file dialogs. Use the Home drop zone on Wayland.

**macOS** — Run `./rile` from a local build or the macOS Actions artifact. Use Option in place of Ctrl for the global drag gesture. On Linux or macOS, after extracting an Actions ZIP, run `chmod +x rile` if needed.
