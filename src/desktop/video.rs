use super::*;
use crate::frames::{self, Info, Mode, Options};
use anyhow::{Result, ensure};
use std::{
    collections::HashMap,
    sync::{
        Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicUsize},
    },
    time::{Instant, SystemTime},
};

fn is_video(path: &Path) -> bool {
    catalog::category(&detect(path)) == "video"
}

// Inspect streams off the UI thread, with a bounded cache. Keep an already
// displayed native drag wheel stationary until the current drop ends.
#[derive(Default)]
struct Streams {
    entries: HashMap<(PathBuf, SystemTime, u64), Option<Info>>,
    probing: bool,
}
static CACHE: OnceLock<Mutex<Streams>> = OnceLock::new();
pub(super) fn filter_streams(
    paths: &[PathBuf],
    engines: &Engines,
    options: &mut Vec<&'static str>,
) {
    if !engines.has("ffmpeg") {
        return;
    }
    let cache = CACHE.get_or_init(Default::default);
    let Ok(mut state) = cache.lock() else { return };
    let mut unknown = vec![];
    for path in paths.iter().filter(|p| is_video(p)) {
        let Ok(meta) = path.metadata() else { continue };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let key = (path.clone(), modified, meta.len());
        if let Some(entry) = state.entries.get(&key) {
            if let Some(info) = entry {
                options.retain(|target| {
                    (info.audio || !catalog::AUDIO.contains(target))
                        && (info.subtitles || catalog::category(target) != "subtitle")
                });
            }
        } else if !state.probing && paths.len() <= 128 {
            unknown.push(key);
        }
    }
    if !unknown.is_empty() {
        if state.entries.len() + unknown.len() > 256 {
            state.entries.clear();
        }
        state.probing = true;
        let engines = engines.clone();
        thread::spawn(move || {
            for key in unknown {
                let info = frames::probe(&key.0, &engines, &Settings::default()).ok();
                if let Ok(mut state) = cache.lock() {
                    state.entries.insert(key, info);
                }
            }
            if let Ok(mut state) = cache.lock() {
                state.probing = false;
            }
        });
    }
}

type Sample = Result<(image::RgbaImage, u64), String>;
type PreviewKey = (String, u64, u32, u32, u8);
pub(super) struct Picker {
    path: PathBuf,
    clips: Vec<Info>,
    mixed: bool,
    engines: Engines,
    settings: Settings,
    options: Options,
    width: u32,
    height: u32,
    send: mpsc::Sender<Settings>,
    pub watch: Option<Arc<AtomicBool>>,
    running: Option<Weak<AtomicUsize>>,
    key: Option<PreviewKey>,
    due: Instant,
    preview_cancel: Arc<AtomicBool>,
    receiver: Option<Receiver<Sample>>,
    texture: Option<TextureHandle>,
    sample_bytes: u64,
    error: String,
}

impl Drop for Picker {
    fn drop(&mut self) {
        self.preview_cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) fn configure_job(
    paths: &[PathBuf],
    settings: &Settings,
    engines: &Engines,
    notify: impl FnOnce(Box<Picker>),
) -> Result<Settings> {
    if !catalog::frame_target(&settings.target) || !paths.iter().any(|p| is_video(p)) {
        return Ok(settings.clone());
    }
    let mut clips = vec![];
    let mut first = None;
    for path in paths.iter().filter(|p| is_video(p)) {
        first.get_or_insert_with(|| path.clone());
        clips.push(frames::probe(path, engines, settings)?);
    }
    let (send, wait) = mpsc::channel();
    notify(Box::new(Picker {
        path: first.unwrap(),
        mixed: paths.len() != clips.len(),
        clips,
        engines: engines.clone(),
        settings: settings.clone(),
        width: settings.width.unwrap_or(0),
        height: settings.height.unwrap_or(0),
        options: Options::default(),
        send,
        watch: None,
        running: None,
        key: None,
        due: Instant::now(),
        preview_cancel: Arc::default(),
        receiver: None,
        texture: None,
        sample_bytes: 0,
        error: String::new(),
    }));
    loop {
        settings.active()?;
        match wait.recv_timeout(Duration::from_millis(120)) {
            Ok(job) => return Ok(job),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                anyhow::bail!("Frame extraction cancelled")
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}
impl Picker {
    fn configured(&self) -> Settings {
        let mut options = self.options.clone();
        if options.mode == Mode::Single {
            options.end = None;
        }
        Settings {
            frames: Some(options),
            width: (self.width > 0).then_some(self.width),
            height: (self.height > 0).then_some(self.height),
            ..self.settings.clone()
        }
    }
    fn count(&self) -> Option<usize> {
        self.clips.iter().try_fold(0usize, |total, clip| {
            total.checked_add(self.options.estimate(clip)?)
        })
    }
    fn duration(&self) -> Option<f64> {
        self.clips
            .iter()
            .filter_map(|clip| clip.duration)
            .reduce(f64::min)
    }
    fn validate(&self) -> Result<()> {
        self.configured().check()?;
        if let Some(duration) = self.duration() {
            ensure!(
                self.options.start < duration,
                "Choose a timestamp before the shortest clip ends"
            );
        }
        Ok(())
    }
    fn preview_key(&self) -> PreviewKey {
        (
            self.settings.target.clone(),
            self.options.start.to_bits(),
            self.width,
            self.height,
            self.settings.quality,
        )
    }
    fn sample(&mut self, ctx: &Context) {
        let now = Instant::now();
        let key = self.preview_key();
        if self.key.as_ref() != Some(&key) {
            self.preview_cancel.store(true, Ordering::Relaxed);
            self.receiver = None;
            self.sample_bytes = 0;
            self.due = now + Duration::from_millis(165);
            self.key = Some(key);
            self.error.clear();
        }
        if self.sample_bytes > 0 || !self.error.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        if now < self.due {
            return;
        }
        if let Some(rx) = &self.receiver {
            match rx.try_recv() {
                Ok(Ok((img, bytes))) => {
                    let pixels = ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    );
                    self.texture =
                        Some(ctx.load_texture("video-frame", pixels, TextureOptions::LINEAR));
                    self.sample_bytes = bytes;
                }
                Ok(Err(err)) => self.error = err,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => self.error = "Could not preview the selected frame".into(),
            }
            self.receiver = None;
        } else {
            let (tx, rx) = mpsc::channel();
            self.preview_cancel = Arc::default();
            let mut s = self.configured();
            s.cancel = self.preview_cancel.clone();
            s.frames.as_mut().unwrap().completed = Arc::default();
            let path = self.path.clone();
            let engines = self.engines.clone();
            self.receiver = Some(rx);
            thread::spawn(move || {
                let _ = tx.send(frames::preview(&path, &s, &engines).map_err(|e| format!("{e:#}")));
            });
        }
    }
    fn show(&mut self, ui: &mut Ui, t: Palette) {
        let first = &self.clips[0];
        let total = self.clips.len();
        let details = format!(
            "{} × {}   ·   {}   ·   {}",
            first.width,
            first.height,
            first
                .fps
                .map_or("Variable rate".into(), |v| format!("{v:.2} fps")),
            first
                .duration
                .map_or("Length unknown".into(), |v| format!("{v:.2} s"))
        );
        ui.horizontal(|ui| {
            ui.label(RichText::new(short(&basename(&self.path), 30)).font(bold(14.)));
            if total > 1 {
                ui.colored_label(t.accent, format!("+ {}", total - 1));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.colored_label(t.sub, details);
            });
        });
        if let Some(progress) = &self.running {
            let n = progress.upgrade().map_or(0, |v| v.load(Ordering::Relaxed));
            if let Some(count) = self.count() {
                ui.add(
                    ProgressBar::new((n as f32 / count.max(1) as f32).min(0.999))
                        .text(format!("{n} frames written   ·   about {count} total")),
                );
            } else {
                ui.label(format!("{n} frames written"));
            }
            ui.label("Cancel to discard the unfinished output.");
            return;
        }
        self.sample(ui.ctx());
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 160.), Sense::hover());
        ui.painter().rect_filled(area, 8., rgb(0x0d111a));
        if let Some(tex) = &self.texture {
            let size = tex.size_vec2();
            let bounds = Rect::from_center_size(
                area.center(),
                size * (area.width() / size.x).min(area.height() / size.y),
            );
            ui.painter().image(
                tex.id(),
                bounds,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        if self.sample_bytes == 0 {
            ui.painter()
                .rect_filled(area, 8., Color32::from_black_alpha(145));
            label(
                ui.painter(),
                area.center(),
                Align2::CENTER_CENTER,
                if self.error.is_empty() {
                    "Loading preview…"
                } else {
                    "Preview unavailable"
                },
                14.,
                Color32::WHITE,
                false,
            );
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.options.mode, Mode::Single, "Single frame");
            ui.selectable_value(&mut self.options.mode, Mode::All, "All frames");
            ui.selectable_value(&mut self.options.mode, Mode::Seconds, "Every N seconds");
            ui.selectable_value(&mut self.options.mode, Mode::Stride, "Every N frames");
        });
        let single = self.options.mode == Mode::Single;
        let limit = self.duration();
        let max = limit.unwrap_or(86400.);
        ui.horizontal(|ui| {
            ui.label(if single { "Timestamp" } else { "Start" });
            ui.spacing_mut().slider_width = if single { 370. } else { 195. };
            ui.add(
                Slider::new(&mut self.options.start, 0.0..=(max - 0.001).max(0.))
                    .max_decimals(3)
                    .suffix(" s"),
            );
            if !single {
                let mut bounded = self.options.end.is_some();
                if ui.checkbox(&mut bounded, "End").changed() {
                    self.options.end = bounded.then_some(limit.unwrap_or(self.options.start + 10.));
                }
                if let Some(end) = &mut self.options.end {
                    ui.add(
                        DragValue::new(end)
                            .speed(0.05)
                            .range(0.0..=max)
                            .max_decimals(3)
                            .suffix(" s"),
                    );
                } else {
                    ui.colored_label(t.sub, "End of clip");
                }
            }
        });
        if matches!(self.options.mode, Mode::Seconds | Mode::Stride) {
            ui.horizontal(|ui| {
                ui.label("Save one frame every");
                if self.options.mode == Mode::Seconds {
                    ui.add(
                        DragValue::new(&mut self.options.seconds)
                            .speed(0.05)
                            .range(0.001..=86400.)
                            .max_decimals(3)
                            .suffix(" seconds"),
                    );
                } else {
                    ui.add(
                        DragValue::new(&mut self.options.stride)
                            .range(1..=1_000_000)
                            .suffix(" frames"),
                    );
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label("Format");
            for fmt in ["png", "jpg", "webp"] {
                ui.add_enabled_ui(!self.mixed, |ui| {
                    ui.selectable_value(&mut self.settings.target, fmt.into(), fmt.to_uppercase());
                });
            }
            ui.separator();
            ui.label(if self.settings.target == "png" {
                "Lossless compression"
            } else {
                "Quality"
            });
            ui.add(Slider::new(&mut self.settings.quality, 1..=100));
        });
        ui.horizontal(|ui| {
            ui.label("Max size");
            for (name, value) in [("Width", &mut self.width), ("Height", &mut self.height)] {
                ui.label(name);
                ui.add(
                    DragValue::new(value)
                        .range(0..=32768)
                        .custom_formatter(|n, _| {
                            if n == 0. {
                                "Auto".into()
                            } else {
                                format!("{n:.0} px")
                            }
                        }),
                );
            }
            ui.colored_label(t.sub, "Keep aspect ratio");
        });
        let valid = self.validate();
        if let Err(err) = &valid {
            ui.colored_label(RED, err.to_string());
        } else if !self.error.is_empty() {
            ui.colored_label(RED, short(&self.error, 76))
                .on_hover_text(&self.error);
        } else if !single {
            let file = format!("frame_000001.{}", self.settings.target);
            let name = short(
                &self.path.file_stem().unwrap_or_default().to_string_lossy(),
                26,
            );
            ui.colored_label(
                t.sub,
                if self.settings.zip {
                    format!("{name}.zip  /  frames  /  {file}")
                } else {
                    format!("{name}_frames  /  {file}")
                },
            );
        }
        ui.separator();
        let enabled = valid.is_ok()
            && self.sample_bytes > 0
            && self.key.as_ref() == Some(&self.preview_key());
        let stat = if self.sample_bytes == 0 {
            if self.error.is_empty() {
                "Calculating estimate…"
            } else {
                "No estimate available"
            }
            .to_owned()
        } else if let Some(count) = self.count() {
            let unit = if count == 1 { "frame" } else { "frames" };
            let mb = count as f64 * self.sample_bytes as f64 / 1e6;
            format!("About {count} {unit}   ·   {mb:.2} MB")
        } else {
            format!(
                "Count unknown   ·   {:.2} MB per frame",
                self.sample_bytes as f64 / 1e6
            )
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(stat).font(bold(14.))).on_hover_text(
                "Estimated from the preview and frame rate. Actual sizes and timing may vary.",
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let title = if single {
                    "Save frame"
                } else {
                    "Extract frames"
                };
                let action = Button::new(RichText::new(title).color(t.on_accent()).font(bold(14.)))
                    .min_size(vec2(145., 35.))
                    .fill(t.accent)
                    .corner_radius(8.);
                if ui.add_enabled(enabled, action).clicked() {
                    // Only the worker keeps a strong reference during extraction.
                    let job = self.configured();
                    self.running = Some(Arc::downgrade(&self.options.completed));
                    self.options.completed = Arc::default();
                    let _ = self.send.send(job);
                    ui.ctx().request_repaint();
                }
            });
        });
    }
}
impl Desktop {
    pub(super) fn poll_frames(&mut self, ctx: &Context) {
        if CACHE
            .get()
            .and_then(|v| v.lock().ok())
            .is_some_and(|v| v.probing)
        {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        while let Some(req) = self.frames.front() {
            if req
                .watch
                .as_ref()
                .is_some_and(|w| w.load(Ordering::Relaxed))
            {
                req.settings.cancel.store(true, Ordering::Relaxed);
            }
            if req.settings.cancel.load(Ordering::Relaxed)
                || req.running.as_ref().is_some_and(|w| w.strong_count() == 0)
            {
                self.frames.pop_front();
                if self.modal == Some(Dialog::Frames) {
                    self.modal = None;
                }
                continue;
            }
            if req.running.is_some() || req.watch.is_some() {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
            if self.picker.is_none()
                && !matches!(self.modal, Some(Dialog::Required | Dialog::Delete))
            {
                self.modal = Some(Dialog::Frames);
            }
            break;
        }
    }
    pub(super) fn frame_panel(&mut self, ui: &mut Ui, t: Palette) {
        if let Some(picker) = self.frames.front_mut() {
            // Keep the controls visible when replacing the much shorter engine prompt.
            if ui.ctx().content_rect().height() >= 600. {
                picker.show(ui, t);
            } else {
                let height = (ui.ctx().content_rect().height() - 125.).max(180.);
                ScrollArea::vertical()
                    .min_scrolled_height(height)
                    .max_height(height)
                    .show(ui, |ui| picker.show(ui, t));
            }
        }
    }
    pub(super) fn cancel_frames(&mut self) {
        if let Some(req) = self.frames.pop_front() {
            req.settings.cancel.store(true, Ordering::Relaxed);
        }
        self.modal = None;
    }
}
