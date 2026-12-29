use super::*;

fn size_label(path: &Path) -> String {
    if path.is_dir() {
        return "Folder".into();
    }
    match path.metadata().map(|m| m.len()) {
        Ok(n) if n >= 1024 * 1024 => format!("{:.1} MB", n as f64 / (1024. * 1024.)),
        Ok(n) if n >= 1024 => format!("{} KB", n.div_ceil(1024)),
        Ok(n) => format!("{n} B"),
        Err(_) => "Unavailable".into(),
    }
}
impl Desktop {
    fn queue_view(&mut self, ui: &mut Ui, area: Rect, t: Palette) {
        let painter = ui.painter_at(area);
        if self.queue.is_empty() {
            let o = area.center();
            for i in 0..3 {
                let b = Rect::from_center_size(o + vec2(0., i as f32 * 10. - 31.), vec2(43., 6.));
                painter.rect_filled(b, 2., blend(t.field, t.sub, 0.26));
                painter.rect_filled(
                    box_at(b.left(), b.top(), 6., 6.),
                    2.,
                    blend(t.sub, t.accent, 0.58),
                );
            }
            label(
                &painter,
                o + vec2(0., 11.),
                Align2::CENTER_CENTER,
                "Your queue is empty",
                15.,
                t.fg,
                true,
            );
            label(
                &painter,
                o + vec2(0., 34.),
                Align2::CENTER_CENTER,
                "Add files or a folder to get started.",
                13.,
                t.sub,
                false,
            );
            return;
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(area));
        child.set_clip_rect(area);
        let mut remove = None;
        let mut swap = None;
        ScrollArea::vertical()
            .id_salt("queue")
            .auto_shrink([false, false])
            .show_rows(&mut child, 54., self.queue.len(), |ui, range| {
                for index in range {
                    let path = &self.queue[index];
                    let typ = detect(path);
                    let (row, resp) = ui
                        .allocate_exact_size(vec2(ui.available_width() - 6., 54.), Sense::hover());
                    let p = ui.painter();
                    let mut color = t.tint(tone(&typ));
                    let mut symbol = if typ == "folder" {
                        "folder"
                    } else {
                        catalog::category(&typ)
                    };
                    let mut sub = format!("{}    ·    {}", typ.to_uppercase(), size_label(path));
                    let mut help = path.display().to_string();
                    if let Some(o) = self.results.iter().find(|r| {
                        r.source == *path
                            || r.source.file_name() == path.file_name()
                                && r.source.parent() == path.parent()
                    }) {
                        if let Some(err) = &o.error {
                            color = RED;
                            symbol = "close";
                            sub = short(err, 32);
                            help = err.clone()
                        } else if let Some(dst) = o.outputs.first() {
                            sub = short(&format!("Saved   ·   {}", basename(dst)), 32);
                            symbol = "check";
                            color = t.accent;
                            help = dst.display().to_string();
                        } else {
                            sub = "Skipped".into()
                        }
                    }
                    let y = row.center().y;
                    let badge = box_at(row.left(), y - 18., 36., 36.);
                    p.rect_filled(badge, 9., blend(t.panel, color, 0.13));
                    glyph(p, badge.center(), 20., symbol, color);
                    let max = ((row.width() - 135.) / 8.5) as usize;
                    label(
                        p,
                        pos2(row.left() + 48., y - 9.),
                        Align2::LEFT_CENTER,
                        short(&basename(path), max.max(12)),
                        13.5,
                        t.fg,
                        true,
                    );
                    label(
                        p,
                        pos2(row.left() + 48., y + 11.),
                        Align2::LEFT_CENTER,
                        short(&sub, max.max(12) + 3),
                        11.5,
                        if color == RED { RED } else { t.sub },
                        false,
                    );
                    resp.on_hover_text(help);
                    if !self.busy() {
                        if index > 0
                            && button(
                                ui,
                                ("raise", index),
                                box_at(row.right() - 58., y - 19., 24., 19.),
                                "",
                                "up",
                                Color32::TRANSPARENT,
                                t.sub,
                            )
                            .on_hover_text("Move up")
                            .clicked()
                        {
                            swap = Some((index, index - 1))
                        }
                        if index + 1 < self.queue.len()
                            && button(
                                ui,
                                ("lower", index),
                                box_at(row.right() - 58., y, 24., 19.),
                                "",
                                "down",
                                Color32::TRANSPARENT,
                                t.sub,
                            )
                            .on_hover_text("Move down")
                            .clicked()
                        {
                            swap = Some((index, index + 1))
                        }
                        if button(
                            ui,
                            ("remove", index),
                            box_at(row.right() - 27., y - 14., 27., 28.),
                            "",
                            "close",
                            Color32::TRANSPARENT,
                            t.sub,
                        )
                        .on_hover_text("Remove from queue")
                        .clicked()
                        {
                            remove = Some(index)
                        }
                    }
                }
            });
        if let Some(idx) = remove {
            self.queue.remove(idx);
            self.reset_view()
        }
        if let Some((a, b)) = swap {
            self.queue.swap(a, b);
            self.reset_view()
        }
    }
    pub(super) fn panel(&mut self, ui: &mut Ui, r: Rect, t: Palette, choices: &[&'static str]) {
        let p = ui.painter().clone();
        p.rect(r, 20., t.panel, (1., t.line), StrokeKind::Inside);
        let x = r.left() + 24.;
        let w = r.width() - 48.;
        let head = r.top() + 36.;
        label(
            &p,
            pos2(x, head),
            Align2::LEFT_CENTER,
            "Queue",
            19.,
            t.fg,
            true,
        );
        let count = box_at(x + 81., head - 11., 31., 22.);
        p.rect_filled(count, 7., t.field);
        label(
            &p,
            count.center(),
            Align2::CENTER_CENTER,
            self.queue.len(),
            12.,
            t.sub,
            true,
        );
        let active = !self.busy();
        if active
            && !self.queue.is_empty()
            && button(
                ui,
                "clear",
                box_at(x + w - 166., head - 15., 58., 31.),
                "Clear",
                "",
                Color32::TRANSPARENT,
                t.sub,
            )
            .clicked()
        {
            self.queue.clear();
            self.reset_view()
        }
        if active
            && button(
                ui,
                "add-folder",
                box_at(x + w - 105., head - 16., 105., 32.),
                "Folder",
                "folder",
                t.field,
                t.fg,
            )
            .on_hover_text("Choose a folder to archive")
            .clicked()
            && let Some(folder) = rfd::FileDialog::new().pick_folder()
        {
            self.add(vec![folder])
        }
        let mid = r.bottom() - 331.;
        self.queue_view(
            ui,
            Rect::from_min_max(pos2(x, head + 30.), pos2(x + w, mid - 12.)),
            t,
        );
        line(&p, pos2(x, mid), pos2(x + w, mid), t.line);
        label(
            &p,
            pos2(x, mid + 31.),
            Align2::LEFT_CENTER,
            "Convert to",
            14.,
            t.fg,
            true,
        );
        if button(
            ui,
            "options",
            box_at(x + w - 111., mid + 15., 111., 32.),
            "Options",
            "settings",
            Color32::TRANSPARENT,
            t.accent,
        )
        .clicked()
            && active
        {
            self.modal = Some(Dialog::Options)
        }
        if self.queue.len() == 1
            && catalog::native_image(&detect(&self.queue[0]))
            && active
            && button(
                ui,
                "crop",
                box_at(x + w - 199., mid + 15., 83., 32.),
                "Crop",
                "crop",
                if self.settings.crop.is_some() {
                    t.field
                } else {
                    Color32::TRANSPARENT
                },
                t.accent,
            )
            .clicked()
        {
            self.open_crop(ui.ctx());
        }
        let to = box_at(x, mid + 55., w, 48.);
        let field = ui
            .interact(to, ui.id().with("target"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect(
            to,
            10.,
            t.field,
            (1., if field.hovered() { t.accent } else { t.line }),
            StrokeKind::Inside,
        );
        let target = self.settings.target.as_str();
        let kind = catalog::category(target);
        let color = t.tint(tone(target));
        glyph(&p, pos2(x + 23., to.center().y), 20., kind, color);
        label(
            &p,
            pos2(x + 44., to.center().y),
            Align2::LEFT_CENTER,
            target.to_uppercase(),
            15.,
            t.fg,
            true,
        );
        label(
            &p,
            pos2(x + w - 49., to.center().y),
            Align2::RIGHT_CENTER,
            if self.queue.is_empty() {
                format!("{} formats", choices.len())
            } else {
                quick::action(&self.queue, target).to_string()
            },
            12.,
            t.sub,
            false,
        );
        glyph(&p, pos2(x + w - 23., to.center().y), 16., "down", t.sub);
        if field.clicked() && active {
            self.search.clear();
            self.modal = Some(Dialog::Formats)
        }
        let y = mid + 134.;
        if target == "pdf" && self.queue.len() > 1 {
            let resp = ui
                .interact(
                    box_at(x, y - 16., w, 32.),
                    ui.id().with("combine"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() && active {
                self.settings.merge = !self.settings.merge
            }
            label(
                &p,
                pos2(x, y),
                Align2::LEFT_CENTER,
                "Merge into one PDF",
                13.,
                t.fg,
                false,
            );
            let r = box_at(x + w - 40., y - 11., 40., 22.);
            p.rect_filled(
                r,
                11.,
                if self.settings.merge {
                    t.accent
                } else {
                    t.line
                },
            );
            p.circle_filled(
                pos2(
                    if self.settings.merge {
                        r.right() - 11.
                    } else {
                        r.left() + 11.
                    },
                    y,
                ),
                7.,
                if self.settings.merge { t.panel } else { t.sub },
            );
        } else if matches!(
            target,
            "jpg"
                | "webp"
                | "pdf"
                | "heic"
                | "avif"
                | "mp3"
                | "m4a"
                | "aac"
                | "m4r"
                | "ogg"
                | "opus"
                | "mp4"
                | "mov"
                | "m4v"
                | "mkv"
                | "webm"
                | "ts"
                | "flv"
                | "3gp"
        ) {
            label(
                &p,
                pos2(x, y),
                Align2::LEFT_CENTER,
                "Quality",
                13.5,
                t.fg,
                false,
            );
            let track = box_at(x + 73., y - 2., w - 132., 4.);
            let resp = ui
                .interact(
                    track.expand(10.),
                    ui.id().with("quality"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if (resp.clicked() || resp.dragged())
                && active
                && let Some(loc) = resp.interact_pointer_pos()
            {
                self.settings.quality = (((loc.x - track.left()) / track.width() * 99.).round()
                    + 1.)
                    .clamp(1., 100.) as u8;
            }
            let value = (self.settings.quality - 1) as f32 / 99.;
            let filled = Rect::from_min_size(track.min, vec2(track.width() * value, 4.));
            p.rect_filled(track, 3., t.line);
            p.rect_filled(filled, 3., t.accent);
            p.circle_filled(pos2(filled.right(), y), 6.5, t.accent);
            label(
                &p,
                pos2(x + w, y),
                Align2::RIGHT_CENTER,
                format!("{}%", self.settings.quality),
                13.,
                t.accent,
                true,
            );
        } else {
            let text = match target {
                "png" | "bmp" | "tiff" | "qoi" | "ff" | "pam" | "ppm" | "pgm" => {
                    "Lossless image output"
                }
                "zip" | "7z" | "rar" | "tar" | "tar.gz" => {
                    "Combine selected files into one archive"
                }
                "extract" => "Extract into a new folder",
                "docx" | "odt" if !self.engines.has("libreoffice") => {
                    "Text export with basic formatting"
                }
                "gif"
                    if self
                        .queue
                        .iter()
                        .any(|p| catalog::category(&detect(p)) == "video") =>
                {
                    "12 fps   ·   480 px default width"
                }
                _ => "Original files are kept",
            };
            glyph(&p, pos2(x + 9., y), 17., "check", t.accent);
            label(
                &p,
                pos2(x + 27., y),
                Align2::LEFT_CENTER,
                text,
                13.,
                t.sub,
                false,
            );
        }
        let y = mid + 178.;
        label(
            &p,
            pos2(x, y),
            Align2::LEFT_CENTER,
            "Save to",
            13.5,
            t.fg,
            false,
        );
        let path = self
            .settings
            .output
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Next to originals".to_owned());
        let width = if self.settings.output.is_some() {
            w - 114.
        } else {
            w - 80.
        };
        if button(
            ui,
            "save-to",
            box_at(x + 80., y - 16., width, 33.),
            &short(&path, ((width - 36.) / 9.) as usize),
            "folder",
            t.field,
            t.fg,
        )
        .on_hover_text(path)
        .clicked()
            && active
            && let Some(folder) = rfd::FileDialog::new().pick_folder()
        {
            self.settings.output = Some(folder)
        }
        if self.settings.output.is_some()
            && button(
                ui,
                "save-reset",
                box_at(x + w - 30., y - 14., 30., 28.),
                "",
                "close",
                Color32::TRANSPARENT,
                t.sub,
            )
            .on_hover_text("Save next to originals")
            .clicked()
            && active
        {
            self.settings.output = None
        }
        let status = box_at(x, mid + 205., w, 30.);
        if !self.status.is_empty() {
            let text = short(&self.status, ((w - 26.) / 8.) as usize);
            let hint = if self.error {
                "Show details"
            } else {
                "Show output folder"
            };
            let icon = if self.error { "history" } else { "folder" };
            if button(
                ui,
                "status",
                status,
                &text,
                icon,
                Color32::TRANSPARENT,
                if self.error { RED } else { t.accent },
            )
            .on_hover_text(hint)
            .clicked()
            {
                if !self.error
                    && let Some(dst) = self.results.iter().flat_map(|o| &o.outputs).next()
                {
                    reveal(dst)
                } else {
                    self.modal = Some(Dialog::History)
                }
            }
        } else {
            let msg = if self.busy() {
                match self.job_count {
                    0 => "Preparing…".to_owned(),
                    1 => "Converting…".to_owned(),
                    n => format!("{} of {n} completed", self.results.len()),
                }
            } else if crate::packs::enabled()
                && !crate::packs::missing(&self.queue, target, &self.engines).is_empty()
            {
                "You’ll be asked before downloading tools".to_owned()
            } else if !self.engines.has("ffmpeg")
                && self.queue.iter().any(|p| {
                    matches!(
                        catalog::category(&detect(p)),
                        "audio" | "video" | "subtitle"
                    )
                })
            {
                "FFmpeg unavailable   ·   Check Engines".to_owned()
            } else if !self.engines.has("magick")
                && self.queue.iter().any(|p| {
                    catalog::category(&detect(p)) == "image" && !catalog::native_image(&detect(p))
                })
            {
                "ImageMagick is needed for this image".to_owned()
            } else if !self.engines.has("libreoffice")
                && target == "pdf"
                && self
                    .queue
                    .iter()
                    .any(|p| matches!(detect(p).as_str(), "docx" | "odt" | "pptx" | "odp" | "xlsx"))
            {
                "Text export   ·   LibreOffice preserves layout".to_owned()
            } else {
                match self.settings.conflict {
                    crate::Conflict::Number => "Duplicate names get a number".to_owned(),
                    crate::Conflict::Skip => "Existing files are skipped".to_owned(),
                    crate::Conflict::Overwrite => "Existing outputs will be replaced".to_owned(),
                }
            };
            label(
                &p,
                status.center(),
                Align2::CENTER_CENTER,
                msg,
                12.,
                t.sub,
                false,
            )
        }
        let run = box_at(x, r.bottom() - 77., w, 51.);
        let empty = self.queue.is_empty();
        let (text, icon, bg, fg) = if self.busy() {
            ("Cancel conversion", "close", t.field, RED)
        } else if empty {
            (
                "Convert files",
                "convert",
                blend(t.panel, t.accent, 0.17),
                blend(t.sub, t.accent, 0.4),
            )
        } else {
            let action = match quick::action(&self.queue, target) {
                "Extract frames" => "Choose frames…",
                "Convert" => "Convert files",
                action => action,
            };
            (action, "convert", t.accent, t.on_accent())
        };
        if !empty {
            if button(ui, "go", run, text, icon, bg, fg)
                .on_hover_text("Ctrl / Cmd + Enter")
                .clicked()
            {
                if self.busy() {
                    self.settings.cancel.store(true, Ordering::Relaxed)
                } else {
                    self.start()
                }
            }
        } else {
            p.rect_filled(run, 10., bg);
            glyph(&p, run.center() - vec2(59., 0.), 18., icon, fg);
            label(
                &p,
                run.center() + vec2(15., 0.),
                Align2::CENTER_CENTER,
                text,
                14.,
                fg,
                true,
            )
        }
    }
}
