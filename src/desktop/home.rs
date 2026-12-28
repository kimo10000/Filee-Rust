use super::*;
use std::collections::HashMap;

pub(super) struct Crop {
    image: TextureHandle,
    selection: [f32; 4],
    anchor: Option<Pos2>,
}
#[derive(Default)]
pub(super) struct Thumbnails {
    cache: HashMap<PathBuf, Option<TextureHandle>>,
    loading: Option<Receiver<(PathBuf, Option<ColorImage>)>>,
}
fn preview(path: &Path, limit: u32) -> Option<ColorImage> {
    let img = crate::preview(path, limit).ok()?;
    Some(ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    ))
}
impl Thumbnails {
    fn get(&mut self, ctx: &Context, path: &Path) -> Option<&TextureHandle> {
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok((p, img)) => {
                    self.cache.insert(
                        p,
                        img.map(|i| ctx.load_texture("thumbnail", i, TextureOptions::LINEAR)),
                    );
                    self.loading = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.loading = None,
                _ => ctx.request_repaint_after(Duration::from_millis(60)),
            }
        }
        if self.cache.len() > 90 {
            self.cache.clear();
        }
        if self.loading.is_none()
            && !self.cache.contains_key(path)
            && catalog::native_image(&detect(path))
        {
            let (tx, rx) = mpsc::channel();
            let p = path.to_owned();
            self.loading = Some(rx);
            thread::spawn(move || {
                let img = preview(&p, 104);
                let _ = tx.send((p, img));
            });
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        self.cache.get(path).and_then(Option::as_ref)
    }
}

fn open_result(path: &Path) {
    // Only request a viewer for conversion outputs. In particular, never
    // execute a script, a link, or an arbitrary file mentioned in history.
    if path.is_dir()
        || !matches!(
            catalog::category(&detect(path)),
            "image" | "pdf" | "audio" | "video" | "data" | "document" | "ebook"
        ) && detect(path) != "txt"
    {
        reveal(path);
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::{
            Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
            w,
        };
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the verb and absolute filename are terminated UTF-16 strings.
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                w!("open"),
                wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
    #[cfg(not(windows))]
    let _ = std::process::Command::new(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    })
    .arg(path)
    .spawn();
}
impl Desktop {
    pub(super) fn can_gesture(&self) -> bool {
        #[cfg(windows)]
        {
            self.tray_health()
                .is_some_and(|health| health.drop_error.is_none())
        }
        #[cfg(not(windows))]
        {
            self.floating.available()
        }
    }
    fn sidebar(&mut self, ui: &Ui, r: Rect, t: Palette) {
        let p = ui.painter();
        p.rect_filled(r, 0, t.panel);
        line(p, r.right_top(), r.right_bottom(), t.line);
        let c = r.min + vec2(40., 49.);
        for i in 0..8 {
            let angle = i as f32 * std::f32::consts::FRAC_PI_4;
            let ink = if i == 7 {
                rgb(0x2eb888)
            } else {
                blend(rgb(0x5647bc), rgb(0xb2aafa), i as f32 / 8.)
            };
            p.line_segment(
                [c + Vec2::angled(angle) * 9., c + Vec2::angled(angle) * 15.],
                Stroke::new(6_f32, ink),
            );
        }
        label(
            p,
            c + vec2(33., -9.),
            Align2::LEFT_CENTER,
            "Filee",
            21.,
            t.fg,
            true,
        );
        label(
            p,
            c + vec2(33., 15.),
            Align2::LEFT_CENTER,
            "Drag, drop, converted.",
            12.,
            t.sub,
            false,
        );
        for (i, (name, icon, dialog)) in [
            ("Home", "home", None),
            ("Batch list", "queue", None),
            ("General", "settings", Some(Dialog::General)),
            ("Donut toolbar", "donut", Some(Dialog::Toolbar)),
            ("Presets", "presets", Some(Dialog::Presets)),
            ("Watch folders", "folder", Some(Dialog::Watch)),
            ("Engines", "engine", Some(Dialog::Engines)),
            ("History", "history", Some(Dialog::History)),
        ]
        .into_iter()
        .enumerate()
        {
            let row = box_at(
                r.left() + 13.,
                r.top() + 94. + i as f32 * 45.,
                r.width() - 26.,
                39.,
            );
            let b = ui
                .interact(row, ui.id().with(("nav", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let active = i == 0;
            if active || b.hovered() {
                p.rect_filled(
                    row,
                    9.,
                    if active {
                        blend(t.panel, t.accent, 0.14)
                    } else {
                        t.field
                    },
                );
            }
            let ink = if active { t.accent } else { t.fg };
            glyph(p, pos2(row.left() + 22., row.center().y), 19., icon, ink);
            label(
                p,
                pos2(row.left() + 44., row.center().y),
                Align2::LEFT_CENTER,
                name,
                14.,
                ink,
                active,
            );
            let count = match i {
                1 => self.queue.len(),
                5 => self.background.running.len(),
                _ => 0,
            };
            if count > 0 {
                label(
                    p,
                    pos2(row.right() - 12., row.center().y),
                    Align2::RIGHT_CENTER,
                    count,
                    12.,
                    t.accent,
                    true,
                );
            }
            if b.clicked() {
                if i == 1 {
                    self.home = false;
                } else {
                    self.modal = dialog;
                }
                self.preset_message.clear();
            }
        }
        let y = r.bottom() - 101.;
        if button(
            ui,
            "theme",
            box_at(r.left() + 16., y, r.width() - 32., 36.),
            if t.dark { "Light theme" } else { "Dark theme" },
            if t.dark { "sun" } else { "moon" },
            t.field,
            t.fg,
        )
        .clicked()
        {
            self.dark = !self.dark;
            self.save_profile();
        }
        glyph(
            p,
            pos2(r.left() + 32., r.bottom() - 32.),
            17.,
            "shield",
            t.sub,
        );
        label(
            p,
            pos2(r.left() + 48., r.bottom() - 32.),
            Align2::LEFT_CENTER,
            concat!("Rust   ·   v", env!("CARGO_PKG_VERSION")),
            12.,
            t.sub,
            false,
        );
    }
    fn recents(&mut self, ui: &mut Ui, r: Rect, t: Palette) {
        let mut child = ui.new_child(UiBuilder::new().max_rect(r));
        if self.history.is_empty() {
            let p = child.painter();
            glyph(p, r.left_top() + vec2(13., 19.), 21., "history", t.sub);
            label(
                p,
                r.left_top() + vec2(34., 19.),
                Align2::LEFT_CENTER,
                "Your converted files will appear here.",
                14.,
                t.sub,
                false,
            );
            return;
        }
        ScrollArea::vertical().id_salt("home-history").show_rows(
            &mut child,
            64.,
            self.history.len(),
            |ui, range| {
                for idx in range {
                    let row = &self.history[idx];
                    let (r, _) = ui
                        .allocate_exact_size(vec2(ui.available_width() - 10., 60.), Sense::hover());
                    let p = ui.painter();
                    p.rect(
                        r,
                        10.,
                        t.panel,
                        Stroke::new(1_f32, t.line),
                        StrokeKind::Inside,
                    );
                    let dest = row.outputs.first();
                    let path = dest.unwrap_or(&row.source);
                    let icon =
                        Rect::from_center_size(pos2(r.left() + 32., r.center().y), vec2(40., 40.));
                    let kind = detect(path);
                    let color = t.tint(tone(&kind));
                    p.rect_filled(icon, 8., blend(t.panel, color, 0.12));
                    if let Some(texture) = dest.and_then(|p| self.thumbs.get(ui.ctx(), p)) {
                        let size = texture.size_vec2();
                        let thumb =
                            Rect::from_center_size(icon.center(), size * (40. / size.max_elem()));
                        p.image(
                            texture.id(),
                            thumb,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    } else {
                        glyph(p, icon.center(), 23., catalog::category(&kind), color)
                    }
                    let width = ((r.width() - 260.) / 9.) as usize;
                    let point = pos2(r.left() + 66., r.center().y);
                    label(
                        p,
                        point - vec2(0., 10.),
                        Align2::LEFT_CENTER,
                        short(&basename(path), width.max(16)),
                        14.,
                        t.fg,
                        true,
                    );
                    let hint = if let Some(e) = &row.error {
                        e.clone()
                    } else if dest.is_none() {
                        row.state.clone()
                    } else {
                        format!(
                            "{}   →   {}     ·     {} saved",
                            detect(&row.source).to_uppercase(),
                            kind.to_uppercase(),
                            row.outputs.len()
                        )
                    };
                    label(
                        p,
                        point + vec2(0., 11.),
                        Align2::LEFT_CENTER,
                        short(&hint, width.max(16)),
                        12.,
                        if row.failed() { RED } else { t.sub },
                        false,
                    );
                    if let Some(path) = dest {
                        if button(
                            ui,
                            ("open", idx),
                            box_at(r.right() - 158., r.center().y - 16., 78., 32.),
                            "Open",
                            "",
                            t.field,
                            t.fg,
                        )
                        .on_hover_text(path.display().to_string())
                        .clicked()
                        {
                            open_result(path)
                        }
                        if button(
                            ui,
                            ("reveal", idx),
                            box_at(r.right() - 63., r.center().y - 16., 46., 32.),
                            "",
                            "folder",
                            t.field,
                            t.fg,
                        )
                        .on_hover_text("Show in folder")
                        .clicked()
                        {
                            reveal(path)
                        }
                    } else if button(
                        ui,
                        ("detail", idx),
                        box_at(r.right() - 105., r.center().y - 16., 88., 32.),
                        "Details",
                        "",
                        t.field,
                        t.fg,
                    )
                    .clicked()
                    {
                        self.modal = Some(Dialog::History);
                    }
                }
            },
        );
    }
    pub(super) fn home_add(&mut self, files: Vec<PathBuf>, pt: Pos2) {
        if self.busy() || files.is_empty() {
            return;
        }
        let append = !self.queue.is_empty();
        self.add(files);
        if self.prefs.collect || append {
            self.home = false;
        } else {
            self.page = 0;
            self.picker = Some(pt);
        }
    }
    fn choose_now(&mut self, ctx: &Context, t: Palette, center: Pos2) {
        let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("picker")));
        let screen = ctx.content_rect();
        let center = center.clamp(screen.min + vec2(211., 211.), screen.max - vec2(211., 211.));
        p.rect_filled(screen, 0., Color32::from_black_alpha(110));
        let choices = self.choices(&[]);
        let pages = choices.len().div_ceil(8).max(1);
        let (delta, tab, escape, clicked) = ctx.input(|i| {
            (
                i.raw_scroll_delta.y,
                i.key_pressed(Key::Tab),
                i.key_pressed(Key::Escape),
                i.pointer.primary_clicked(),
            )
        });
        if tab || delta < -4. {
            self.page = (self.page + 1) % pages;
        }
        if delta > 4. {
            self.page = (self.page + pages - 1) % pages;
        }
        let opts = side(&choices, self.page);
        let pointer = ctx.pointer_latest_pos();
        let hit = pointer.and_then(|pt| hit(center, 184., pt, opts));
        ring(&p, center, 184., opts, "", hit, t);
        let title = if let Some(key) = hit {
            format!("To {}", key.to_uppercase())
        } else if self.queue.len() == 1 {
            short(&basename(&self.queue[0]), 16)
        } else {
            format!("{} files", self.queue.len())
        };
        label(
            &p,
            center - vec2(0., 21.),
            Align2::CENTER_CENTER,
            title,
            15.,
            t.fg,
            true,
        );
        label(
            &p,
            center + vec2(0., 5.),
            Align2::CENTER_CENTER,
            if hit.is_some() {
                "Click to convert"
            } else {
                "Batch options"
            },
            13.,
            t.accent,
            true,
        );
        label(
            &p,
            center + vec2(0., 30.),
            Align2::CENTER_CENTER,
            if pages > 1 {
                format!("Tab    {} / {pages}", self.page + 1)
            } else {
                "Esc to close".into()
            },
            12.,
            t.sub,
            false,
        );
        if escape || clicked {
            self.picker = None;
            if !escape && let Some(key) = hit {
                let mut s = self.prefs.quick(key);
                s.target = key.into();
                self.launch(s, true);
            } else if !escape && pointer.is_some_and(|pt| pt.distance(center) < 107.) {
                self.home = false;
            } else {
                self.queue.clear();
                self.reset_view();
            }
        }
    }
    pub(super) fn home_view(
        &mut self,
        ctx: &Context,
        t: Palette,
        files: Vec<PathBuf>,
        hovered: bool,
    ) {
        let picker = self.picker;
        let can_add = picker.is_none() && self.modal.is_none() && !self.busy();
        let mut browse = can_add && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::O));
        let view = ctx.content_rect();
        let mut anchor = view.center();
        CentralPanel::default()
            .frame(Frame::NONE.fill(t.bg))
            .show(ctx, |ui| {
                if picker.is_some() {
                    ui.disable();
                }
                let r = ui.max_rect();
                let nav = box_at(r.left(), r.top(), 221., r.height());
                self.sidebar(ui, nav, t);
                let l = nav.right() + 32.;
                let right = r.right() - 32.;
                let p = ui.painter();
                label(
                    p,
                    pos2(l, r.top() + 44.),
                    Align2::LEFT_CENTER,
                    "Home",
                    25.,
                    t.fg,
                    true,
                );
                let active = self.prefs.gesture && self.can_gesture();
                #[cfg(windows)]
                self.windows_controls(ui, t, right, r.top() + 44.);
                #[cfg(not(windows))]
                if active {
                    let text = if cfg!(target_os = "macos") {
                        "Option + drag on"
                    } else {
                        "Ctrl + drag on"
                    };
                    p.circle_filled(pos2(right - 117., r.top() + 44.), 4., rgb(0x27b686));
                    label(
                        p,
                        pos2(right - 103., r.top() + 44.),
                        Align2::LEFT_CENTER,
                        text,
                        13.,
                        t.sub,
                        false,
                    );
                }
                let zone = box_at(l, r.top() + 83., right - l, 228.);
                anchor = zone.center() + vec2(0., 6.);
                let hot = hovered || ctx.pointer_latest_pos().is_some_and(|p| zone.contains(p));
                let response = ui
                    .interact(zone, ui.id().with("dropzone"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                p.rect(
                    zone,
                    22.,
                    blend(t.bg, t.accent, if hot { 0.14 } else { 0.075 }),
                    Stroke::new(
                        1.8_f32,
                        blend(t.bg, t.accent, if hot { 0.65 } else { 0.24 }),
                    ),
                    StrokeKind::Inside,
                );
                let c = zone.center();
                let mark = c - vec2(0., 49.);
                p.circle_filled(mark, 32., blend(t.bg, t.accent, 0.18));
                if self.busy() {
                    let count = self.results.len();
                    let jobs = if self.settings.merge {
                        1
                    } else {
                        self.queue.len().max(1)
                    };
                    let fraction = (count as f32 / jobs as f32).min(1.);
                    p.circle_stroke(mark, 30., (4., t.field));
                    let angle = ctx.input(|i| i.time) as f32 * 3.;
                    p.add(Shape::line(
                        (0..=48)
                            .map(|n| {
                                mark + Vec2::angled(angle + n as f32 / 48. * (1.2 + 5. * fraction))
                                    * 30.
                            })
                            .collect(),
                        Stroke::new(4_f32, t.accent),
                    ));
                    label(
                        p,
                        mark,
                        Align2::CENTER_CENTER,
                        format!("{count}/{jobs}"),
                        13.,
                        t.fg,
                        true,
                    );
                    ctx.request_repaint_after(Duration::from_millis(32));
                } else {
                    glyph(p, mark, 31., "upload", t.accent);
                }
                label(
                    p,
                    c + vec2(0., 9.),
                    Align2::CENTER_CENTER,
                    if self.busy() {
                        "Converting files…"
                    } else if hovered {
                        "Release to choose a format"
                    } else {
                        "Drop files here"
                    },
                    18.,
                    t.fg,
                    true,
                );
                let hint = if self.busy() {
                    "Click to cancel"
                } else if self.prefs.collect {
                    "Click to browse or drop files to collect them in the batch list."
                } else if active {
                    if cfg!(target_os = "macos") {
                        "Click to browse or hold Option while dragging files in Finder."
                    } else if cfg!(windows) {
                        "Click to browse or hold Ctrl while dragging files in Explorer."
                    } else {
                        "Click to browse or hold Ctrl while dragging files on X11."
                    }
                } else {
                    "Click to browse, then choose a format on the donut."
                };
                label(
                    p,
                    c + vec2(0., 42.),
                    Align2::CENTER_CENTER,
                    hint,
                    14.,
                    t.sub,
                    false,
                );
                if !self.busy() && !self.prefs.collect {
                    label(
                        p,
                        c + vec2(0., 66.),
                        Align2::CENTER_CENTER,
                        "Tab or scroll to see more formats.",
                        13.,
                        t.sub,
                        false,
                    );
                }
                if response.clicked() {
                    if self.busy() {
                        self.settings.cancel.store(true, Ordering::Relaxed)
                    } else if can_add {
                        browse = true;
                    }
                }
                let header = zone.bottom() + 47.;
                label(
                    p,
                    pos2(l, header),
                    Align2::LEFT_CENTER,
                    "Recent conversions",
                    17.,
                    t.fg,
                    true,
                );
                if !self.history.is_empty()
                    && button(
                        ui,
                        "clear-history",
                        box_at(right - 72., header - 16., 72., 32.),
                        "Clear",
                        "",
                        Color32::TRANSPARENT,
                        t.sub,
                    )
                    .clicked()
                {
                    self.history.clear();
                    self.thumbs = Default::default();
                    self.status.clear();
                    self.save_profile();
                }
                let bottom = r.bottom() - 48.;
                self.recents(
                    ui,
                    Rect::from_min_max(pos2(l, header + 25.), pos2(right, bottom)),
                    t,
                );
                if !self.status.is_empty() {
                    let status = box_at(l, bottom + 3., right - l, 36.);
                    if button(
                        ui,
                        "last-status",
                        status,
                        &short(&self.status, ((right - l) / 9.) as usize),
                        if self.error { "history" } else { "check" },
                        Color32::TRANSPARENT,
                        if self.error { RED } else { t.accent },
                    )
                    .on_hover_text(&self.status)
                    .clicked()
                    {
                        self.modal = Some(Dialog::History);
                    }
                }
            });
        if let Some(center) = picker {
            self.choose_now(ctx, t, center);
        } else if can_add && !files.is_empty() {
            self.home_add(files, ctx.pointer_latest_pos().unwrap_or(anchor));
        } else if browse && let Some(files) = rfd::FileDialog::new().pick_files() {
            self.home_add(files, anchor);
        }
    }
}

impl Desktop {
    pub(super) fn open_crop(&mut self, ctx: &Context) {
        if let Some(path) = self.queue.first()
            && let Some(image) = preview(path, 850)
        {
            self.crop = Some(Crop {
                image: ctx.load_texture("crop-preview", image, TextureOptions::LINEAR),
                selection: self.settings.crop.unwrap_or([0., 0., 1., 1.]),
                anchor: None,
            });
            self.modal = Some(Dialog::Crop);
        } else {
            self.problem("Could not load the crop preview".into());
        }
    }
    fn crop_view(&mut self, ui: &mut Ui, t: Palette) {
        let Some(crop) = self.crop.as_mut() else {
            return;
        };
        ui.label("Drag a rectangle over the area to keep.");
        let size = crop.image.size_vec2();
        let size = size * (430. / size.x).min(325. / size.y);
        let (r, response) = ui.allocate_exact_size(size, Sense::drag());
        let p = ui.painter();
        p.image(
            crop.image.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        let to_local = |pt: Pos2| ((pt.clamp(r.min, r.max) - r.min) / r.size()).to_pos2();
        if response.drag_started() {
            crop.anchor = ui.input(|i| i.pointer.press_origin()).map(to_local);
        }
        if response.dragged()
            && let (Some(a), Some(pt)) = (crop.anchor, response.interact_pointer_pos())
        {
            let b = to_local(pt);
            if (b.x - a.x).abs() > 0.005 && (b.y - a.y).abs() > 0.005 {
                crop.selection = [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)];
            }
        }
        let [x, y, u, v] = crop.selection;
        let s = Rect::from_min_max(r.min + r.size() * vec2(x, y), r.min + r.size() * vec2(u, v));
        for outside in [
            Rect::from_min_max(r.min, pos2(r.right(), s.top())),
            Rect::from_min_max(pos2(r.left(), s.bottom()), r.max),
            Rect::from_min_max(pos2(r.left(), s.top()), s.left_bottom()),
            Rect::from_min_max(s.right_top(), pos2(r.right(), s.bottom())),
        ] {
            p.rect_filled(outside, 0., Color32::from_black_alpha(145));
        }
        p.rect_stroke(s, 1., (2., Color32::WHITE), StrokeKind::Inside);
        for f in [1. / 3., 2. / 3.] {
            let start = s.min + s.size() * f;
            let ink = Color32::from_white_alpha(100);
            line(p, pos2(start.x, s.top()), pos2(start.x, s.bottom()), ink);
            line(p, pos2(s.left(), start.y), pos2(s.right(), start.y), ink);
        }
        ui.horizontal(|ui| {
            for (name, ratio) in [
                ("Original", 0.),
                ("1∶1", 1.),
                ("4∶3", 4. / 3.),
                ("16∶9", 16. / 9.),
            ] {
                if ui.button(name).clicked() {
                    let (a, b) = if ratio == 0. {
                        (1., 1.)
                    } else {
                        (
                            (size.y * ratio / size.x).min(1.),
                            (size.x / ratio / size.y).min(1.),
                        )
                    };
                    crop.selection = [(1. - a) / 2., (1. - b) / 2., (1. + a) / 2., (1. + b) / 2.];
                }
            }
            if ui
                .button(RichText::new("Apply crop").color(t.accent))
                .clicked()
            {
                self.settings.crop = (crop.selection != [0., 0., 1., 1.]).then_some(crop.selection);
                self.modal = None;
            }
        });
    }
    pub(super) fn preference_view(&mut self, ui: &mut Ui, dialog: Dialog, t: Palette) {
        ui.spacing_mut().interact_size.y = 27.;
        match dialog {
            Dialog::General => {
                let gesture = self.can_gesture();
                let switched = ui
                    .add_enabled(
                        gesture,
                        Checkbox::new(
                            &mut self.prefs.gesture,
                            if cfg!(target_os = "macos") {
                                "Open the donut with Option + drag"
                            } else {
                                "Open the donut with Ctrl + drag"
                            },
                        ),
                    )
                    .changed();
                if switched {
                    self.save_profile();
                }
                #[cfg(not(windows))]
                if !gesture {
                    ui.small("Global drop is unavailable here. Drop files on Home instead.");
                }
                #[cfg(windows)]
                if self.tray_launch {
                    ui.small("Closing Home returns to the tray. Choose Quit Filee to exit.");
                } else if ui
                    .checkbox(
                        &mut self.prefs.tray,
                        "Keep Filee in the system tray after closing Home",
                    )
                    .changed()
                {
                    self.save_profile();
                }
                #[cfg(windows)]
                self.windows_status(ui);
                ui.checkbox(&mut self.prefs.collect, "Collect dropped files in a list");
                ui.checkbox(
                    &mut self.prefs.remember,
                    "Remember recent conversions on this device",
                );
                ui.small("Clear removes saved history. It leaves your converted files in place.");
                ui.separator();
                ui.label(RichText::new("Conversion defaults").font(bold(14.)));
                ui.horizontal(|ui| {
                    ui.label("Quality");
                    ui.add(Slider::new(&mut self.settings.quality, 1..=100).suffix("%"));
                });
                ui.horizontal(|ui| {
                    ui.label("Parallel jobs");
                    ui.add(DragValue::new(&mut self.settings.jobs).range(1..=16));
                });
                self.destination(ui);
                ui.small("Quick conversions number duplicate names or skip them. Replace applies only to the batch editor.");
                if ui.button("Conversion options").clicked() && !self.busy() {
                    self.modal = Some(Dialog::Options);
                }
                #[cfg(windows)]
                if ui.button("Quit Filee").clicked() {
                    self.quit = true;
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            }
            Dialog::Toolbar => self.toolbar_view(ui, t),
            Dialog::Watch => self.watch_view(ui, t),
            Dialog::Presets => self.presets_view(ui, t),
            Dialog::Crop => self.crop_view(ui, t),
            _ => {}
        }
    }
    fn destination(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Save to");
            let folder = self.settings.output.as_ref().map_or_else(
                || "Next to originals".into(),
                |p| short(&p.display().to_string(), 28),
            );
            if ui.button(folder).clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                self.settings.output = Some(path);
            }
            if self.settings.output.is_some() && ui.button("Reset").clicked() {
                self.settings.output = None;
            }
        });
    }
    fn presets_view(&mut self, ui: &mut Ui, t: Palette) {
        ui.label("Save an output format, image and PDF settings, and destination. Bind a saved preset to its format for quick drops.");
        ui.horizontal(|ui| {
            ComboBox::from_id_salt("preset-target")
                .width(90.)
                .selected_text(self.settings.target.to_uppercase())
                .show_ui(ui, |ui| {
                    for f in if self.queue.is_empty() {
                        catalog::TARGETS.to_vec()
                    } else {
                        self.choices(&[])
                    } {
                        ui.selectable_value(&mut self.settings.target, f.into(), f.to_uppercase());
                    }
                });
            ui.label("Quality");
            ui.add(
                DragValue::new(&mut self.settings.quality)
                    .range(1..=100)
                    .suffix("%"),
            );
            if ui.button("More options").clicked() {
                self.modal = Some(Dialog::Options);
            }
        });
        self.destination(ui);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.preset_name)
                    .desired_width(235.)
                    .hint_text("Preset name")
                    .char_limit(36),
            );
            if ui.button("Save preset").clicked() {
                let settings = self.configured();
                match self.prefs.add(&self.preset_name, &settings) {
                    Ok(()) => {
                        self.preset_message.clear();
                        self.preset_name.clear();
                        self.save_profile();
                    }
                    Err(e) => self.preset_message = e.to_string(),
                }
            }
        });
        if !self.preset_message.is_empty() {
            ui.colored_label(RED, &self.preset_message);
        }
        ui.separator();
        let choices = self.choices(&[]);
        let mut action = None;
        ScrollArea::vertical()
            .id_salt("preset-rows")
            .max_height(260.)
            .show(ui, |ui| {
                for (name, target, builtin) in self
                    .prefs
                    .presets
                    .iter()
                    .map(|(n, s)| (n.as_str(), s.target.as_str(), false))
                    .chain(crate::PRESETS.iter().map(|p| (p.id, p.target, true)))
                {
                    ui.horizontal(|ui| {
                        let selected = self.prefs.shortcuts.get(target).is_some_and(|s| s == name);
                        let compatible = self.queue.is_empty() || choices.contains(&target);
                        ui.add_sized(
                            [148., 24.],
                            Label::new(RichText::new(short(name, 18)).font(bold(12.)))
                                .halign(Align::Min),
                        )
                        .on_hover_text(name);
                        ui.colored_label(t.accent, target.to_uppercase());
                        if ui
                            .add_enabled(compatible && !self.busy(), Button::new("Apply"))
                            .clicked()
                        {
                            action = Some((0, name.to_owned(), target.to_owned()));
                        }
                        if ui
                            .selectable_label(selected, "Quick")
                            .on_hover_text("Use this preset on the donut")
                            .clicked()
                        {
                            action = Some((1, name.to_owned(), target.to_owned()));
                        }
                        if !builtin && ui.button("Delete").clicked() {
                            action = Some((2, name.to_owned(), target.to_owned()));
                        }
                    });
                }
            });
        if let Some((kind, id, target)) = action {
            if kind == 0 {
                if let Some(s) = self.prefs.preset(&id) {
                    self.apply(s);
                    self.modal = None;
                    self.home = false;
                }
            } else if kind == 1 {
                if self.prefs.shortcuts.get(&target) == Some(&id) {
                    self.prefs.shortcuts.remove(&target);
                } else {
                    self.prefs.shortcuts.insert(target, id);
                }
            } else {
                self.prefs.presets.remove(&id);
                self.prefs.shortcuts.retain(|_, name| name != &id);
            }
            self.save_profile();
        }
    }
    fn toolbar_view(&mut self, ui: &mut Ui, t: Palette) {
        ui.label("Drag a format to change its position on the donut. Incompatible formats are automatically hidden for each drop.");
        ui.horizontal(|ui| {
            ui.label("Input type");
            ComboBox::from_id_salt("toolbar-kind")
                .selected_text(&self.category)
                .show_ui(ui, |ui| {
                    for group in [
                        "image",
                        "pdf",
                        "text",
                        "document",
                        "spreadsheet",
                        "data",
                        "video",
                        "audio",
                        "ebook",
                        "archive",
                        "subtitle",
                        "other",
                        "mixed",
                    ] {
                        ui.selectable_value(&mut self.category, group.into(), group);
                    }
                });
            if ui.button("Reset order").clicked() {
                self.prefs.order.remove(&self.category);
            }
        });
        let mut order = self
            .prefs
            .order
            .get(&self.category)
            .cloned()
            .unwrap_or_default();
        order.retain(|k| catalog::TARGETS.contains(&k.as_str()));
        let mut formats = catalog::TARGETS.to_vec();
        if self.category != "mixed" {
            let inputs = catalog::formats()
                .into_iter()
                .filter(|f| catalog::category(f) == self.category)
                .collect::<Vec<_>>();
            formats.retain(|to| {
                inputs
                    .iter()
                    .any(|from| catalog::route(from, to, &self.engines).is_ok())
                    || catalog::PACK.contains(to)
                    || *to == "gz"
            });
        }
        if self.category == "image" {
            let first = [
                "jpg", "webp", "png", "pdf", "gif", "ico", "bmp", "tiff", "avif",
            ];
            formats.sort_by_key(|f| first.iter().position(|v| v == f).unwrap_or(100));
        }
        for f in formats {
            if !order.iter().any(|x| x == f) {
                order.push(f.to_owned());
            }
        }
        let mut swap = None;
        ScrollArea::vertical()
            .id_salt("sort-toolbar")
            .max_height(355.)
            .show(ui, |ui| {
                for (i, format) in order.iter().enumerate() {
                    let r = ui
                        .horizontal(|ui| {
                            ui.label(format!("{:02}", i + 1));
                            let response = ui
                                .add_sized(
                                    [208., 28.],
                                    Button::new(
                                        RichText::new(format.to_uppercase())
                                            .font(bold(13.))
                                            .color(t.tint(tone(format))),
                                    )
                                    .sense(Sense::drag()),
                                )
                                .on_hover_cursor(CursorIcon::Grab);
                            response.dnd_set_drag_payload(i);
                            if i > 0 && ui.button("Up").clicked() {
                                swap = Some((i, i - 1));
                            }
                            if i + 1 < order.len() && ui.button("Down").clicked() {
                                swap = Some((i, i + 1));
                            }
                        })
                        .response;
                    if r.dnd_hover_payload::<usize>().is_some() {
                        ui.painter()
                            .hline(r.rect.x_range(), r.rect.top(), (2., t.accent));
                    }
                    if let Some(from) = r.dnd_release_payload::<usize>() {
                        swap = Some((*from, i));
                    }
                }
            });
        if let Some((a, b)) = swap
            && a < order.len()
        {
            let k = order.remove(a);
            order.insert(b, k);
            self.prefs.order.insert(self.category.clone(), order);
        }
    }
    fn watch_view(&mut self, ui: &mut Ui, t: Palette) {
        ui.label("Convert new or changed files after two seconds without changes. Results go into a converted subfolder. Saved watches start when Filee opens.");
        ui.horizontal(|ui| {
            ui.label("Convert to");
            ComboBox::from_id_salt("watch-target")
                .width(100.)
                .selected_text(self.watch_target.to_uppercase())
                .show_ui(ui, |ui| {
                    for &k in catalog::TARGETS {
                        ui.selectable_value(&mut self.watch_target, k.into(), k.to_uppercase());
                    }
                });
            ui.checkbox(&mut self.recursive, "Include subfolders");
        });
        if ui.button("Add watch folder").clicked()
            && let Some(path) = rfd::FileDialog::new().pick_folder()
        {
            let folder = dunce::canonicalize(&path).unwrap_or(path);
            if self
                .prefs
                .watches
                .iter()
                .any(|r| r.folder.starts_with(&folder) || folder.starts_with(&r.folder))
            {
                self.preset_message = "Choose a folder outside existing watches.".into();
            } else {
                let rule = profile::WatchRule {
                    folder,
                    recursive: self.recursive,
                    target: self.watch_target.clone(),
                };
                self.prefs.watches.push(rule.clone());
                self.preset_message.clear();
                self.save_profile();
                self.start_watch(rule);
            }
        }
        if !self.preset_message.is_empty() {
            ui.colored_label(RED, &self.preset_message);
        }
        ui.separator();
        let mut remove = None;
        ScrollArea::vertical().max_height(310.).show(ui, |ui| {
            for (i, rule) in self.prefs.watches.clone().into_iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(short(&rule.folder.display().to_string(), 30))
                        .on_hover_text(rule.folder.display().to_string());
                    ui.colored_label(t.accent, rule.target.to_uppercase());
                    if !self.background.running.contains_key(&rule.folder)
                        && ui.button("Retry").clicked()
                    {
                        self.start_watch(rule);
                    }
                    if ui.button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
        });
        if let Some(i) = remove {
            let rule = self.prefs.watches.remove(i);
            if let Some(flag) = self.background.running.get(&rule.folder) {
                flag.store(true, Ordering::Relaxed);
            }
            self.save_profile();
        }
    }
}
