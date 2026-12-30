use super::*;
use crate::profile::Accent;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(super) enum Tab {
    #[default]
    General,
    Appearance,
    Saving,
}

fn heading(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).font(bold(14.)));
}

fn choice(ui: &mut Ui, t: Palette, label: &str, active: bool, width: f32) -> bool {
    let (bg, ink) = if active {
        (t.accent, t.on_accent())
    } else {
        (t.field, t.fg)
    };
    ui.add_sized(
        [width, 34.],
        Button::new(RichText::new(label).font(bold(13.)).color(ink))
            .corner_radius(8.)
            .fill(bg)
            .stroke(Stroke::NONE),
    )
    .clicked()
}

impl Desktop {
    pub(super) fn settings_view(&mut self, ui: &mut Ui, t: Palette) {
        ui.spacing_mut().item_spacing = vec2(8., 7.);
        ui.spacing_mut().interact_size.y = 26.;
        ui.visuals_mut().selection.stroke.color = t.accent;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 16.) / 3.;
            for (tab, label) in [
                (Tab::General, "General"),
                (Tab::Appearance, "Appearance"),
                (Tab::Saving, "Saving"),
            ] {
                if choice(ui, t, label, self.tab == tab, width) {
                    self.tab = tab;
                }
            }
        });
        ui.add_space(5.);
        let height = (ui.ctx().content_rect().height() - 184.).clamp(172., 406.);
        ScrollArea::vertical()
            .id_salt(("settings", self.tab))
            .min_scrolled_height(height)
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width() - 12.);
                match self.tab {
                    Tab::General => self.general(ui, t),
                    Tab::Appearance => self.appearance(ui, t),
                    Tab::Saving => self.saving(ui, t),
                }
            });
    }

    fn general(&mut self, ui: &mut Ui, _t: Palette) {
        #[cfg(windows)]
        {
            heading(ui, "Startup and tray");
            self.startup.ui(ui, _t);
            if self.tray_launch {
                ui.small("Closing Home returns to the tray. Choose Quit Rile to exit.");
            } else if ui
                .checkbox(&mut self.prefs.tray, "Stay in the tray after closing Home")
                .changed()
            {
                self.save_profile();
            }
            ui.separator();
        }
        #[cfg(windows)]
        if crate::packs::enabled() {
            if ui.button("Rile updates").clicked() {
                self.modal = Some(Dialog::Updates);
            }
            ui.separator();
        }
        heading(ui, "File drops");
        let available = self.can_gesture();
        let hint = if cfg!(target_os = "macos") {
            "Open the wheel with Option + drag"
        } else {
            "Open the wheel with Ctrl + drag"
        };
        if ui
            .add_enabled(available, Checkbox::new(&mut self.prefs.gesture, hint))
            .changed()
        {
            self.save_profile();
        }
        #[cfg(not(windows))]
        if !available {
            ui.small("Global drop is unavailable here. Drop files on Home instead.");
        }
        if ui
            .checkbox(
                &mut self.prefs.collect,
                "Collect Home drops in a batch list",
            )
            .changed()
        {
            self.save_profile();
        }
        #[cfg(windows)]
        self.windows_status(ui);
        ui.separator();
        heading(ui, "History");
        if ui
            .checkbox(
                &mut self.prefs.remember,
                "Remember recent conversions on this device",
            )
            .changed()
        {
            self.save_profile();
        }
        ui.small("Clearing history leaves your files in place.");
        #[cfg(windows)]
        if ui.button("Quit Rile").clicked() {
            self.quit = true;
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn appearance(&mut self, ui: &mut Ui, t: Palette) {
        let before = (self.dark, self.prefs.accent);
        heading(ui, "Theme");
        ui.horizontal(|ui| {
            for (dark, label) in [(false, "Light"), (true, "Dark")] {
                if choice(ui, t, label, self.dark == dark, 108.) {
                    self.dark = dark;
                }
            }
        });
        ui.add_space(6.);
        heading(ui, "Accent color");
        ui.small("Applies to buttons, selections and the Ctrl wheel.");
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 40.) / 6.;
            for (key, name) in [
                (Accent::Classic, "Classic"),
                (Accent::Blue, "Blue"),
                (Accent::Teal, "Teal"),
                (Accent::Amber, "Amber"),
                (Accent::Rose, "Rose"),
                (Accent::Violet, "Violet"),
            ] {
                let selected = self.prefs.accent == key;
                let color = rgb(key.rgb(self.dark));
                let (r, response) = ui.allocate_exact_size(vec2(width, 72.), Sense::click());
                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                response.widget_info(|| {
                    WidgetInfo::selected(WidgetType::RadioButton, true, selected, name)
                });
                let p = ui.painter();
                if selected || response.hovered() || response.has_focus() {
                    p.rect_filled(r, 9., blend(t.panel, color, 0.11));
                    p.rect_stroke(r, 9., (1., color), StrokeKind::Inside);
                }
                let center = r.center_top() + vec2(0., 25.);
                p.circle_filled(center, 15., color);
                if selected {
                    glyph(p, center, 17., "check", t.on_accent());
                }
                label(
                    p,
                    r.center_bottom() - vec2(0., 15.),
                    Align2::CENTER_CENTER,
                    name,
                    12.,
                    t.fg,
                    selected,
                );
                if response.clicked() {
                    self.prefs.accent = key;
                }
            }
        });
        ui.add_space(10.);
        ui.separator();
        heading(ui, "Preview");
        Frame::NONE
            .fill(t.field)
            .corner_radius(10.)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Photos.7z").font(bold(14.)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(105., 32.), Sense::hover());
                        ui.painter().rect_filled(r, 8., t.accent);
                        label(
                            ui.painter(),
                            r.center(),
                            Align2::CENTER_CENTER,
                            "Extract",
                            13.,
                            t.on_accent(),
                            true,
                        );
                    });
                });
            });
        if before != (self.dark, self.prefs.accent) {
            self.save_profile();
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn set_destination(&mut self, path: Option<PathBuf>) {
        self.settings.output.clone_from(&path);
        self.prefs.defaults.output = path;
        self.save_profile();
    }

    fn saving(&mut self, ui: &mut Ui, t: Palette) {
        heading(ui, "Default save location");
        ui.small("Used for quick drops and new batches. A preset can specify its own folder.");
        let custom = self.prefs.defaults.output.is_some();
        if ui.radio(!custom, "Next to the original file").clicked() {
            self.set_destination(None);
        }
        let mut pick = ui.radio(custom, "In a selected folder").clicked();
        ui.horizontal(|ui| {
            pick |= ui
                .button(if custom {
                    "Change folder…"
                } else {
                    "Choose folder…"
                })
                .clicked();
            if let Some(folder) = &self.prefs.defaults.output {
                let full = folder.display().to_string();
                ui.colored_label(t.accent, short(&full, 34))
                    .on_hover_text(full);
            }
        });
        if pick && let Some(path) = rfd::FileDialog::new().pick_folder() {
            self.set_destination(Some(path));
        }
        ui.small("Use Save to in the batch editor to change the folder for that batch.");
        ui.separator();
        heading(ui, "Conversion defaults");
        ui.horizontal(|ui| {
            ui.label("Quality");
            ui.add(Slider::new(&mut self.settings.quality, 1..=100).suffix("%"));
        });
        ui.horizontal(|ui| {
            ui.label("Parallel jobs");
            ui.add(DragValue::new(&mut self.settings.jobs).range(1..=16));
        });
        ui.small("Quick drops number duplicate names or skip them. Replace applies to the current batch only.");
        if ui
            .add_enabled(!self.busy(), Button::new("Conversion options"))
            .clicked()
        {
            self.save_profile();
            self.modal = Some(Dialog::Options);
        }
    }
}
