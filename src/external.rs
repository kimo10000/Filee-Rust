//! Bundled or locally discovered applications. Invoke binaries by resolved path without a
//! shell, and always stage their result before publishing it.
mod timeline;
use crate::{
    Settings,
    catalog::{AUDIO, Engines, Route, VIDEO, detect},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
pub(crate) use timeline::encode;

pub fn command(tool: &str, e: &Engines) -> Result<Command> {
    let path = e.0.get(tool).with_context(|| format!("Missing {tool}"))?;
    let mut cmd = Command::new(path);
    // Keep settings local to the helper process. PATH or global settings
    // from another installation must not override the packaged data.
    if e.bundled(tool) {
        let bin = path.parent().context("Invalid bundled engine path")?;
        cmd.current_dir(bin);
        match tool {
            "magick" => {
                cmd.env("MAGICK_HOME", bin)
                    .env("MAGICK_CONFIGURE_PATH", bin)
                    .env_remove("MAGICK_CODER_MODULE_PATH");
            }
            "tesseract" => {
                cmd.env_remove("TESSDATA_PREFIX");
            }
            "calibre" => {
                cmd.env_remove("CALIBRE_DEVELOP_FROM")
                    .env_remove("CALIBRE_OVERRIDE_DATABASE_PATH");
            }
            _ => {}
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null());
    Ok(cmd)
}
pub fn run(cmd: Command, s: &Settings) -> Result<()> {
    monitored(cmd, s, || {}).map(|_| ())
}
pub fn monitored(cmd: Command, s: &Settings, tick: impl FnMut()) -> Result<fs::File> {
    monitor_log(cmd, s, tempfile::tempfile()?, tick)
}
fn monitor_log(
    mut cmd: Command,
    s: &Settings,
    mut log: fs::File,
    mut tick: impl FnMut(),
) -> Result<fs::File> {
    s.active()?;
    let name = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd
        .stderr(log.try_clone()?)
        .spawn()
        .with_context(|| format!("Cannot launch {name}"))?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if s.active().is_err() || start.elapsed() > Duration::from_secs(4 * 3600) {
            let _ = child.kill();
            let _ = child.wait();
            s.active()?;
            bail!("{name} timed out")
        }
        tick();
        thread::sleep(Duration::from_millis(60));
    };
    if !status.success() {
        log.seek(SeekFrom::Start(log.metadata()?.len().saturating_sub(2048)))?;
        let mut buf = vec![];
        log.read_to_end(&mut buf)?;
        bail!(
            "{name} failed ({status}) {}",
            String::from_utf8_lossy(&buf).trim()
        )
    }
    tick();
    Ok(log)
}
pub fn magick(src: &Path, dst: &Path, e: &Engines, s: &Settings, intermediate: bool) -> Result<()> {
    let mut cmd = command("magick", e)?;
    let mut frame = src.as_os_str().to_owned();
    frame.push("[0]");
    cmd.args(["-limit", "memory", "512MiB", "-limit", "disk", "2GiB"])
        .arg(frame)
        .args(["-auto-orient", "-strip"]);
    if !intermediate {
        if s.rotate != 0 {
            cmd.arg("-rotate").arg(s.rotate.to_string());
        }
        if s.grayscale {
            cmd.args(["-colorspace", "Gray"]);
        }
        if s.width.is_some() || s.height.is_some() {
            let dim = |v: Option<u32>| v.map(|x| x.to_string()).unwrap_or_default();
            cmd.arg("-resize")
                .arg(format!("{}x{}>", dim(s.width), dim(s.height)));
        }
        cmd.arg("-quality").arg(s.quality.to_string());
    }
    cmd.arg(dst);
    run(cmd, s)
}
pub fn office(src: &Path, dst: &Path, e: &Engines, s: &Settings) -> Result<()> {
    let dest = dst
        .parent()
        .context("Missing output folder")?
        .join("office");
    fs::create_dir_all(&dest)?;
    let profile = dest.join("profile");
    fs::create_dir(&profile)?;
    let uri = url::Url::from_directory_path(&profile)
        .map_err(|_| anyhow::anyhow!("Cannot create LibreOffice profile"))?;
    let mut cmd = command("libreoffice", e)?;
    cmd.arg(format!("-env:UserInstallation={uri}"))
        .args(["--headless", "--norestore", "--nodefault", "--convert-to"])
        .arg(detect(dst))
        .arg("--outdir")
        .arg(&dest)
        .arg(src);
    run(cmd, s)?;
    let expected = dest
        .join(src.file_stem().context("Missing file name")?)
        .with_extension(detect(dst));
    let output = if expected.is_file() {
        expected
    } else {
        fs::read_dir(&dest)?
            .filter_map(|v| v.ok().map(|e| e.path()))
            .find(|p| detect(p) == detect(dst))
            .context("LibreOffice did not produce a file")?
    };
    fs::rename(output, dst)?;
    Ok(())
}
pub fn video_filters(s: &Settings) -> Vec<String> {
    let mut filters: Vec<String> = vec![];
    match s.rotate {
        90 => filters.push("transpose=1".into()),
        180 => filters.push("hflip,vflip".into()),
        270 => filters.push("transpose=2".into()),
        _ => {}
    }
    if s.grayscale {
        filters.push("hue=s=0".into())
    }
    let width = s.width.or(if s.target == "gif" { Some(480) } else { None });
    if width.is_some() || s.height.is_some() {
        let w = width.map_or("iw".into(), |v| format!("min({v},iw)"));
        let h = s.height.map_or("ih".into(), |v| format!("min({v},ih)"));
        filters.push(format!(
            "scale=w='{w}':h='{h}':force_original_aspect_ratio=decrease:flags=lanczos"
        ));
    }
    filters
}
fn media(src: &Path, dst: &Path, e: &Engines, s: &Settings) -> Result<()> {
    let mut cmd = command("ffmpeg", e)?;
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-n",
        "-protocol_whitelist",
        "file,pipe",
        "-i",
    ])
    .arg(src);
    let to = s.target.as_str();
    if AUDIO.contains(&to) {
        cmd.args(["-map", "0:a:0", "-vn"]);
        let codec = match to {
            "mp3" => "libmp3lame",
            "m4r" | "m4a" | "aac" => "aac",
            "ogg" => "libvorbis",
            "opus" => "libopus",
            "wav" | "w64" => "pcm_s16le",
            "aiff" => "pcm_s16be",
            "wv" => "wavpack",
            "wma" => "wmav2",
            k => k,
        };
        cmd.args(["-c:a", codec]);
        if to == "m4r" {
            cmd.args(["-f", "ipod"]);
        }
        if matches!(to, "mp3" | "m4a" | "aac" | "m4r" | "ogg" | "opus") {
            cmd.arg("-b:a")
                .arg(format!("{}k", 64 + u32::from(s.quality) * 2));
        }
    } else if matches!(to, "ass" | "srt" | "vtt" | "lrc") {
        cmd.args([
            "-map",
            "0:s:0",
            "-c:s",
            match to {
                "vtt" => "webvtt",
                "lrc" => "subrip",
                _ => to,
            },
        ]);
    } else {
        cmd.args(["-map", "0:v:0"]);
        let mut filters = video_filters(s);
        if VIDEO.contains(&to) {
            cmd.args(["-map", "0:a:0?", "-pix_fmt", "yuv420p"]);
            filters.push("pad=ceil(iw/2)*2:ceil(ih/2)*2".to_string());
            let (v, a) = match to {
                "webm" => ("libvpx-vp9", "libopus"),
                "ogv" => ("libtheora", "libvorbis"),
                "avi" => ("mpeg4", "libmp3lame"),
                "wmv" => ("wmv2", "wmav2"),
                "mpg" => ("mpeg2video", "mp2"),
                _ => ("libx264", "aac"),
            };
            cmd.args(["-c:v", v, "-c:a", a]);
            if v == "libx264" || v == "libvpx-vp9" {
                cmd.arg("-crf")
                    .arg((42 - u32::from(s.quality) * 3 / 10).to_string());
            }
            if v == "libvpx-vp9" {
                cmd.args(["-b:v", "0"]);
            }
            if matches!(to, "mp4" | "mov" | "m4v") {
                cmd.args(["-movflags", "+faststart"]);
            }
        } else if to == "gif" {
            cmd.args(["-an", "-loop", "0"]);
            filters.insert(0, "fps=12".into());
            filters.push("split[a][b];[a]palettegen[p];[b][p]paletteuse".into());
        } else {
            bail!("Select a frame extraction mode");
        }
        if !filters.is_empty() {
            cmd.arg("-vf").arg(filters.join(","));
        }
    }
    cmd.args(["-threads", "2"]);
    encode(cmd, dst, s, None)
}
fn pandoc_fmt(s: &str) -> &str {
    match s {
        "md" => "gfm",
        "txt" => "plain",
        "tex" => "latex",
        "adoc" => "asciidoc",
        x => x,
    }
}
pub fn convert(route: Route, src: &Path, dst: &Path, e: &Engines, s: &Settings) -> Result<()> {
    match route {
        Route::Media => media(src, dst, e, s),
        Route::Magick => magick(src, dst, e, s, false),
        Route::Office => office(src, dst, e, s),
        Route::Pandoc => {
            let mut c = command("pandoc", e)?;
            c.args([
                "--sandbox",
                "--from",
                pandoc_fmt(&detect(src)),
                "--to",
                pandoc_fmt(&s.target),
            ])
            .arg(src)
            .arg("-o")
            .arg(dst);
            if s.target == "html" {
                c.arg("--standalone");
            }
            run(c, s)
        }
        Route::Calibre => {
            let mut c = command("calibre", e)?;
            c.arg(src).arg(dst);
            if e.bundled("calibre") {
                c.env(
                    "CALIBRE_CONFIG_DIRECTORY",
                    dst.with_file_name("calibre-profile"),
                );
            }
            run(c, s)
        }
        Route::Ocr => {
            let mut c = command("tesseract", e)?;
            let input = if matches!(detect(src).as_str(), "png" | "jpg" | "tiff" | "bmp") {
                src.to_owned()
            } else {
                let raster = dst.with_file_name("ocr.png");
                let options = Settings {
                    target: "png".into(),
                    ..s.clone()
                };
                crate::picture::convert(src, &raster, &options)?;
                raster
            };
            if e.bundled("tesseract") {
                // The Windows build can lose non-ASCII characters in its
                // environment and arguments. Open the files here and load
                // both models relative to the tool's working directory.
                c.args(["stdin", "stdout", "-l", "eng+ara"])
                    .args(["--tessdata-dir", "./tessdata"])
                    .stdin(fs::File::open(input)?)
                    .stdout(fs::File::create_new(dst)?);
            } else {
                c.arg(input).arg(dst.with_extension(""));
            }
            run(c, s)?;
            ensure!(
                !fs::read_to_string(dst)?.trim().is_empty(),
                "OCR found no readable text"
            );
            Ok(())
        }
        _ => bail!("Unsupported engine"),
    }
}
