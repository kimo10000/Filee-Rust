//! Stream video directly into staged images with the existing FFmpeg engine.
//! No ffprobe or frame buffers for the whole video are needed.
use crate::{
    Products, Settings,
    catalog::{self, Engines},
    external,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Single,
    All,
    Seconds,
    Stride,
}
#[derive(Debug, Clone)]
pub struct Options {
    pub mode: Mode,
    pub start: f64,
    pub end: Option<f64>,
    pub seconds: f64,
    pub stride: u32,
    pub completed: Arc<AtomicUsize>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            mode: Mode::Single,
            start: 0.,
            end: None,
            seconds: 1.,
            stride: 10,
            completed: Arc::default(),
        }
    }
}
impl Options {
    pub fn validate(&self, target: &str) -> Result<()> {
        ensure!(
            catalog::frame_target(target),
            "Choose PNG, JPG or WebP for video frames"
        );
        ensure!(
            self.start.is_finite() && self.start >= 0.,
            "Choose a valid timestamp"
        );
        if let Some(end) = self.end {
            ensure!(
                self.mode != Mode::Single && end.is_finite() && end > self.start,
                "End must be after the start time"
            );
        }
        ensure!(
            self.mode != Mode::Stride || self.stride > 0,
            "Use at least one frame per interval"
        );
        ensure!(
            self.mode != Mode::Seconds || self.seconds.is_finite() && self.seconds >= 0.001,
            "Interval must be at least 0.001 seconds"
        );
        Ok(())
    }
    pub fn estimate(&self, clip: &Info) -> Option<usize> {
        if self.mode == Mode::Single {
            return Some(1);
        }
        let end = self.end.or(clip.duration)?;
        let duration = end.min(clip.duration.unwrap_or(end)) - self.start;
        if duration <= 0. {
            return Some(0);
        }
        let frames = match self.mode {
            Mode::Single => 1.,
            Mode::All => duration * clip.fps?,
            Mode::Stride => duration * clip.fps? / self.stride as f64,
            Mode::Seconds => duration * clip.fps.unwrap_or(f64::INFINITY).min(1. / self.seconds),
        };
        Some((frames - 1e-8).ceil().max(1.) as usize)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Info {
    pub duration: Option<f64>,
    pub fps: Option<f64>,
    pub width: u32,
    pub height: u32,
    pub audio: bool,
    pub subtitles: bool,
}
fn number(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.)
}
fn parse(log: &str) -> Result<Info> {
    let mut info = Info::default();
    let mut video = false;
    for line in log
        .lines()
        .map(str::trim)
        .take_while(|l| !l.starts_with("Stream mapping:") && !l.starts_with("Output #"))
    {
        if let Some(d) = line
            .strip_prefix("Duration: ")
            .and_then(|s| s.split(',').next())
        {
            let parts: Vec<_> = d.split(':').filter_map(number).collect();
            if let [h, m, s] = parts.as_slice() {
                info.duration = Some(h * 3600. + m * 60. + s).filter(|t| *t > 0.);
            }
        }
        if !line.starts_with("Stream #") {
            continue;
        }
        info.audio |= line.contains("Audio: ");
        if let Some((_, codec)) = line.split_once("Subtitle: ") {
            info.subtitles |= !["dvd_subtitle", "hdmv_pgs_subtitle", "dvb_subtitle", "xsub"]
                .iter()
                .any(|v| codec.starts_with(*v));
        }
        if !video && line.contains("Video: ") && !line.contains("attached pic") {
            video = true;
            let parts: Vec<_> = line.split_ascii_whitespace().collect();
            for word in &parts {
                if let Some((w, h)) = word.trim_end_matches(',').split_once('x')
                    && let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>())
                    && w > 0
                    && h > 0
                {
                    info.width = w;
                    info.height = h;
                    break;
                }
            }
            info.fps = parts
                .windows(2)
                .find(|p| p[1].trim_end_matches(',') == "fps")
                .and_then(|p| number(p[0]))
                .filter(|f| *f > 0.);
        }
    }
    ensure!(video, "No video stream found");
    Ok(info)
}
pub fn probe(path: &Path, e: &Engines, s: &Settings) -> Result<Info> {
    let mut c = external::command("ffmpeg", e)?;
    c.args([
        "-hide_banner",
        "-nostdin",
        "-protocol_whitelist",
        "file,pipe",
        "-i",
    ])
    .arg(dunce::canonicalize(path)?)
    .args(["-map", "0:V:0", "-frames:v", "0", "-f", "null", "-"]);
    let mut log = external::monitored(c, s, || {})?;
    log.rewind()?;
    let mut bytes = Vec::new();
    log.take(256 * 1024).read_to_end(&mut bytes)?;
    parse(&String::from_utf8_lossy(&bytes))
}

#[cfg(feature = "desktop")]
pub(crate) fn preview(src: &Path, s: &Settings, e: &Engines) -> Result<(image::RgbaImage, u64)> {
    let dir = tempfile::tempdir()?;
    let mut opts = s.frames.clone().context("Select a timestamp")?;
    opts.mode = Mode::Single;
    opts.end = None;
    opts.completed = Arc::default();
    let preview = Settings {
        frames: Some(opts),
        ..s.clone()
    };
    let data = extract(src, dir.path(), &preview, e)?;
    let path = &data[0].1;
    let image = image::open(path)?.thumbnail(540, 272).into_rgba8();
    Ok((image, path.metadata()?.len()))
}

fn progress(file: &mut fs::File) -> Option<usize> {
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(1024))).ok()?;
    let mut lines = String::new();
    file.take(1024).read_to_string(&mut lines).ok()?;
    lines
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("frame=")?.trim().parse().ok())
}

pub(crate) fn extract(src: &Path, work: &Path, s: &Settings, e: &Engines) -> Result<Products> {
    let opts = s.frames.as_ref().context(
        "Choose --frame-at SECONDS, --all-frames, --every-seconds S or --every-frames N",
    )?;
    opts.validate(&s.target)?;
    let single = opts.mode == Mode::Single;
    let name = if single {
        format!("output.{}", s.target)
    } else {
        format!("frame_%06d.{}", s.target)
    };
    let dir = if single {
        work.to_owned()
    } else {
        let dir = work.join("frames");
        fs::create_dir(&dir)?;
        dir
    };
    let report = tempfile::NamedTempFile::new_in(work)?;
    let mut reader = report.reopen()?;
    let mut cmd = external::command("ffmpeg", e)?;
    cmd.current_dir(&dir)
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-n",
            "-progress",
            "pipe:1",
            "-nostats",
            "-protocol_whitelist",
            "file,pipe",
        ])
        .stdout(report.reopen()?);
    if opts.start > 0. {
        cmd.arg("-ss").arg(format!("{:.6}", opts.start));
    }
    cmd.arg("-i").arg(dunce::canonicalize(src)?);
    if let Some(end) = opts.end {
        cmd.arg("-t").arg(format!("{:.6}", end - opts.start));
    }
    cmd.args([
        "-map",
        "0:V:0",
        "-an",
        "-sn",
        "-fps_mode",
        "passthrough",
        "-threads",
        "2",
        "-f",
        "image2",
    ]);
    let mut filters = external::video_filters(s);
    match opts.mode {
        Mode::Single => {
            cmd.args(["-frames:v", "1", "-update", "1"]);
        }
        Mode::All => {}
        Mode::Stride => filters.insert(0, format!("select='not(mod(n,{}))'", opts.stride)),
        Mode::Seconds => filters.insert(
            0,
            format!(
                "select='isnan(prev_selected_t)+gte(t,selected_n*{:.6})'",
                opts.seconds
            ),
        ),
    }
    if !filters.is_empty() {
        cmd.arg("-vf").arg(filters.join(","));
    }
    match s.target.as_str() {
        "jpg" => {
            cmd.args(["-c:v", "mjpeg", "-q:v"])
                .arg((31 - u32::from(s.quality) * 29 / 100).to_string());
        }
        "webp" => {
            cmd.args(["-c:v", "libwebp", "-quality"])
                .arg(s.quality.to_string());
        }
        _ => {
            cmd.args(["-c:v", "png", "-compression_level"])
                .arg((u32::from(s.quality) * 9 / 100).to_string());
        }
    }
    cmd.arg(&name);
    let mut prior = 0;
    external::monitored(cmd, s, || {
        if let Some(n) = progress(&mut reader)
            && n > prior
        {
            opts.completed.fetch_add(n - prior, Ordering::Relaxed);
            prior = n;
        }
    })?;
    s.active()?;
    let first = if single {
        dir.join(name)
    } else {
        dir.join(format!("frame_000001.{}", s.target))
    };
    ensure!(
        first.metadata().is_ok_and(|m| m.len() > 0),
        "No frame in this range. Select an earlier timestamp."
    );
    if single {
        Ok(vec![(String::new(), first)])
    } else {
        Ok(vec![("_frames".into(), dir)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_only_the_input_streams() {
        let clip=parse(" Duration: 00:01:00.40, start: 0\n Stream #0:0: Video: h264, yuv420p, 1920x1080 [SAR 1:1], 25 fps, 25 tbr\n Stream #0:1: Audio: aac\n Stream mapping:\n Stream #0:1: Subtitle: subrip").unwrap();
        assert_eq!((clip.width, clip.height), (1920, 1080));
        assert!(clip.audio && !clip.subtitles);
        let mut opt = Options {
            mode: Mode::Stride,
            stride: 3,
            start: 0.4,
            ..Default::default()
        };
        assert_eq!(opt.estimate(&clip), Some(500));
        opt.mode = Mode::Seconds;
        opt.end = Some(2.4);
        opt.seconds = 0.2;
        assert_eq!(opt.estimate(&clip), Some(10));
        opt.end = Some(0.2);
        assert!(opt.validate("png").is_err());
        assert!(parse("Stream #0:0: Video: mjpeg (attached pic)").is_err());
    }
}
