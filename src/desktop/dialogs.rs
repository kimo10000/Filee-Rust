use super::*;
use crate::{Conflict, PRESETS};
impl Desktop {
    pub(super) fn dialogs(&mut self, ctx: &Context, t: Palette, choices: &[&'static str]) {
        let dialog = self.modal.unwrap();
        let mut close = false;
        let name = match dialog {
            Dialog::History => "Recent conversions",
            Dialog::Formats => "Output format",
            Dialog::Engines => "Local engines",
            Dialog::Options => "Conversion options",
            Dialog::General => "Settings",
            Dialog::Presets => "Presets",
            Dialog::Watch => "Watch folders",
            Dialog::Toolbar => "Donut toolbar",
            Dialog::Crop => "Crop image",
        };
        let frame = Frame::NONE
            .inner_margin(22)
            .fill(t.panel)
            .stroke((1., t.line))
            .corner_radius(16.);
        let resp = Modal::new(Id::new("modal")).frame(frame).show(ctx, |ui| {
            ui.set_width(if dialog == Dialog::General {
                472.
            } else {
                440.
            });
            ui.style_mut()
                .text_styles
                .insert(TextStyle::Small, FontId::proportional(12.));
            ui.style_mut()
                .text_styles
                .insert(TextStyle::Body, FontId::proportional(14.));
            ui.style_mut().spacing.item_spacing = vec2(9., 10.);
            ui.style_mut().visuals.override_text_color = Some(t.fg);
            ui.style_mut().visuals.selection.bg_fill = blend(t.panel, t.accent, 0.36);
            ui.style_mut().visuals.widgets.inactive.bg_fill = t.field;
            ui.style_mut().visuals.widgets.inactive.weak_bg_fill = t.field;
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).font(bold(19.)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("  Close  ").clicked() {
                        close = true
                    }
                });
            });
            ui.separator();
            match dialog {
                Dialog::Formats => {
                    ui.add(
                        TextEdit::singleline(&mut self.search)
                            .desired_width(430.)
                            .hint_text("Filter by format or category"),
                    );
                    let search = self.search.to_lowercase();
                    let matching = choices
                        .iter()
                        .copied()
                        .filter(|k| k.contains(&search) || catalog::category(k).contains(&search))
                        .collect::<Vec<_>>();
                    if matching.is_empty() {
                        ui.label("No matching formats");
                    }
                    ScrollArea::vertical()
                        .id_salt("formats-list")
                        .max_height(350.)
                        .min_scrolled_height((matching.len().div_ceil(4) as f32 * 48.).min(350.))
                        .show(ui, |ui| {
                            for row in matching.chunks(4) {
                                ui.horizontal(|ui| {
                                    for &target in row {
                                        let color = t.tint(tone(target));
                                        let b = Button::new(
                                            RichText::new(target.to_uppercase())
                                                .font(bold(13.))
                                                .color(color),
                                        )
                                        .fill(blend(t.panel, color, 0.11))
                                        .corner_radius(8.);
                                        if ui.add_sized([93., 38.], b).clicked() {
                                            self.select(target);
                                            self.focus_selected(choices);
                                            close = true
                                        }
                                    }
                                });
                            }
                        });
                }
                Dialog::History => {
                    if self.history.is_empty() {
                        ui.label("Completed jobs and errors will appear here.");
                    }
                    ScrollArea::vertical()
                        .id_salt("history-list")
                        .max_height(385.)
                        .min_scrolled_height((self.history.len() as f32 * 75.).min(385.))
                        .show(ui, |ui| {
                            for o in &self.history {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(short(&basename(&o.source), 31))
                                            .font(bold(13.)),
                                    )
                                    .on_hover_text(o.source.display().to_string());
                                    ui.colored_label(
                                        if o.failed() { RED } else { t.accent },
                                        &o.state,
                                    );
                                });
                                if let Some(err) = &o.error {
                                    ui.colored_label(RED, err);
                                }
                                for item in &o.outputs {
                                    if ui
                                        .link(format!(
                                            "Show {} in folder",
                                            short(&basename(item), 38)
                                        ))
                                        .on_hover_text(item.display().to_string())
                                        .clicked()
                                    {
                                        reveal(item)
                                    }
                                }
                                ui.separator();
                            }
                        });
                    if !self.history.is_empty() && ui.button("Clear history").clicked() {
                        self.history.clear()
                    }
                }
                Dialog::Engines => {
                    let bundled = catalog::ENGINES
                        .iter()
                        .filter(|(name, _)| self.engines.bundled(name))
                        .count();
                    let ready = self.engines.0.len();
                    let total = catalog::ENGINES.len();
                    let status = if bundled == total {
                        "All tools are included and ready offline.".to_string()
                    } else if cfg!(windows) && ready < total {
                        "Extract the full Windows ZIP with its engines folder.".to_string()
                    } else {
                        "Images, PDF, text, tables and archives are built in.".to_string()
                    };
                    ui.label(RichText::new(status).color(t.sub));
                    Grid::new("engine-state")
                        .num_columns(3)
                        .spacing([16., 12.])
                        .show(ui, |ui| {
                            for (id, label, purpose) in [
                                ("ffmpeg", "FFmpeg", "Audio and video"),
                                ("magick", "ImageMagick", "Extra image formats"),
                                ("libreoffice", "LibreOffice", "Office layouts"),
                                ("pandoc", "Pandoc", "Rich documents"),
                                ("calibre", "calibre", "E-books"),
                                ("pdftotext", "Poppler", "PDF text"),
                                ("tesseract", "Tesseract", "Image to text"),
                            ] {
                                ui.label(RichText::new(label).font(bold(13.)));
                                ui.label(purpose);
                                if let Some(path) = self.engines.0.get(id) {
                                    let state = if self.engines.bundled(id) {
                                        "Included"
                                    } else {
                                        "Local"
                                    };
                                    ui.colored_label(t.accent, state)
                                        .on_hover_text(path.display().to_string());
                                } else {
                                    ui.colored_label(t.sub, "Missing");
                                }
                                ui.end_row();
                            }
                        });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized([104., 32.], Button::new("Scan again"))
                            .clicked()
                        {
                            self.engines = Engines::discover();
                            self.reset_view();
                            #[cfg(windows)]
                            if let Some(tray) = &self.tray {
                                let _ = tray.send.send((self.prefs.clone(), self.engines.clone()));
                            }
                        }
                        ui.label(format!("{ready} of {total} available"));
                    });
                }
                Dialog::Options => {
                    ScrollArea::vertical()
                        .id_salt("settings-scroll")
                        .max_height(445.)
                        .show(ui, |ui| {
                            ui.spacing_mut().interact_size.y = 25.;
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Presets");
                                ComboBox::from_id_salt("presets")
                                    .selected_text("Apply a preset")
                                    .width(170.)
                                    .show_ui(ui, |ui| {
                                        for preset in PRESETS {
                                            if ui
                                                .add_enabled(
                                                    self.queue.is_empty()
                                                        || choices.contains(&preset.target),
                                                    Button::new(preset.id),
                                                )
                                                .clicked()
                                                && let Some(s) = self.prefs.preset(preset.id)
                                            {
                                                self.apply(s);
                                            }
                                        }
                                        let names =
                                            self.prefs.presets.keys().cloned().collect::<Vec<_>>();
                                        for name in names {
                                            if let Some(s) = self.prefs.preset(&name)
                                                && ui
                                                    .add_enabled(
                                                        choices.contains(&s.target.as_str()),
                                                        Button::new(name),
                                                    )
                                                    .clicked()
                                            {
                                                self.apply(s);
                                            }
                                        }
                                    });
                            });
                            ui.label(RichText::new("Images and video").font(bold(14.)));
                            ui.horizontal(|ui| {
                                ui.label("Max width");
                                ui.add(
                                    DragValue::new(&mut self.max_width)
                                        .range(0..=32768)
                                        .suffix(" px"),
                                );
                                ui.label("Max height");
                                ui.add(
                                    DragValue::new(&mut self.max_height)
                                        .range(0..=32768)
                                        .suffix(" px"),
                                );
                            });
                            ui.small("0 keeps the original size. The aspect ratio is preserved.");
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut self.settings.grayscale, "Grayscale");
                                ui.label("Rotate");
                                ComboBox::from_id_salt("rotation")
                                    .selected_text(format!("{}°", self.settings.rotate))
                                    .show_ui(ui, |ui| {
                                        for n in [0, 90, 180, 270] {
                                            ui.selectable_value(
                                                &mut self.settings.rotate,
                                                n,
                                                format!("{n}°"),
                                            );
                                        }
                                    });
                            });
                            ui.separator();
                            ui.label(RichText::new("PDF").font(bold(14.)));
                            ui.horizontal(|ui| {
                                ui.label("Pages");
                                ui.add(
                                    TextEdit::singleline(&mut self.page_text)
                                        .hint_text("All pages   ·   1-3,5 or odd reverse")
                                        .desired_width(320.),
                                );
                            });
                            ui.horizontal(|ui| {
                                ui.label("Split every");
                                ui.add(
                                    DragValue::new(&mut self.split)
                                        .range(0..=100000)
                                        .suffix(" pages"),
                                );
                                ui.label("DPI");
                                ui.add(DragValue::new(&mut self.settings.dpi).range(36..=600));
                            });
                            ui.small("A split size of 0 keeps the PDF together.");
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label("Existing outputs");
                                for (conflict, name) in [
                                    (Conflict::Number, "Number"),
                                    (Conflict::Skip, "Skip"),
                                    (Conflict::Overwrite, "Replace"),
                                ] {
                                    ui.selectable_value(
                                        &mut self.settings.conflict,
                                        conflict,
                                        name,
                                    );
                                }
                            });
                            ui.checkbox(
                                &mut self.settings.keep_dates,
                                "Keep source modification dates",
                            );
                            ui.checkbox(&mut self.split_parts, "Split into this many equal parts");
                            ui.checkbox(&mut self.settings.zip, "Put results in a ZIP");
                            if ui.button("Save as preset").clicked() {
                                self.modal = Some(Dialog::Presets);
                            }
                        });
                }
                Dialog::General => self.settings_view(ui, t),
                _ => self.preference_view(ui, dialog, t),
            }
        });
        if close || resp.should_close() {
            self.modal = None;
            self.save_profile();
        }
    }
}
