//! Shared by the Home picker and platform drop targets. Never include the
//! user's pending Home list when choosing formats for an external drag.
use super::*;
use std::time::Instant;

fn group(kinds: &[String]) -> &'static str {
    let mut kinds = kinds.iter().map(|kind| catalog::category(kind));
    let first = kinds.next().unwrap_or("image");
    if kinds.all(|k| k == first) {
        first
    } else {
        "mixed"
    }
}
pub(super) fn action(files: &[PathBuf], t: &str) -> &'static str {
    if files.len() > 1 && catalog::PACK.contains(&t) {
        return "Compress";
    }
    if catalog::frame_target(t)
        && files
            .iter()
            .any(|p| catalog::category(&detect(p)) == "video")
    {
        return "Extract frames";
    }
    let Some(first) = files.first() else {
        return "Convert";
    };
    let label = catalog::action(&detect(first), t);
    if files
        .iter()
        .skip(1)
        .all(|p| catalog::action(&detect(p), t) == label)
    {
        label
    } else {
        "Convert"
    }
}
pub(super) fn choices(files: &[PathBuf], engines: &Engines, prefs: &Profile) -> Vec<&'static str> {
    if files.is_empty() {
        return PREVIEW.to_vec();
    }
    let mut kinds = files.iter().map(|p| detect(p)).collect::<Vec<_>>();
    kinds.sort_unstable();
    kinds.dedup();
    let mut options = engines.selectable(&kinds, crate::packs::enabled());
    if kinds.len() == 1
        && let Some(k) = catalog::PIXELS.iter().find(|k| **k == kinds[0])
    {
        options.push(*k);
    }
    let group = group(&kinds);
    if kinds.iter().any(|k| catalog::category(k) == "video") {
        video::filter_streams(files, engines, &mut options);
    }
    if group == "image" {
        let first = if kinds == ["jpg"] {
            [
                "png", "webp", "pdf", "jpg", "txt", "ico", "bmp", "tiff", "avif", "gif",
            ]
        } else {
            [
                "jpg", "webp", "pdf", "png", "txt", "ico", "bmp", "tiff", "avif", "gif",
            ]
        };
        options.sort_by_key(|t| first.iter().position(|v| v == t).unwrap_or(100));
    }
    if let Some(order) = prefs.order.get(group) {
        options.sort_by_key(|t| order.iter().position(|v| v == t).unwrap_or(usize::MAX));
    }
    options
}

#[derive(Clone, Copy, Default)]
pub(super) struct Pointer {
    pub at: Pos2,
    pub press: Option<Pos2>,
    pub down: bool,
    pub modifier: bool,
    pub tab: bool,
    pub escape: bool,
}

/// Keep the Ctrl state from button-down through the first movement. Windows
/// updates the asynchronous button flag after calling the mouse observer.
/// A matching release always finishes the press. Expire a lost release too.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(super) struct Press {
    origin: Option<Pos2>,
    armed: bool,
    until: Option<Instant>,
    movement: Option<Pos2>,
}
#[cfg(any(windows, test))]
impl Press {
    pub fn begin(&mut self, origin: Pos2, ctrl: bool, now: Instant) {
        *self = Self {
            origin: Some(origin),
            armed: ctrl,
            until: Some(now + Duration::from_millis(500)),
            movement: None,
        };
    }
    pub fn moved(&mut self, point: Pos2, now: Instant) {
        self.armed = true;
        self.movement = Some(point);
        self.until = Some(now + Duration::from_millis(500));
    }
    pub fn merge(&mut self, input: &mut Pointer, now: Instant) {
        if self.until.is_none() {
            return;
        }
        if input.down {
            self.until = Some(now + Duration::from_millis(180));
        } else if self.until.is_some_and(|until| now >= until) {
            *self = Self::default();
            return;
        }
        input.down = true;
        input.modifier |= self.armed;
        input.press = self.origin.take();
        if let Some(point) = self.movement.take() {
            input.at = point;
        }
    }
}

#[derive(Default)]
pub(super) struct Trigger {
    start: Option<Pos2>,
    pub center: Option<Pos2>,
    pub page: usize,
    released: Option<Instant>,
    held_tab: bool,
    blocked: bool,
}
impl Trigger {
    #[cfg(any(not(windows), test))]
    pub fn sample(&mut self, pt: Pos2, held: bool, tab: bool, esc: bool, now: Instant) -> bool {
        self.observe(
            Pointer {
                at: pt,
                press: None,
                down: held,
                modifier: held,
                tab,
                escape: esc,
            },
            Vec2::splat(7.),
            now,
        )
    }
    /// Keep the target alive briefly after button-up. Some window systems
    /// post the drop on the following iteration of the event loop.
    pub fn observe(&mut self, input: Pointer, threshold: Vec2, now: Instant) -> bool {
        if input.escape && self.center.is_some() {
            self.cancel();
            return false;
        }
        if !input.down {
            self.start = None;
            self.blocked = false;
            if self.center.is_some()
                && now.duration_since(*self.released.get_or_insert(now))
                    > Duration::from_millis(280)
            {
                *self = Self::default();
            }
        } else {
            if input.press.is_some() || self.released.is_some() {
                *self = Self {
                    start: input.press,
                    ..Default::default()
                };
            }
            if self.blocked {
                return false;
            }
            // Track the primary button separately. Ctrl may come after the
            // drag has moved, and can be released before the file is dropped.
            self.released = None;
            let from = *self.start.get_or_insert(input.at);
            let delta = (input.at - from).abs();
            if input.modifier
                && self.center.is_none()
                && (delta.x > threshold.x || delta.y > threshold.y)
            {
                self.center = Some(input.at);
            }
        }
        self.flip(input.tab)
    }

    pub fn flip(&mut self, tab: bool) -> bool {
        let flip = tab && !self.held_tab;
        self.held_tab = tab;
        flip && self.center.is_some()
    }

    #[cfg(any(windows, test))]
    pub fn show_at(&mut self, center: Pos2) {
        *self = Self {
            center: Some(center),
            ..Default::default()
        };
    }
    pub fn turn(&mut self, len: usize, delta: isize) {
        let pages = len.div_ceil(8).max(1) as isize;
        self.page = (self.page as isize + delta).rem_euclid(pages) as usize;
    }
    pub fn cancel(&mut self) {
        *self = Self {
            blocked: true,
            ..Default::default()
        }
    }
}

pub(super) fn worker(files: Vec<PathBuf>, s: Settings, engines: Engines) -> Receiver<Update> {
    worker_with_wake(files, s, engines, || {})
}

pub(super) fn worker_with_wake(
    files: Vec<PathBuf>,
    s: Settings,
    engines: Engines,
    wake: impl Fn() + Send + Sync + 'static,
) -> Receiver<Update> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let send = |event| {
            if tx.send(event).is_ok() {
                wake();
            }
        };
        let run = || -> anyhow::Result<()> {
            let paths = batch::expand(&files, true, &s)?;
            anyhow::ensure!(!paths.is_empty(), "No matching files");
            let engines = engines::ask(&paths, &s, &engines, |request| {
                send(Update::Need(request));
            })?;
            let mut s = video::configure_job(&paths, &s, &engines, |req| {
                send(Update::Frames(req));
            })?;
            s.track_outputs = true;
            // Count the jobs after expansion, deduplication and any user prompts.
            send(Update::Started(batch::job_count(&paths, &s)));
            batch::run(&paths, &s, &engines, |_, out| {
                send(Update::Item(out.clone()));
            })?;
            Ok(())
        };
        send(Update::Done(run().map_err(|e| format!("{e:#}"))));
    });
    rx
}

// The native overlay is a per-pixel-alpha drop target. Keep its drawing code
// platform independent so its geometry and text rendering can be tested on Linux.
#[cfg(any(windows, test))]
pub mod popup {
    use super::*;
    use resvg::{tiny_skia, usvg};
    use std::{
        collections::VecDeque,
        f32::consts::{FRAC_PI_2, TAU},
        fmt::Write,
        time::Duration,
    };
    pub const SIZE: f32 = 344.;
    const RADIUS: f32 = 157.;
    const GAP: f32 = 2.5;
    pub fn target(pos: Pos2, opts: &[&'static str]) -> Option<&'static str> {
        let center = pos2(SIZE / 2., SIZE / 2.);
        let format = hit(center, RADIUS, pos, opts)?;
        // The painted dividers and the blank outer rim also cancel a drop.
        let v = pos - center;
        let radius = v.length();
        let step = TAU / opts.len() as f32;
        let from_edge = ((v.angle() + FRAC_PI_2).rem_euclid(step) - step / 2.).abs();
        (radius <= RADIUS && from_edge * radius >= GAP / 2.).then_some(format)
    }

    // Keep the target stationary and interactive during the short fade.
    pub fn opacity(elapsed: Duration) -> u8 {
        let remaining = (1. - elapsed.as_secs_f32() / 0.08).max(0.);
        255 - (140. * remaining * remaining).round() as u8
    }
    #[derive(PartialEq, Clone, Copy, Debug)]
    pub enum Meter {
        Percent(u32),
        Busy(u8),
        Stopping,
        Error,
    }

    // Both the layered bitmap and the Windows hit test use these logical
    // dimensions. CSS-style pill ends must not accept clicks in the corners.
    const BUTTON_Y: f32 = 35.;
    const HALF_WIDTH: f32 = 43.;
    const HALF_HEIGHT: f32 = 15.;
    pub fn cancel_hit(point: Pos2) -> bool {
        let delta = point - pos2(SIZE / 2., SIZE / 2. + BUTTON_Y);
        let x = (delta.x.abs() - (HALF_WIDTH - HALF_HEIGHT)).max(0.);
        x * x + delta.y * delta.y <= HALF_HEIGHT * HALF_HEIGHT
    }

    #[derive(PartialEq, Clone, Default, Debug)]
    pub struct View {
        pub dark: bool,
        pub accent: crate::profile::Accent,
        pub options: Vec<&'static str>,
        pub hot: Option<&'static str>,
        pub caption: String,
        pub hint: String,
        pub progress: Option<Meter>,
        pub cancel_hot: bool,
    }
    impl View {
        pub fn can_cancel(&self) -> bool {
            matches!(self.progress, Some(Meter::Percent(_) | Meter::Busy(_)))
        }
    }
    pub fn fonts() -> usvg::Options<'static> {
        let mut opts = usvg::Options::default();
        opts.fontdb_mut()
            .load_font_data(include_bytes!("../../assets/DejaVuSans-Bold.ttf").to_vec());
        opts
    }

    /// Cache a page's recent hover states in the exact byte order consumed
    /// by UpdateLayeredWindow. Limit memory on high-DPI monitors.
    #[derive(Default)]
    pub struct Frames {
        size: u32,
        entries: VecDeque<(View, Vec<u8>)>,
    }
    impl Frames {
        pub fn pixels(
            &mut self,
            view: &View,
            size: u32,
            fonts: &usvg::Options<'_>,
        ) -> Option<&[u8]> {
            if self.size != size {
                self.entries.clear();
                self.size = size;
            }
            if let Some(index) = self.entries.iter().position(|(v, _)| v == view) {
                self.entries.swap(0, index);
            } else {
                let mut pixels = render(view, size, fonts)?.take();
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                let limit = (12 * 1024 * 1024 / pixels.len()).clamp(1, 9);
                self.entries.truncate(limit - 1);
                self.entries.push_front((view.clone(), pixels));
            }
            Some(&self.entries.front()?.1)
        }
    }

    pub fn render(v: &View, size: u32, fonts: &usvg::Options<'_>) -> Option<tiny_skia::Pixmap> {
        let (bg, fg, edge, muted, accent) = if v.dark {
            ("#212332", "#fafafa", "#373a50", "#bbc0dd", "#756cd0")
        } else {
            ("#ffffff", "#282637", "#ecebf3", "#65627d", "#756bcb")
        };
        let custom = format!("#{:06x}", v.accent.rgb(false));
        let accent = if v.accent == crate::profile::Accent::Classic {
            accent
        } else {
            &custom
        };
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="344" height="344" viewBox="-172 -172 344 344"><g font-family="DejaVu Sans" font-weight="700" text-anchor="middle" fill="{fg}">"#
        );
        let text = |s: &mut String, x: f32, y: f32, font: i32, color: &str, msg: &str| {
            let safe = msg
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let _ = write!(
                s,
                r#"<text x="{x}" y="{y}" fill="{color}" font-size="{font}">{safe}</text>"#
            );
        };
        if let Some(meter) = v.progress {
            let (fraction, angle) = match meter {
                Meter::Percent(n) => (n.min(100) as f32 / 100., -90),
                Meter::Busy(step) => (0.22, i32::from(step) * 30 - 90),
                Meter::Stopping | Meter::Error => (0., 0),
            };
            let dash = TAU * 74. * fraction;
            write!(svg, r#"<circle r="86" fill="{bg}" stroke="{edge}"/><circle r="74" stroke="{edge}" stroke-width="6" fill="none"/>"#).ok()?;
            if fraction > 0. {
                write!(svg, r#"<circle r="74" stroke="{accent}" stroke-width="6" fill="none" stroke-dasharray="{dash} 500" transform="rotate({angle})" stroke-linecap="round"/>"#).ok()?;
            }
            if v.can_cancel() {
                let font = if matches!(meter, Meter::Percent(_)) {
                    30
                } else {
                    17
                };
                text(&mut svg, 0., -11., font, fg, &v.caption);
                text(&mut svg, 0., 10., 12, muted, &v.hint);
                let (fill, ink) = match (v.cancel_hot, v.dark) {
                    (true, _) => ("#b21d39", "#ffffff"),
                    (_, true) => ("#492934", "#ffb1bc"),
                    _ => ("#ffe6ea", "#9b1732"),
                };
                write!(svg, r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{HALF_HEIGHT}" fill="{fill}"/>"#,
                       -HALF_WIDTH, BUTTON_Y - HALF_HEIGHT, HALF_WIDTH * 2., HALF_HEIGHT * 2.).ok()?;
                text(&mut svg, 0., BUTTON_Y + 4., 13, ink, "Cancel");
            }
        } else if v.options.is_empty() {
            // The explicit Show wheel action has no formats until a file
            // arrives. Keep a generous OLE hit area around a compact prompt.
            write!(svg, r#"<rect x="-172" y="-172" width="344" height="344" fill="{bg}" fill-opacity=".01"/>
                <rect x="-122" y="-78" width="244" height="142" rx="18" fill="{bg}" stroke="{edge}" stroke-width="2"/>
                <path d="M-14 -38 V-31 Q-14 -27 -10 -27 H10 Q14 -27 14 -31 V-38 M0 -54 V-35 M-7 -42 L0 -35 L7 -42" stroke="{accent}" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#).ok()?;
        } else {
            write!(svg, r#"<circle r="159" fill="{bg}"/>"#).ok()?;
            let step = TAU / v.options.len().max(1) as f32;
            for (i, key) in v.options.iter().enumerate() {
                let a = i as f32 * step - FRAC_PI_2;
                let hot = Some(*key) == v.hot;
                let color = if hot { accent } else { edge };
                let mut points = String::new();
                for (r, dir) in [(if hot { 163. } else { RADIUS }, 1.), (RADIUS * 0.58, -1.)] {
                    for n in 0..=64 {
                        let theta = a + dir * (n as f32 / 64. - 0.5) * (step - GAP / r);
                        write!(points, "{:.2},{:.2} ", theta.cos() * r, theta.sin() * r).ok()?;
                    }
                }
                write!(svg, r#"<polygon points="{points}" fill="{color}"/>"#).ok()?;
                text(
                    &mut svg,
                    124. * a.cos(),
                    124. * a.sin() + 5.,
                    if key.len() > 5 { 11 } else { 14 },
                    if hot { "white" } else { fg },
                    &key.to_uppercase(),
                );
            }
        }
        if !v.can_cancel() {
            text(
                &mut svg,
                0.,
                -1.,
                if v.progress.is_some() { 15 } else { 17 },
                fg,
                &v.caption,
            );
            text(&mut svg, 0., 21., 12, muted, &v.hint);
        }
        svg.push_str("</g></svg>");
        let tree = usvg::Tree::from_str(&svg, fonts).ok()?;
        let mut pixels = tiny_skia::Pixmap::new(size, size)?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(size as f32 / SIZE, size as f32 / SIZE),
            &mut pixels.as_mut(),
        );
        Some(pixels)
    }
}
