# Changelog

[← Back to README](README.md)

## New in v0.4.8

- **Convert with Rile** opens one batch list for the files you select in File Explorer. On Windows 11, use **Show more options**. Setup adds this command for your account without administrator rights and removes it on uninstall.
- **Start with Windows** automatically upgrades the older tray command during an in-place update. Startup stays off if you turned it off in Rile or Windows. Another copy’s entry and unrecognized commands stay unchanged. [Verify your next sign-in](docs/guide.md#check-windows-startup).
- **Updating from v0.4.7** uses a smaller incremental download and keeps existing engines. The full installer also supports the startup upgrade.

## New in v0.4.7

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

[Check Windows startup](docs/guide.md#check-windows-startup) explains each status and how to verify it after a restart.

**Already on v0.4.6?** Use **Home → Check for updates → Update & restart** for the smaller download. Installed engines stay in place.

## New in v0.4.6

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

## New in v0.4.4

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
