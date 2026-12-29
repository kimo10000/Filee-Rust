use super::*;
use crate::packs::{self, Index, Progress};
use std::sync::atomic::AtomicBool;

const ROWS: &[(&str, &str, &str)] = &[
    ("ffmpeg", "FFmpeg", "Audio, video and subtitles"),
    ("magick", "ImageMagick", "Extra image formats"),
    ("libreoffice", "LibreOffice", "Office layouts and slides"),
    ("pandoc", "Pandoc", "Documents and markup"),
    ("calibre", "calibre", "E-books"),
    ("pdftotext", "Poppler", "PDF text extraction"),
    ("tesseract", "Tesseract", "English and Arabic OCR"),
];

enum Event {
    Step(&'static str, Progress),
    Installed,
    End(String),
}

struct Job {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    active: &'static str,
    state: Progress,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(super) struct Downloads {
    available: Option<Index>,
    job: Option<Job>,
    note: String,
}

impl Default for Downloads {
    fn default() -> Self {
        Self {
            available: packs::index().ok(),
            job: None,
            note: String::new(),
        }
    }
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.)
}

impl Downloads {
    fn begin(&mut self, ctx: &Context, ids: Vec<&'static str>, source: Option<PathBuf>) {
        if self.job.is_some() || ids.is_empty() {
            return;
        }
        let (tx, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.note.clear();
        self.job = Some(Job {
            events,
            stop: stop.clone(),
            active: ids[0],
            state: Progress::Receiving(0),
        });
        let wake = ctx.clone();
        thread::spawn(move || {
            let send = |event| {
                let _ = tx.send(event);
                wake.request_repaint();
            };
            for id in ids {
                send(Event::Step(id, Progress::Receiving(0)));
                let mut last = 0;
                let result = packs::install(id, source.as_deref(), stop.clone(), |p| {
                    if let Progress::Receiving(bytes) = p {
                        if bytes - last < 262144 {
                            return;
                        }
                        last = bytes;
                    }
                    send(Event::Step(id, p));
                });
                match result {
                    Ok(()) => send(Event::Installed),
                    Err(err) => {
                        let msg = if stop.load(Ordering::Relaxed) {
                            "Download canceled.".to_string()
                        } else {
                            format!("{id} — {err:#}")
                        };
                        send(Event::End(msg));
                        return;
                    }
                }
            }
            send(Event::End(String::new()));
        });
    }

    fn import(&mut self, ctx: &Context, missing: &[&'static str]) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Rile engine pack", &["7z"])
            .pick_file()
        {
            let bytes = path.metadata().map(|m| m.len()).unwrap_or_default();
            if let Some(&id) = missing.iter().find(|id| {
                self.available
                    .as_ref()
                    .and_then(|index| index.get(**id))
                    .is_some_and(|p| p.bytes == bytes)
            }) {
                self.begin(ctx, vec![id], Some(path));
            } else {
                self.note = "Choose a missing engine pack for this version of Rile.".into();
            }
        }
    }
}

impl Desktop {
    fn refresh_engines(&mut self) {
        self.engines = Engines::discover();
        self.downloads.available = packs::index().ok();
        let choices = self.choices(&[]);
        self.focus_selected(&choices);
        crate::watch::ENGINE_REVISION.fetch_add(1, Ordering::Relaxed);
        #[cfg(windows)]
        if let Some(tray) = &self.tray {
            let _ = tray.send.send((self.prefs.clone(), self.engines.clone()));
        }
    }

    pub(super) fn poll_downloads(&mut self) {
        while let Some(job) = &mut self.downloads.job {
            match job.events.try_recv() {
                Ok(Event::Step(id, state)) => {
                    job.active = id;
                    job.state = state;
                }
                Ok(Event::Installed) => self.refresh_engines(),
                Ok(Event::End(msg)) => {
                    self.downloads.note = msg;
                    self.downloads.job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.downloads.note = "Download interrupted. Try again.".into();
                    self.downloads.job = None;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
    }

    pub(super) fn engine_panel(&mut self, ui: &mut Ui, t: Palette) {
        let ctx = ui.ctx().clone();
        let missing: Vec<_> = ROWS
            .iter()
            .map(|row| row.0)
            .filter(|id| !self.engines.has(id))
            .collect();
        let ready = ROWS.len() - missing.len();
        let downloads = &mut self.downloads;
        let available = downloads.available.as_ref();
        let hint = if missing.is_empty() {
            "All seven engines are ready to use offline."
        } else if available.is_some() {
            "Choose the tools you need. Each download installs automatically."
        } else if cfg!(windows) {
            "Run Rile Setup to enable optional downloads."
        } else {
            "Rile detects locally installed conversion tools."
        };
        ui.label(RichText::new(hint).color(t.sub));
        let mut selected = None;
        let mut total = 0;
        Grid::new("engine-state")
            .num_columns(4)
            .min_row_height(29.)
            .spacing([14., 6.])
            .show(ui, |ui| {
                for &(id, label, purpose) in ROWS {
                    ui.label(RichText::new(label).font(bold(13.)));
                    ui.label(RichText::new(purpose).size(13.));
                    if let Some(path) = self.engines.0.get(id) {
                        ui.label("");
                        ui.colored_label(t.accent, "Ready")
                            .on_hover_text(path.display().to_string());
                    } else if let Some(pack) = available.and_then(|index| index.get(id)) {
                        total += pack.bytes;
                        ui.label(RichText::new(mb(pack.bytes)).size(13.).color(t.sub));
                        if let Some(job) = downloads.job.as_ref().filter(|j| j.active == id) {
                            match job.state {
                                Progress::Receiving(n) => {
                                    let fraction = n as f32 / pack.bytes as f32;
                                    ui.add(
                                        ProgressBar::new(fraction)
                                            .desired_width(98.)
                                            .show_percentage(),
                                    );
                                }
                                Progress::Unpacking => {
                                    ui.colored_label(t.accent, "Installing…");
                                }
                            }
                        } else {
                            let button = Button::new(RichText::new("Download").color(t.accent))
                                .fill(blend(t.panel, t.accent, 0.11))
                                .min_size(vec2(98., 28.))
                                .corner_radius(7.);
                            let response = ui.add_enabled(downloads.job.is_none(), button);
                            if response.on_hover_text(packs::url(id)).clicked() {
                                selected = Some(id);
                            }
                        }
                    } else {
                        ui.label("");
                        ui.colored_label(t.sub, "Missing");
                    }
                    ui.end_row();
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(format!("{ready} of 7 ready"));
            if let Some(job) = &downloads.job {
                ui.spinner();
                if ui.button("Cancel").clicked() {
                    job.stop.store(true, Ordering::Relaxed);
                }
                ui.label("You can close this panel.");
            } else {
                if ui.button("Scan again").clicked() {
                    selected = Some("refresh");
                }
                if total > 0 {
                    if ui.button("Install from file…").clicked() {
                        selected = Some("file");
                    }
                    let title = format!("Download all · {}", mb(total));
                    let all = Button::new(RichText::new(title).color(t.on_accent()))
                        .fill(t.accent)
                        .min_size(vec2(165., 32.))
                        .corner_radius(8.);
                    if ui.add(all).clicked() {
                        selected = Some("all");
                    }
                }
            }
        });
        if total > 0 && downloads.job.is_none() {
            ui.horizontal(|ui| {
                let url = concat!(
                    "https://github.com/kimo10000/Rile/releases/tag/v",
                    env!("CARGO_PKG_VERSION")
                );
                ui.hyperlink_to("Manual downloads", url);
                ui.label(RichText::new("Save a pack, then choose Install from file.").color(t.sub));
            });
        }
        if !downloads.note.is_empty() {
            ui.colored_label(t.tint(RED), short(&downloads.note, 135));
        }
        match selected {
            Some("refresh") => {
                self.downloads.note.clear();
                self.refresh_engines();
            }
            Some("file") => self.downloads.import(&ctx, &missing),
            Some("all") => self.downloads.begin(&ctx, missing, None),
            Some(id) => self.downloads.begin(&ctx, vec![id], None),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_picker_shows_only_missing_downloads_without_starting_one() {
        let ctx = Context::default();
        configure(&ctx);
        let mut app = Desktop::new(vec![], Engines::default());
        app.modal = Some(Dialog::Engines);
        let mut index = Index::new();
        for (id, _) in catalog::PORTABLE {
            let pack = packs::Pack {
                bytes: 20_000_000,
                sha256: "0".repeat(64),
            };
            index.insert(id.to_string(), pack);
        }
        app.downloads.available = Some(index);
        for count in [0, 1, 7] {
            for &(id, path) in &catalog::PORTABLE[..count] {
                app.engines.0.insert(id, path.into());
            }
            app.dark = count == 1;
            let mut labels = Vec::new();
            for _ in 0..3 {
                let input = RawInput {
                    screen_rect: Some(box_at(0., 0., 895., 640.)),
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| app.draw(ctx));
                labels.clear();
                for item in output.shapes {
                    if let Shape::Text(text) = item.shape {
                        labels.push(text.galley.text().to_owned());
                    }
                }
            }
            let matches = |name: &str| labels.iter().filter(|s| *s == name).count();
            assert_eq!(matches("Download"), 7 - count, "{labels:?}");
            assert_eq!(matches("Ready"), count);
            assert_eq!(matches("Manual downloads"), usize::from(count < 7));
            assert_eq!(matches("Install from file…"), usize::from(count < 7));
            if count < 7 {
                let size = mb((7 - count) as u64 * 20_000_000);
                assert_eq!(matches(&format!("Download all · {size}")), 1);
            }
            assert!(app.downloads.job.is_none());
        }
    }
}

#[cfg(all(test, windows))]
mod release_ui {
    use super::*;
    use eframe::egui::Event as InputEvent;

    fn draw(ctx: &Context, app: &mut Desktop, events: Vec<InputEvent>) -> FullOutput {
        let input = RawInput {
            screen_rect: Some(box_at(0., 0., 895., 640.)),
            events,
            focused: true,
            ..Default::default()
        };
        ctx.run(input, |ctx| app.draw(ctx))
    }

    fn positions(output: &FullOutput, label: &str) -> Vec<Pos2> {
        output.shapes.iter().filter_map(|item| {
            if let Shape::Text(text) = &item.shape {
                if text.galley.text()==label {
                    let center=text.pos+text.galley.size()*0.5;
                    assert!(item.clip_rect.contains(center), "Clipped label {label} at {center:?}");
                    assert!(box_at(0.,0.,895.,640.).contains(center));
                    return Some(center);
                }
            }
            None
        }).collect()
    }

    fn click(ctx: &Context, app: &mut Desktop, pos: Pos2) -> FullOutput {
        let press=|pressed| vec![InputEvent::PointerMoved(pos),InputEvent::PointerButton {
            pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::default(),
        }];
        draw(ctx,app,vec![InputEvent::PointerMoved(pos)]);
        draw(ctx,app,press(true));
        draw(ctx,app,press(false))
    }

    #[test]
    fn release_click_optional_engine() {
        if std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
            || std::env::var("RILE_LIVE_UI_TEST").as_deref()!=Ok("0.4.1") { return; }
        let ctx = Context::default();
        configure(&ctx);
        let mut app = Desktop::new(vec![], Engines::discover());
        app.dark = true;
        app.modal = Some(Dialog::Engines);
        assert_eq!(app.downloads.available.as_ref().unwrap().len(),7);
        assert!(app.engines.0.is_empty());
        for _ in 0..4 { draw(&ctx, &mut app, vec![]); }
        let out=draw(&ctx,&mut app,vec![]);
        let manual=positions(&out,"Manual downloads");
        let download=positions(&out,"Download");
        assert_eq!(manual.len(),1);
        assert_eq!(download.len(),7);
        assert_eq!(positions(&out,"Install from file…").len(),1);
        let result=click(&ctx,&mut app,manual[0]);
        assert!(result.platform_output.commands.iter().any(|c| matches!(c, OutputCommand::OpenUrl(u) if u.url=="https://github.com/kimo10000/Rile/releases/tag/v0.4.1")));
        assert!(app.downloads.job.is_none());
        println!("The manual link opens the exact v0.4.1 release URL.");
        assert!(catalog::route("png","jxl",&app.engines).is_err());
        click(&ctx,&mut app,download[1]);
        assert_eq!(app.downloads.job.as_ref().unwrap().active,"magick");
        let start = std::time::Instant::now();
        while app.downloads.job.is_some() {
            assert!(start.elapsed()<Duration::from_secs(180));
            thread::sleep(Duration::from_millis(40));
            draw(&ctx,&mut app,vec![]);
        }
        assert_eq!(app.downloads.note,"");
        assert!(app.engines.bundled("magick"));
        assert_eq!(app.engines.0.len(),1);
        assert!(catalog::route("png","jxl",&app.engines).is_ok());
        for _ in 0..3 { draw(&ctx, &mut app, vec![]); }
        let out=draw(&ctx,&mut app,vec![]);
        assert_eq!(positions(&out,"Download").len(),6);
        assert_eq!(positions(&out,"Ready").len(),1);
        println!("Clicking ImageMagick downloaded one verified pack. JXL appeared without a restart.");
    }
}
