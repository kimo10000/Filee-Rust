//! A worker keeps the original files and settings while the UI asks for
//! consent. It cannot enter batch::run until it receives the refreshed tools.
use super::*;
use std::sync::mpsc::{RecvTimeoutError, Sender};

pub(in crate::desktop) struct Request {
    ids: Vec<&'static str>,
    description: String,
    cancel: Arc<AtomicBool>,
    resume: Sender<Engines>,
    downloading: bool,
    error: String,
}

pub(in crate::desktop) fn ask(
    paths: &[PathBuf],
    settings: &Settings,
    engines: &Engines,
    notify: impl FnOnce(Request),
) -> anyhow::Result<Engines> {
    let ids = packs::missing(paths, &settings.target, engines);
    if ids.is_empty() || !packs::enabled() {
        return Ok(engines.clone());
    }
    let input = if paths.len() == 1 {
        short(&basename(&paths[0]), 40)
    } else {
        format!("{} files", paths.len())
    };
    let (resume, wait) = mpsc::channel();
    notify(Request {
        ids,
        description: format!("{}  →  {}", input, settings.target.to_uppercase()),
        cancel: settings.cancel.clone(),
        resume,
        downloading: false,
        error: String::new(),
    });
    loop {
        settings.active()?;
        match wait.recv_timeout(Duration::from_millis(150)) {
            Ok(ready) => {
                settings.active()?;
                anyhow::ensure!(
                    packs::missing(paths, &settings.target, &ready).is_empty(),
                    "Required engine is still unavailable"
                );
                return Ok(ready);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => anyhow::bail!("Conversion canceled"),
        }
    }
}

impl Desktop {
    pub(in crate::desktop) fn cancel_request(&mut self) {
        if let Some(req) = self.downloads.requests.pop_front()
            && req.downloading
            && let Some(job) = &self.downloads.job
        {
            job.stop.store(true, Ordering::Relaxed);
        }
        self.modal = None;
    }

    pub(in crate::desktop) fn advance_requests(&mut self) {
        while let Some(req) = self.downloads.requests.front_mut() {
            if req.cancel.load(Ordering::Relaxed) {
                self.cancel_request();
                continue;
            }
            if self.downloads.job.is_some() {
                if req.downloading {
                    self.modal = Some(Dialog::Required);
                }
                return;
            }
            req.ids.retain(|id| !self.engines.has(id));
            if req.downloading {
                req.downloading = false;
                req.error = std::mem::take(&mut self.downloads.note);
            }
            if req.ids.is_empty() && req.error.is_empty() {
                let _ = req.resume.send(self.engines.clone());
                self.downloads.requests.pop_front();
                if self.modal == Some(Dialog::Required) {
                    self.modal = None;
                }
                continue;
            }
            if self.picker.is_none() {
                self.modal = Some(Dialog::Required);
            }
            break;
        }
    }

    pub(in crate::desktop) fn required_panel(&mut self, ui: &mut Ui, t: Palette) {
        let ctx = ui.ctx().clone();
        let downloads = &mut self.downloads;
        let Some(req) = downloads.requests.front_mut() else {
            self.modal = None;
            return;
        };
        ui.label(RichText::new(&req.description).font(bold(15.)));
        ui.label("Rile needs the following tools for this conversion.");
        let mut total = 0;
        for &(id, name, purpose) in ROWS {
            if !req.ids.contains(&id) {
                continue;
            }
            let bytes = downloads
                .available
                .as_ref()
                .and_then(|i| i.get(id))
                .map_or(0, |p| p.bytes);
            total += bytes;
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).font(bold(14.)));
                ui.colored_label(t.sub, purpose);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(mb(bytes));
                });
            });
            if let Some(job) = downloads.job.as_ref().filter(|job| job.active == id) {
                match job.state {
                    Progress::Receiving(n) => {
                        ui.add(ProgressBar::new(n as f32 / bytes.max(1) as f32).show_percentage());
                    }
                    Progress::Unpacking => {
                        ui.label("Installing…");
                    }
                }
            }
        }
        if !req.error.is_empty() {
            ui.colored_label(t.tint(RED), short(&req.error, 160));
        }
        ui.colored_label(
            t.sub,
            "Your files stay on this PC. Conversion continues automatically after installation.",
        );
        ui.separator();
        let mut confirm = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            if !req.downloading {
                let text = format!("Download & convert  ·  {}", mb(total));
                let button = Button::new(RichText::new(text).color(t.on_accent()))
                    .fill(t.accent)
                    .min_size(vec2(220., 34.))
                    .corner_radius(8.);
                confirm = ui.add_enabled(total > 0, button).clicked();
            }
            cancel = ui.button("Cancel").clicked();
        });
        if confirm {
            req.downloading = true;
            req.error.clear();
            let ids = req.ids.clone();
            downloads.begin(&ctx, ids, None);
        } else if cancel {
            self.cancel_request();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_separates_builtin_optional_and_impossible_conversions() {
        let e = Engines::default();
        let source = ["film.mp4".into(), "song.wav".into()];
        assert_eq!(packs::missing(&source, "mp3", &e), ["ffmpeg"]);
        assert!(packs::missing(&["sample.txt".into()], "pdf", &e).is_empty());
        assert!(packs::missing(&["sample.pdf".into()], "txt", &e).is_empty());
        assert!(packs::missing(&["sample.docx".into()], "pdf", &e).is_empty());
        assert!(packs::missing(&["sample.png".into()], "pdf", &e).is_empty());
        assert_eq!(
            packs::missing(&["a.png".into(), "b.doc".into()], "txt", &e),
            ["tesseract", "libreoffice"]
        );
        assert!(e.selectable(&["mp4".into()], true).contains(&"mp3"));
        assert!(!e.choices(&["mp4".into()]).contains(&"mp3"));
        assert!(!e.selectable(&["png".into()], true).contains(&"mp3"));
    }

    // The Windows packaging workflow copies this test executable next to
    // an isolated, genuine pack index. Never download into a developer build.
    #[cfg(windows)]
    #[test]
    fn hosted_download_prompt_and_resume() -> anyhow::Result<()> {
        if std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
            || std::env::var("RILE_TEST_PROMPT").as_deref() != Ok("yes")
        {
            return Ok(());
        }
        use eframe::egui::Event as InputEvent;
        let ctx = Context::default();
        configure(&ctx);
        let mut app = Desktop::new(vec![], Engines::discover());
        app.prefs.check_updates = false;
        app.home = false;
        let work = tempfile::tempdir()?;
        let source = work.path().join("photo.png");
        image::RgbImage::new(40, 23).save(&source)?;
        let dest = work.path().join("selected");
        app.add(vec![source.clone()]);
        app.settings.output = Some(dest.clone());
        app.select("jxl");
        assert!(app.choices(&[]).contains(&"jxl"));
        let draw = |app: &mut Desktop, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(box_at(0., 0., 895., 640.)),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| app.draw(ctx),
            )
        };
        for action in ["Cancel", "Download & convert"] {
            app.start();
            let started = std::time::Instant::now();
            while app.modal != Some(Dialog::Required) {
                assert!(
                    started.elapsed() < Duration::from_secs(15),
                    "No prompt: {}",
                    app.status
                );
                draw(&mut app, vec![]);
                thread::sleep(Duration::from_millis(15));
            }
            for _ in 0..4 {
                draw(&mut app, vec![]);
            }
            let frame = draw(&mut app, vec![]);
            let position = |label: &str| {
                frame.shapes.iter().find_map(|item| {
                    if let Shape::Text(text) = &item.shape
                        && text.galley.text().starts_with(label)
                    {
                        return Some(text.pos + text.galley.size() * 0.5);
                    }
                    None
                })
            };
            assert!(position("ImageMagick").is_some());
            assert!(position("FFmpeg").is_none());
            assert!(!app.engines.has("magick") && !dest.join("photo.jxl").exists());
            let pos = position(action).expect("Missing action");
            draw(&mut app, vec![InputEvent::PointerMoved(pos)]);
            for pressed in [true, false] {
                draw(
                    &mut app,
                    vec![
                        InputEvent::PointerMoved(pos),
                        InputEvent::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::default(),
                        },
                    ],
                );
            }
            while app.busy() {
                assert!(
                    started.elapsed() < Duration::from_secs(150),
                    "{}",
                    app.status
                );
                draw(&mut app, vec![]);
                if let Some(req) = app.downloads.requests.front() {
                    assert!(req.error.is_empty(), "{}", req.error);
                }
                thread::sleep(Duration::from_millis(25));
            }
            if action == "Cancel" {
                assert!(!dest.join("photo.jxl").exists() && Engines::discover().0.is_empty());
                assert_eq!(app.queue, [dunce::canonicalize(&source)?]);
            }
        }
        assert_eq!(app.engines.0.len(), 1);
        assert!(app.engines.bundled("magick"));
        assert_eq!(app.history.len(), 1, "{}", app.status);
        assert!(dest.join("photo.jxl").metadata()?.len() > 0);
        assert!(source.exists());
        Ok(())
    }
}
