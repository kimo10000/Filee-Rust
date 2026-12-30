mod art;
mod dialogs;
mod engines;
#[cfg(windows)]
mod explorer;
#[cfg(windows)]
pub use explorer::explorer_files;
#[cfg(not(windows))]
mod floating;
#[cfg(windows)]
mod gesture;
mod history;
mod home;
mod panel;
mod preferences;
mod quick;
#[cfg(windows)]
mod startup;
#[cfg(windows)]
pub use startup::migrate_startup;
mod state;
#[cfg(windows)]
mod updates;
mod video;
use crate::profile::{self, Profile};
use state::{Background, Notice};

use crate::{
    Settings,
    batch::{self, Outcome},
    catalog::{self, Engines, detect},
};
use art::*;
use eframe::egui::*;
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
    Delete,
    Frames,
    Engines,
    Required,
    #[cfg(windows)]
    Updates,
    Options,
    Formats,
    General,
    Toolbar,
    Presets,
    Watch,
    Crop,
}
enum Update {
    Started(usize),
    Need(engines::Request),
    Frames(Box<video::Picker>),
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
    tab: preferences::Tab,
    status: String,
    error: bool,
    page_text: String,
    split: u32,
    max_width: u32,
    max_height: u32,
    search: String,
    prefs: Profile,
    background: Background,
    downloads: engines::Downloads,
    frames: std::collections::VecDeque<Box<video::Picker>>,
    files: history::Manager,
    #[cfg(windows)]
    updates: updates::Updates,
    home: bool,
    picker: Option<Pos2>,
    quick_job: bool,
    job_count: usize,
    save_path: Option<PathBuf>,
    preset_name: String,
    preset_message: String,
    category: String,
    watch_target: String,
    recursive: bool,
    split_parts: bool,
    crop: Option<home::Crop>,
    thumbs: home::Thumbnails,
    #[cfg(windows)]
    tray: Option<gesture::Tray>,
    #[cfg(windows)]
    tray_launch: bool,
    #[cfg(windows)]
    startup: startup::Control,
    #[cfg(windows)]
    pending_hide: bool,
    #[cfg(windows)]
    quit: bool,
    #[cfg(not(windows))]
    floating: floating::Floating,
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
fn logo_pixels() -> &'static resvg::tiny_skia::Pixmap {
    use resvg::{tiny_skia, usvg};
    static LOGO: std::sync::OnceLock<tiny_skia::Pixmap> = std::sync::OnceLock::new();
    LOGO.get_or_init(|| {
        let tree = usvg::Tree::from_data(
            include_bytes!("../../assets/rile.svg"),
            &usvg::Options::default(),
        )
        .expect("embedded Rile icon");
        let mut pixels = tiny_skia::Pixmap::new(64, 64).unwrap();
        resvg::render(
            &tree,
            tiny_skia::Transform::identity(),
            &mut pixels.as_mut(),
        );
        pixels
    })
}
fn icon() -> IconData {
    let pixels = logo_pixels();
    IconData {
        rgba: pixels
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect(),
        width: pixels.width(),
        height: pixels.height(),
    }
}
pub fn open(inputs: Vec<PathBuf>, e: Engines) -> anyhow::Result<()> {
    run(inputs, e, false, false)
}

/// The standalone Windows app starts in the notification area. Explicit
/// inputs go to the batch window. The installed shortcut opens Home.
#[cfg(windows)]
pub fn launch(inputs: Vec<PathBuf>, e: Engines) -> anyhow::Result<()> {
    if inputs.len() == 1 && inputs[0] == Path::new(startup::ARG) {
        return run(Vec::new(), e, true, false);
    }
    if inputs.len() == 1 && inputs[0] == Path::new("--home") {
        return open(Vec::new(), e);
    }
    if inputs.len() == 1 && inputs[0] == Path::new("--engines") {
        return run(Vec::new(), e, false, true);
    }
    run(inputs, e, true, false)
}

fn run(
    inputs: Vec<PathBuf>,
    e: Engines,
    _standalone: bool,
    choose_engines: bool,
) -> anyhow::Result<()> {
    #[cfg(windows)]
    let tray_only = _standalone && inputs.is_empty();
    #[cfg(windows)]
    {
        gesture::prepare_dpi();
        if inputs.is_empty() && gesture::reopen(!tray_only)? {
            return Ok(());
        }
    }
    let mut app = Desktop::new(inputs, e);
    #[cfg(windows)]
    {
        app.startup.standalone = _standalone;
    }
    app.restore();
    if choose_engines {
        app.modal = Some(Dialog::Engines);
    }
    #[cfg(windows)]
    if tray_only {
        app.tray_launch = true;
        match app.wait_for_home() {
            Ok(true) => {}
            result => {
                app.shutdown();
                return result.map(|_| ());
            }
        }
    }
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Rile  •  Offline converter")
            .with_inner_size([1090., 724.])
            .with_min_inner_size([895., 640.])
            .with_icon(icon())
            .with_drag_and_drop(true),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Rile",
        options,
        Box::new(move |cc| {
            configure(&cc.egui_ctx);
            app.attach_window(cc);
            Ok(Box::new(app))
        }),
    )
    .map_err(|err| {
        anyhow::anyhow!("Cannot open desktop window: {err}. Run rile help for command-line usage.")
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
            dark: false,
            page: 0,
            modal: None,
            tab: preferences::Tab::default(),
            status: String::new(),
            error: false,
            page_text: String::new(),
            split: 0,
            max_width: 0,
            max_height: 0,
            search: String::new(),
            prefs: Profile::default(),
            background: Background::default(),
            downloads: engines::Downloads::default(),
            frames: Default::default(),
            files: Default::default(),
            #[cfg(windows)]
            updates: Default::default(),
            home: inputs.is_empty(),
            picker: None,
            quick_job: false,
            job_count: 0,
            save_path: None,
            preset_name: String::new(),
            preset_message: String::new(),
            category: "image".into(),
            watch_target: "webp".into(),
            recursive: false,
            split_parts: false,
            crop: None,
            thumbs: Default::default(),
            #[cfg(windows)]
            tray: None,
            #[cfg(windows)]
            tray_launch: false,
            #[cfg(windows)]
            startup: startup::Control::default(),
            #[cfg(windows)]
            pending_hide: false,
            #[cfg(windows)]
            quit: false,
            #[cfg(not(windows))]
            floating: Default::default(),
        };
        app.add(inputs);
        app
    }
    fn busy(&self) -> bool {
        self.rx.is_some()
    }
    fn choices(&self, incoming: &[PathBuf]) -> Vec<&'static str> {
        let mut files = self.queue.clone();
        files.extend_from_slice(incoming);
        quick::choices(&files, &self.engines, &self.prefs)
    }
    fn reset_view(&mut self) {
        if self.queue.is_empty() {
            self.settings.output.clone_from(&self.prefs.defaults.output);
        }
        self.crop = None;
        self.settings.crop = None;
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
    fn focus_selected(&mut self, choices: &[&'static str]) {
        self.page = (0..choices.len().div_ceil(8))
            .find(|p| side(choices, *p).contains(&self.settings.target.as_str()))
            .unwrap_or(0);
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
    fn configured(&self) -> Settings {
        let mut s = self.settings.clone();
        s.width = (self.max_width != 0).then_some(self.max_width);
        s.height = (self.max_height != 0).then_some(self.max_height);
        s
    }
    fn start(&mut self) {
        if self.busy() || self.queue.is_empty() {
            return;
        }
        let mut s = self.configured();
        s.cancel = Default::default();
        self.settings.cancel = s.cancel.clone();
        if s.target != "pdf" {
            s.merge = false
        }
        if s.target == "pdf" && self.split > 0 {
            if self.split_parts {
                s.split_parts = Some(self.split as usize)
            } else {
                s.split_every = Some(self.split as usize)
            }
        }
        if self.queue.iter().all(|p| detect(p) == "pdf")
            && !self.page_text.trim().is_empty()
            && !catalog::PACK.contains(&s.target.as_str())
        {
            s.pages = Some(self.page_text.clone());
        }
        self.launch(s, false);
    }
    fn launch(&mut self, s: Settings, quick: bool) {
        self.quick_job = quick;
        self.job_count = 0;
        self.settings.cancel = s.cancel.clone();
        self.rx = Some(quick::worker(self.queue.clone(), s, self.engines.clone()));
        self.status.clear();
        self.results.clear();
        self.error = false;
    }
    fn poll(&mut self, ctx: &Context) {
        self.background_events(ctx);
        if let Some(rx) = &self.rx {
            ctx.request_repaint_after(Duration::from_millis(70));
            let mut done = None;
            loop {
                match rx.try_recv() {
                    Ok(Update::Started(count)) => self.job_count = count,
                    Ok(Update::Frames(req)) => self.frames.push_back(req),
                    Ok(Update::Need(req)) => self.downloads.requests.push_back(req),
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
                } else if let [job] = self.results.as_slice()
                    && let [output] = job.outputs.as_slice()
                    && output.is_dir()
                    && let Some(Some(id)) = job.receipts.first()
                {
                    let noun = if id.files == 1 { "file" } else { "files" };
                    format!("{} {noun} saved in one folder", id.files)
                } else {
                    format!(
                        "{count} {} saved",
                        if count == 1 { "file" } else { "files" }
                    )
                };
                if (self.quick_job || self.prefs.collect) && !self.error {
                    self.queue.clear();
                    self.settings.output.clone_from(&self.prefs.defaults.output);
                    self.settings.crop = None;
                    self.home = true;
                }
                self.quick_job = false;
                self.save_profile();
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
            "Rile",
            26.,
            t.fg,
            true,
        );
        let badge = box_at(r.left() + 144., y - 10., 51., 21.);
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
        #[cfg(windows)]
        if self.updates.available() {
            self.update_link(ui, box_at(r.left() + 211., y - 17., 176., 34.), t);
        }
        let x = r.right() - 28.;
        if button(
            ui,
            "home",
            box_at(x - 396., y - 18., 100., 36.),
            "Home",
            "left",
            t.field,
            t.fg,
        )
        .clicked()
        {
            self.home = true;
        }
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
            self.dark = !self.dark;
            self.save_profile();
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
        } else if let Some(target) = hover
            && !self.queue.is_empty()
        {
            quick::action(&self.queue, target).to_owned()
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
                t.accent,
                t.on_accent(),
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
        self.poll_downloads();
        self.poll(ctx);
        self.poll_files(ctx);
        if !matches!(self.modal, Some(Dialog::Frames | Dialog::Delete)) {
            self.advance_requests();
        }
        self.poll_frames(ctx);
        #[cfg(windows)]
        self.poll_updates(ctx);
        #[cfg(windows)]
        if self.modal != Some(Dialog::General)
            || ctx.input(|i| i.events.contains(&Event::WindowFocused(true)))
        {
            self.startup.refresh();
        }
        let t = Palette::new(self.dark, self.prefs.accent);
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
        if self.home {
            self.home_view(ctx, t, dropped, !hovered.is_empty());
            if self.modal.is_some() {
                self.dialogs(ctx, t, &self.choices(&[]));
            }
            return;
        }
        let titles = self.choices(incoming);
        let available = self.choices(&[]);
        if !self.queue.is_empty()
            && !self.busy()
            && !available.contains(&self.settings.target.as_str())
        {
            self.select(available.first().copied().unwrap_or("zip"));
        }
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
    }
}
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.draw(ctx);
        #[cfg(not(windows))]
        self.floating_view(ctx);
        #[cfg(windows)]
        self.handle_close(ctx);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_profile();
        self.shutdown();
    }
}
impl Desktop {
    fn shutdown(&mut self) {
        self.background.stop_all();
        #[cfg(windows)]
        if let Some(tray) = self.tray.take() {
            tray.shutdown();
        }
        self.settings.cancel.store(true, Ordering::Relaxed)
    }
}
#[cfg(test)]
mod tests;
