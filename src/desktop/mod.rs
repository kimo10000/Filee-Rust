mod art;
mod dialogs;
#[cfg(windows)]
mod gesture;
mod panel;
use art::*;
use eframe::egui::*;
use filee_rs::{
    Settings,
    batch::{self, Outcome},
    catalog::{self, Engines, detect},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{self, Receiver},
    },
    thread,
    time::Duration,
};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Dialog {
    History,
    Engines,
    Options,
    Formats,
}
enum Update {
    Item(Outcome),
    Done(Result<(), String>),
}
struct Desktop {
    engines: Engines,
    settings: Settings,
    queue: Vec<PathBuf>,
    results: Vec<Outcome>,
    history: Vec<Outcome>,
    rx: Option<Receiver<Update>>,
    dark: bool,
    page: usize,
    modal: Option<Dialog>,
    status: String,
    error: bool,
    page_text: String,
    split: u32,
    max_width: u32,
    max_height: u32,
    search: String,
    #[cfg(windows)]
    overlay: gesture::Gesture,
}
fn configure(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "DejaVu Bold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/DejaVuSans-Bold.ttf"
        ))),
    );
    let mut family = fonts.families[&FontFamily::Proportional].clone();
    family.insert(0, "DejaVu Bold".into());
    fonts
        .families
        .insert(FontFamily::Name("Bold".into()), family);
    ctx.set_fonts(fonts);
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}
fn icon() -> IconData {
    let w = 64;
    let mut data = vec![0; w * w * 4];
    for i in 0..3 {
        for y in 0..12 {
            for x in 0..[47, 35, 19][i] {
                let idx = ((y + 8 + 18 * i) * w + x + 11 - y / 2) * 4;
                data[idx..idx + 4]
                    .copy_from_slice(&[MINT, rgb(0x52bdaf), rgb(0x7e9cff)][i].to_array())
            }
        }
    }
    IconData {
        rgba: data,
        width: w as u32,
        height: w as u32,
    }
}
pub fn open(inputs: Vec<PathBuf>, e: Engines) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Filee  •  Offline converter")
            .with_inner_size([1090., 724.])
            .with_min_inner_size([895., 640.])
            .with_icon(icon())
            .with_drag_and_drop(true),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Filee Rust",
        options,
        Box::new(move |cc| {
            configure(&cc.egui_ctx);
            Ok(Box::new(Desktop::new(inputs, e)))
        }),
    )
    .map_err(|err| {
        anyhow::anyhow!("Cannot open desktop window: {err}. Run filee help for command-line usage.")
    })
}
fn reveal(path: &Path) {
    let parent = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(Path::new("."))
    };
    let tool = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(tool).arg(parent).spawn();
}
fn basename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn short(s: &str, n: usize) -> String {
    let len = s.chars().count();
    if len <= n {
        return s.to_string();
    }
    format!(
        "{}…{}",
        s.chars().take(n - 9).collect::<String>(),
        s.chars().skip(len - 8).collect::<String>()
    )
}
impl Desktop {
    fn new(inputs: Vec<PathBuf>, engines: Engines) -> Self {
        let mut app = Self {
            engines,
            settings: Settings::default(),
            queue: vec![],
            results: vec![],
            history: vec![],
            rx: None,
            dark: true,
            page: 0,
            modal: None,
            status: String::new(),
            error: false,
            page_text: String::new(),
            split: 0,
            max_width: 0,
            max_height: 0,
            search: String::new(),
            #[cfg(windows)]
            overlay: Default::default(),
        };
        app.add(inputs);
        app
    }
    fn busy(&self) -> bool {
        self.rx.is_some()
    }
    fn choices(&self, incoming: &[PathBuf]) -> Vec<&'static str> {
        if self.queue.is_empty() && incoming.is_empty() {
            return PREVIEW.to_vec();
        }
        let mut kinds = self
            .queue
            .iter()
            .chain(incoming)
            .map(|p| detect(p))
            .collect::<Vec<_>>();
        kinds.sort_unstable();
        kinds.dedup();
        let mut options = self.engines.choices(&kinds);
        if kinds.len() == 1
            && catalog::PIXELS.contains(&kinds[0].as_str())
            && let Some(k) = catalog::PIXELS.iter().find(|k| **k == kinds[0])
        {
            options.push(*k)
        }
        if kinds.iter().all(|k| catalog::category(k) == "image") {
            let first = ["jpg", "webp", "png", "pdf", "gif", "ico", "bmp", "tiff"];
            options.sort_by_key(|t| first.iter().position(|v| v == t).unwrap_or(100));
        }
        options
    }
    fn reset_view(&mut self) {
        self.results.clear();
        self.status.clear();
        self.error = false;
        self.page = 0;
        let choices = self.choices(&[]);
        if !choices.contains(&self.settings.target.as_str())
            || (!self.queue.is_empty()
                && self.queue.iter().all(|p| detect(p) == self.settings.target))
        {
            self.settings.target = choices.first().unwrap_or(&"zip").to_string();
        }
        self.focus_selected(&choices);
    }
    fn focus_selected(&mut self, choices: &[&str]) {
        let per = choices
            .len()
            .div_ceil(choices.len().div_ceil(8).max(1))
            .max(1);
        self.page = choices
            .iter()
            .position(|v| *v == self.settings.target)
            .unwrap_or(0)
            / per;
    }
    fn add(&mut self, inputs: Vec<PathBuf>) {
        if self.busy() {
            return;
        }
        for p in inputs {
            let p = dunce::canonicalize(&p).unwrap_or(p);
            if !self.queue.contains(&p) {
                self.queue.push(p)
            }
        }
        self.reset_view()
    }
    fn browse(&mut self) {
        if let Some(files) = rfd::FileDialog::new().pick_files() {
            self.add(files)
        }
    }
    fn select(&mut self, f: &str) {
        if self.settings.target != f {
            self.settings.target = f.into();
            self.status.clear();
            self.results.clear();
            self.error = false;
        }
    }
    fn start(&mut self) {
        if self.busy() || self.queue.is_empty() {
            return;
        }
        let mut s = self.settings.clone();
        s.cancel = Default::default();
        self.settings.cancel = s.cancel.clone();
        if s.target != "pdf" {
            s.merge = false
        }
        if s.target == "pdf" && self.split > 0 {
            s.split_every = Some(self.split as usize)
        }
        if self.queue.iter().all(|p| detect(p) == "pdf")
            && !self.page_text.trim().is_empty()
            && !catalog::PACK.contains(&s.target.as_str())
        {
            s.pages = Some(self.page_text.clone());
        }
        if self.max_width != 0 {
            s.width = Some(self.max_width)
        }
        if self.max_height != 0 {
            s.height = Some(self.max_height)
        }
        let files = self.queue.clone();
        let engines = self.engines.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.status.clear();
        self.error = false;
        self.results.clear();
        thread::spawn(move || {
            let run = || -> anyhow::Result<()> {
                let paths = batch::expand(&files, true, &s)?;
                anyhow::ensure!(!paths.is_empty(), "No matching files");
                batch::run(&paths, &s, &engines, |_, out| {
                    let _ = tx.send(Update::Item(out.clone()));
                })?;
                Ok(())
            };
            let _ = tx.send(Update::Done(run().map_err(|e| format!("{e:#}"))));
        });
    }
    fn poll(&mut self, ctx: &Context) {
        if let Some(rx) = &self.rx {
            ctx.request_repaint_after(Duration::from_millis(70));
            let mut done = None;
            loop {
                match rx.try_recv() {
                    Ok(Update::Item(item)) => {
                        self.history.insert(0, item.clone());
                        self.history.truncate(60);
                        self.results.push(item);
                    }
                    Ok(Update::Done(result)) => {
                        done = Some(result);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        done = Some(Err("Conversion worker stopped".into()));
                        break;
                    }
                }
            }
            if let Some(result) = done {
                self.rx = None;
                let count = self.results.iter().map(|o| o.outputs.len()).sum::<usize>();
                let skipped = self.results.iter().filter(|o| o.state == "skipped").count();
                let failed = self.results.iter().filter(|o| o.failed()).count();
                self.error = failed > 0 || result.is_err();
                self.status = if let Err(e) = result {
                    e
                } else if failed > 0 {
                    format!("{failed} failed   ·   {count} saved   ·   See history")
                } else if skipped > 0 {
                    format!("{count} saved   ·   {skipped} skipped")
                } else {
                    format!(
                        "{count} {} saved",
                        if count == 1 { "file" } else { "files" }
                    )
                };
            }
        }
    }
    fn top(&mut self, ui: &Ui, r: Rect, t: Palette) {
        let p = ui.painter();
        let y = r.top() + 35.;
        logo(p, pos2(r.left() + 32., y - 15.), 1.);
        label(
            p,
            pos2(r.left() + 78., y),
            Align2::LEFT_CENTER,
            "Filee",
            26.,
            t.fg,
            true,
        );
        let badge = box_at(r.left() + 156., y - 10., 51., 21.);
        p.rect_filled(badge, 5., blend(t.bg, t.accent, 0.10));
        label(
            p,
            badge.center(),
            Align2::CENTER_CENTER,
            "RUST",
            10.5,
            t.accent,
            true,
        );
        let x = r.right() - 28.;
        glyph(p, pos2(x - 390., y), 18., "shield", t.accent);
        label(
            p,
            pos2(x - 374., y),
            Align2::LEFT_CENTER,
            "Local only",
            13.,
            t.sub,
            false,
        );
        line(p, pos2(x - 284., y - 11.), pos2(x - 284., y + 11.), t.line);
        for (key, icon, title, offset, dialog) in [
            ("history", "history", "History", 266., Dialog::History),
            ("engines", "engine", "Engines", 154., Dialog::Engines),
        ] {
            if button(
                ui,
                key,
                box_at(x - offset, y - 18., 105., 36.),
                title,
                icon,
                Color32::TRANSPARENT,
                t.fg,
            )
            .clicked()
            {
                self.modal = Some(dialog)
            }
        }
        if button(
            ui,
            "theme",
            box_at(x - 35., y - 17., 35., 35.),
            "",
            if t.dark { "sun" } else { "moon" },
            t.field,
            t.sub,
        )
        .on_hover_text("Change theme")
        .clicked()
        {
            self.dark = !self.dark
        }
        line(
            p,
            pos2(r.left(), r.top() + 70.),
            pos2(r.right(), r.top() + 70.),
            t.line,
        );
    }
    fn wheel(
        &mut self,
        ui: &Ui,
        r: Rect,
        t: Palette,
        options: &[&'static str],
        dropping: bool,
    ) -> Option<&'static str> {
        let p = ui.painter_at(r);
        let pages = options.len().div_ceil(8).max(1);
        self.page = self.page.min(pages - 1);
        let next = |page: usize| (page + 1) % pages;
        let prev = |page: usize| (page + pages - 1) % pages;
        if self.modal.is_none() && !self.busy() {
            let (tab, delta) = ui.input(|i| {
                (
                    i.key_pressed(Key::Tab),
                    if i.pointer.hover_pos().is_some_and(|p| r.contains(p)) {
                        i.raw_scroll_delta.y
                    } else {
                        0.
                    },
                )
            });
            if tab || delta < -4. {
                self.page = next(self.page)
            } else if delta > 4. {
                self.page = prev(self.page)
            }
        }
        let o = r.center() - vec2(0., 14.);
        let radius = ((r.height() - 140.) / 2.)
            .min((r.width() - 84.) / 2.)
            .min(292.);
        let opts = side(options, self.page);
        let cursor = ui.ctx().pointer_latest_pos();
        let hover = cursor
            .and_then(|pt| hit(o, radius, pt, opts))
            .filter(|_| self.modal.is_none() && !self.busy());
        for row in 0..(r.height() / 21.) as usize {
            for col in 0..(r.width() / 21.) as usize {
                let point = r.min + vec2(col as f32 * 21. + 14., row as f32 * 21. + 12.);
                let fade = ((point.distance(o) - radius) / 100.).clamp(0., 1.);
                p.circle_filled(
                    point,
                    0.95,
                    blend(t.bg, t.sub, if t.dark { 0.23 } else { 0.31 } * (1. - fade)),
                );
            }
        }
        let sel = if self.queue.is_empty() || dropping {
            ""
        } else {
            &self.settings.target
        };
        ring(&p, o, radius, opts, sel, hover, t);
        if let Some(fmt) = hover {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if ui.input(|i| i.pointer.primary_clicked()) {
                self.select(fmt)
            }
        }
        let scale = (radius / 225.).clamp(0.79, 1.13);
        file_stack(&p, o - vec2(0., 41. * scale), 1.05 * scale, t);
        let caption = if dropping {
            "Release to add".into()
        } else if self.busy() {
            "Converting…".into()
        } else {
            match self.queue.len() {
                0 => "Drop files here".into(),
                1 => "1 file ready".into(),
                n => format!("{n} files ready"),
            }
        };
        label(
            &p,
            o + vec2(0., 12. * scale),
            Align2::CENTER_CENTER,
            caption,
            18. * scale,
            t.fg,
            true,
        );
        let browse =
            Rect::from_center_size(o + vec2(0., 55. * scale), vec2(143., 37.) * scale.max(0.9));
        if !self.busy()
            && button(
                ui,
                "browse",
                browse,
                if self.queue.is_empty() {
                    "Browse files"
                } else {
                    "Add files"
                },
                "plus",
                MINT,
                NIGHT,
            )
            .clicked()
        {
            self.browse()
        }
        let foot = pos2(o.x, r.bottom() - 41.);
        if pages == 1 {
            label(
                &p,
                foot,
                Align2::CENTER_CENTER,
                if self.queue.is_empty() {
                    "Drop a file to see compatible formats"
                } else {
                    "Choose a format on the wheel"
                },
                13.5,
                t.sub,
                false,
            );
        } else {
            if button(
                ui,
                "prev",
                Rect::from_center_size(foot - vec2(83., 0.), vec2(32., 32.)),
                "",
                "left",
                t.field,
                t.sub,
            )
            .clicked()
            {
                self.page = prev(self.page)
            }
            if button(
                ui,
                "next",
                Rect::from_center_size(foot + vec2(83., 0.), vec2(32., 32.)),
                "",
                "right",
                t.field,
                t.sub,
            )
            .clicked()
            {
                self.page = next(self.page)
            }
            label(
                &p,
                foot,
                Align2::CENTER_CENTER,
                format!("{} / {}    ·    Tab", self.page + 1, pages),
                13.,
                t.sub,
                true,
            );
        }
        hover
    }
    fn draw(&mut self, ctx: &Context) {
        self.poll(ctx);
        let t = Palette::new(self.dark);
        if ctx.style().visuals.dark_mode != t.dark {
            ctx.set_visuals(if t.dark {
                Visuals::dark()
            } else {
                Visuals::light()
            })
        }
        let (dropped, hovered) = ctx.input(|i| {
            (
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>(),
                i.raw
                    .hovered_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>(),
            )
        });
        let incoming = if dropped.is_empty() {
            &hovered
        } else {
            &dropped
        };
        let titles = self.choices(incoming);
        let available = self.choices(&[]);
        let mut hot = None;
        CentralPanel::default()
            .frame(Frame::NONE.fill(t.bg))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                self.top(ui, r, t);
                let w = (r.width() * 0.407).clamp(368., 496.);
                let right = box_at(r.right() - w - 26., r.top() + 94., w, r.height() - 120.);
                let left = Rect::from_min_max(
                    pos2(r.left(), r.top() + 71.),
                    pos2(right.left(), r.bottom()),
                );
                hot = self.wheel(ui, left, t, &titles, !incoming.is_empty());
                self.panel(ui, right, t, &available);
            });
        if !self.busy() && self.modal.is_none() {
            if !dropped.is_empty() {
                self.add(dropped);
                if let Some(f) = hot {
                    self.select(f);
                    self.start()
                }
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::O)) {
                self.browse()
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Enter)) {
                self.start()
            }
        }
        if self.modal.is_some() {
            self.dialogs(ctx, t, &available)
        }
        #[cfg(windows)]
        self.gesture(ctx, t);
    }
}
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.draw(ctx)
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.settings.cancel.store(true, Ordering::Relaxed)
    }
}
#[cfg(test)]
mod tests;
