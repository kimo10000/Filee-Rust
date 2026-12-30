<div align="center">

<img src="assets/rile.svg" width="96" alt="Rile logo">

# Rile

**Hold Ctrl, drag a file, drop it on a format. Done.**

A file converter for your Windows tray, with a batch editor and a command line.

[![Release](https://img.shields.io/github/v/release/kimo10000/Rile?color=68e7be)](https://github.com/kimo10000/Rile/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-7465c8)](LICENSE)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078d4)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-b7410e)

### [⬇ Download for Windows](https://github.com/kimo10000/Rile/releases/download/v0.4.8/Rile-0.4.8-Windows-x64-Setup.exe)

[User guide](docs/guide.md) · [Formats](docs/formats.md) · [Command line](docs/cli.md) · [Build](docs/development.md) · [Changelog](CHANGELOG.md)

<a href="docs/video/rile-intro.mp4?raw=1"><img src="docs/images/intro-preview.gif" width="800" alt="Preview of the Rile introduction video"></a>

▶ [Watch the video with sound](docs/video/rile-intro.mp4?raw=1)

</div>

## Features

| | |
| --- | --- |
|  **Drag and drop wheel** | Hold Ctrl while dragging, then release on a format |
| **File Explorer** | Right-click selected files and choose **Convert with Rile** to open one batch |
| **Batch list** | Queue files, merge PDFs, crop and resize images |
| **Video frames** | Save one frame, all of them, or one at an interval |
| **Watch folders** | Convert new files automatically |
| **Local** | Your files stay on your device |
| **On-demand engines** | Rile shows the download size and asks first |

## Formats

**Images** · **PDF** · **Documents** · **Spreadsheets** · **Data** · **Archives** work with [built-in conversions](docs/formats.md#built-in-conversions). **Audio and video** need the optional FFmpeg engine.

## Quick start

1. [Download the installer](https://github.com/kimo10000/Rile/releases/download/v0.4.8/Rile-0.4.8-Windows-x64-Setup.exe) and run it. No administrator rights are needed. The installer is unsigned.
2. Open **Rile** from the Start menu.
3. Hold **Ctrl**, drag a file, and release over a format. The result is saved beside the original.

For a batch, select files in Explorer and choose **Convert with Rile**. On Windows 11, right-click and choose **Show more options** first. Pick a format in Rile before converting.

Upgrading from v0.4.7 keeps installed engines. Setup automatically updates an [older startup entry](docs/guide.md#check-windows-startup) if this copy already starts with Windows and Windows allows it.

From a terminal

```sh
rile convert photo.heic --to avif --quality 85
```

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

## Code signing policy

Rile's Windows installers are not signed yet. After approval by the SignPath Foundation, releases will be signed under this policy:

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- Committers and reviewers: [@kimo10000](https://github.com/kimo10000)
- Approvers: [@kimo10000](https://github.com/kimo10000)

Releases are built from source with GitHub Actions. Signing requests are approved manually per release.

Privacy policy: files are converted locally and are not uploaded. The installed Windows app checks GitHub for updates every six hours by default; this can be turned off in settings. Optional engines are downloaded from GitHub only when the user approves. Rile contains no telemetry.

## Source and credits

This implementation was written in Rust using [Filee](https://github.com/KnifeLemon/Filee/tree/9b9653ccd1a894c733f452b8b487d6acc26b9ea5) as a behavioral reference. It is an independent project. The Filee MIT notice is retained in LICENSE. The bundled DejaVu font license is in assets/DejaVu-LICENSE.txt. Dependency notices are in THIRD-PARTY-NOTICES.txt.
