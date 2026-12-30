use super::*;
use crate::{profile::WatchRule, watch};
use std::{
    collections::HashMap,
    sync::{atomic::AtomicBool, mpsc::Sender},
};

pub(super) enum Notice {
    Need(engines::Request),
    Frames(Box<video::Picker>),
    Item(Outcome),
    Problem(String),
    Stopped(PathBuf),
    #[cfg(windows)]
    Tray(gesture::Health),
    #[cfg(windows)]
    Available(updates::Upgrade),
    #[cfg(windows)]
    ShowUpdate,
    #[cfg(windows)]
    Input(gesture::Trace),
    #[cfg(windows)]
    AgentStopped(String),
    #[cfg(windows)]
    Gesture(bool),
    #[cfg(windows)]
    Open(bool),
    #[cfg(windows)]
    Explorer(Vec<PathBuf>),
    #[cfg(windows)]
    Settings,
}
pub(super) struct Background {
    pub tx: Sender<Notice>,
    pub wake: Arc<std::sync::OnceLock<Context>>,
    rx: Receiver<Notice>,
    #[cfg(windows)]
    explorer: Vec<PathBuf>,
    pub running: HashMap<PathBuf, Arc<AtomicBool>>,
}
impl Default for Background {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            wake: Arc::default(),
            rx,
            #[cfg(windows)]
            explorer: Vec::new(),
            running: HashMap::new(),
        }
    }
}
impl Background {
    pub fn stop_all(&self) {
        for flag in self.running.values() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}
impl Desktop {
    pub(super) fn restore(&mut self) {
        if let Some(path) = profile::path() {
            match Profile::load_current(&path) {
                Ok(mut prefs) => {
                    self.save_path = Some(path);
                    self.dark = prefs.dark;
                    self.history = std::mem::take(&mut prefs.history);
                    self.apply(prefs.defaults.clone());
                    self.prefs = prefs;
                    self.reset_view();
                }
                Err(e) => self.problem(format!("Cannot load settings. Changes are temporary. {e}")),
            }
        }
        #[cfg(windows)]
        {
            self.tray = gesture::Tray::start(
                self.prefs.clone(),
                self.engines.clone(),
                self.background.tx.clone(),
                self.background.wake.clone(),
            );
        }
        for rule in self.prefs.watches.clone() {
            self.start_watch(rule);
        }
    }

    pub(super) fn attach_window(&mut self, cc: &eframe::CreationContext<'_>) {
        let _ = self.background.wake.set(cc.egui_ctx.clone());
        #[cfg(windows)]
        if let Some(tray) = &self.tray {
            tray.attach(cc);
        }
        #[cfg(not(windows))]
        self.floating.connect(&cc.egui_ctx);
    }

    /// Until an explicit request for Home, this thread sleeps on the channel.
    /// The native tray owns the drag target and never needs an OpenGL window.
    #[cfg(windows)]
    pub(super) fn wait_for_home(&mut self) -> anyhow::Result<bool> {
        let mut missing_since = Some(std::time::Instant::now());
        loop {
            let event = if let Some(start) = missing_since {
                let remaining = Duration::from_secs(20).saturating_sub(start.elapsed());
                anyhow::ensure!(
                    !remaining.is_zero(),
                    "Windows could not register the tray icon. Restart Rile after Explorer is ready."
                );
                self.background.rx.recv_timeout(remaining).map_err(|_| anyhow::anyhow!(
                    "Windows could not register the tray icon. Restart Rile after Explorer is ready."
                ))?
            } else {
                self.background.rx.recv()?
            };
            match event {
                Notice::Open(quit) => return Ok(!quit),
                Notice::Explorer(paths) => {
                    self.add(paths);
                    self.home = false;
                    return Ok(true);
                }
                Notice::Frames(req) => {
                    self.frames.push_back(req);
                    return Ok(true);
                }
                Notice::Need(req) => {
                    self.downloads.requests.push_back(req);
                    return Ok(true);
                }
                Notice::ShowUpdate => {
                    self.modal = Some(Dialog::Updates);
                    return Ok(true);
                }
                Notice::Settings => {
                    self.modal = Some(Dialog::General);
                    return Ok(true);
                }
                Notice::AgentStopped(error) => anyhow::bail!("Windows tray unavailable. {error}"),
                Notice::Tray(ref health) => {
                    if health.icon {
                        missing_since = None;
                    } else {
                        missing_since.get_or_insert_with(std::time::Instant::now);
                    }
                }
                _ => {}
            }
            if self.handle_notice(event, None) {
                self.save_profile();
            }
        }
    }

    pub(super) fn problem(&mut self, msg: String) {
        self.error = true;
        self.status = msg;
    }
    pub(super) fn save_profile(&mut self) {
        self.prefs.dark = self.dark;
        // A folder chosen for a single batch must not redirect future quick drops.
        let mut defaults = profile::reusable(&self.configured());
        defaults.output = self.prefs.defaults.output.take();
        self.prefs.defaults = defaults;
        #[cfg(windows)]
        if let Some(tray) = &self.tray {
            let _ = tray.send.send((self.prefs.clone(), self.engines.clone()));
        }
        if let Some(path) = &self.save_path {
            let mut prefs = self.prefs.clone();
            if prefs.remember {
                prefs.history = self.history.clone();
            }
            if let Err(e) = prefs.save(path) {
                self.problem(format!("Could not save settings. {e}"))
            }
        }
    }
    pub(super) fn apply(&mut self, s: Settings) {
        self.max_width = s.width.unwrap_or(0);
        self.max_height = s.height.unwrap_or(0);
        self.settings = s;
        if self.settings.output.is_none() {
            self.settings.output.clone_from(&self.prefs.defaults.output);
        }
        self.results.clear();
        self.page_text.clear();
        self.split = 0;
        self.focus_selected(&self.choices(&[]));
    }
    pub(super) fn start_watch(&mut self, rule: WatchRule) {
        if self.background.running.contains_key(&rule.folder) {
            return;
        }
        let tx = self.background.tx.clone();
        let wake = self.background.wake.clone();
        let mut s = self.prefs.quick(&rule.target);
        // Keep output under this rule's root to avoid cross-watcher feedback.
        s.output = None;
        s.track_outputs = true;
        self.background
            .running
            .insert(rule.folder.clone(), s.cancel.clone());
        let engines = self.engines.clone();
        thread::spawn(move || {
            let w = watch::Watch {
                folder: rule.folder,
                recursive: rule.recursive,
                existing: false,
                move_originals: false,
                settle: Duration::from_secs(2),
            };
            let run = watch::run_configured(
                &w,
                &s,
                &engines,
                |_| {},
                |o| {
                    let _ = tx.send(Notice::Item(o.clone()));
                    if let Some(ctx) = wake.get() {
                        ctx.request_repaint();
                    }
                },
                |path, settings, tools| {
                    if !crate::packs::enabled() {
                        return None;
                    }
                    engines::ask(&[path.to_owned()], settings, tools, |req| {
                        let _ = tx.send(Notice::Need(req));
                        if let Some(ctx) = wake.get() {
                            ctx.request_repaint();
                        }
                    })
                    .ok()
                },
                |path, settings, tools| {
                    let mut pending = settings.clone();
                    pending.cancel = Arc::default();
                    video::configure_job(&[path.to_owned()], &pending, tools, |mut req| {
                        req.watch = Some(settings.cancel.clone());
                        let _ = tx.send(Notice::Frames(req));
                        if let Some(ctx) = wake.get() {
                            ctx.request_repaint();
                        }
                    })
                    .ok()
                },
            );
            if let Err(e) = run {
                let _ = tx.send(Notice::Problem(format!(
                    "Watch stopped for {}. {e:#}",
                    w.folder.display()
                )));
            }
            let _ = tx.send(Notice::Stopped(w.folder));
            if let Some(ctx) = wake.get() {
                ctx.request_repaint();
            }
        });
    }
    pub(super) fn background_events(&mut self, _ctx: &Context) {
        let mut changed = false;
        while let Ok(event) = self.background.rx.try_recv() {
            changed |= self.handle_notice(event, Some(_ctx));
        }
        // Files sent during conversion belong to the next batch. Never
        // reset the active worker or silently discard a shell selection.
        #[cfg(windows)]
        if !self.busy() && !self.background.explorer.is_empty() {
            let paths = std::mem::take(&mut self.background.explorer);
            self.add(paths);
            self.home = false;
            self.picker = None;
        }
        if changed {
            self.save_profile();
        }
    }

    fn handle_notice(&mut self, event: Notice, _view: Option<&Context>) -> bool {
        let mut changed = false;
        match event {
            Notice::Frames(req) => {
                self.frames.push_back(req);
                if let Some(ctx) = _view {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
            }
            Notice::Need(req) => {
                self.downloads.requests.push_back(req);
                if let Some(ctx) = _view {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
            }
            Notice::Item(o) => {
                if !self.busy() {
                    self.status = if let Some(e) = &o.error {
                        e.clone()
                    } else {
                        format!("{}   ·   {}", basename(&o.source), o.state)
                    };
                    self.error = o.failed();
                }
                self.history.insert(0, o);
                self.history.truncate(60);
                changed = true;
            }
            Notice::Problem(msg) => self.problem(msg),
            Notice::Stopped(root) => {
                self.background.running.remove(&root);
            }
            #[cfg(windows)]
            Notice::Available(build) => self.updates.announce(build),
            #[cfg(windows)]
            Notice::ShowUpdate => {
                if let Some(ctx) = _view {
                    self.show_home(ctx);
                }
                self.modal = Some(Dialog::Updates);
            }
            #[cfg(windows)]
            Notice::Input(trace) => {
                if let Some(tray) = &mut self.tray {
                    tray.trace = trace;
                }
            }
            #[cfg(windows)]
            Notice::Tray(health) => {
                if let Some(tray) = &mut self.tray {
                    let visible = health.icon;
                    tray.health = Some(health);
                    if std::mem::take(&mut self.pending_hide)
                        && visible
                        && let Some(_ctx) = _view
                    {
                        _ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                    }
                }
            }
            #[cfg(windows)]
            Notice::AgentStopped(error) => {
                self.tray = None;
                self.pending_hide = false;
                self.problem(format!("Tray and Ctrl + drag unavailable. {error}"));
                if let Some(ctx) = _view {
                    self.show_home(ctx);
                }
            }
            #[cfg(windows)]
            Notice::Gesture(enabled) => {
                self.prefs.gesture = enabled;
                changed = true;
            }
            #[cfg(windows)]
            Notice::Settings => {
                if let Some(ctx) = _view {
                    self.show_home(ctx);
                }
                self.modal = Some(Dialog::General);
            }
            #[cfg(windows)]
            Notice::Explorer(paths) => {
                self.background.explorer.extend(paths);
                self.pending_hide = false;
                if let Some(ctx) = _view {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
            }
            #[cfg(windows)]
            Notice::Open(quit) => {
                self.quit = quit;
                if let Some(ctx) = _view {
                    if quit {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    } else {
                        self.show_home(ctx);
                    }
                }
            }
        }
        changed
    }
    #[cfg(windows)]
    fn show_home(&mut self, ctx: &Context) {
        self.pending_hide = false;
        self.home = true;
        self.modal = None;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }
}
