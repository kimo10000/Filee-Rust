use super::*;
use crate::{profile::WatchRule, watch};
use std::{
    collections::HashMap,
    sync::{atomic::AtomicBool, mpsc::Sender},
};

pub(super) enum Notice {
    Item(Outcome),
    Problem(String),
    Stopped(PathBuf),
    #[cfg(windows)]
    Tray(gesture::Health),
    #[cfg(windows)]
    Input(gesture::Trace),
    #[cfg(windows)]
    AgentStopped(String),
    #[cfg(windows)]
    Gesture(bool),
    #[cfg(windows)]
    Open(bool),
    #[cfg(windows)]
    Queue(Vec<PathBuf>),
}
pub(super) struct Background {
    pub tx: Sender<Notice>,
    rx: Receiver<Notice>,
    pub running: HashMap<PathBuf, Arc<AtomicBool>>,
}
impl Default for Background {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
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
    pub(super) fn restore(&mut self, cc: &eframe::CreationContext<'_>) {
        if let Some(path) = profile::path() {
            match Profile::load(&path) {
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
                cc,
                self.prefs.clone(),
                self.engines.clone(),
                self.background.tx.clone(),
            );
        }
        #[cfg(not(windows))]
        {
            self.floating.connect(&cc.egui_ctx);
        }
        for rule in self.prefs.watches.clone() {
            self.start_watch(rule, &cc.egui_ctx);
        }
    }
    pub(super) fn problem(&mut self, msg: String) {
        self.error = true;
        self.status = msg;
    }
    pub(super) fn save_profile(&mut self) {
        self.prefs.dark = self.dark;
        self.prefs.defaults = profile::reusable(&self.configured());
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
        self.results.clear();
        self.page_text.clear();
        self.split = 0;
        self.focus_selected(&self.choices(&[]));
    }
    pub(super) fn start_watch(&mut self, rule: WatchRule, ctx: &Context) {
        if self.background.running.contains_key(&rule.folder) {
            return;
        }
        let tx = self.background.tx.clone();
        let ctx = ctx.clone();
        let mut s = self.prefs.quick(&rule.target);
        // Keep output under this rule's root to avoid cross-watcher feedback.
        s.output = None;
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
            let run = watch::run(
                &w,
                &s,
                &engines,
                |_| {},
                |o| {
                    let _ = tx.send(Notice::Item(o.clone()));
                    ctx.request_repaint();
                },
            );
            if let Err(e) = run {
                let _ = tx.send(Notice::Problem(format!(
                    "Watch stopped for {}. {e:#}",
                    w.folder.display()
                )));
            }
            let _ = tx.send(Notice::Stopped(w.folder));
            ctx.request_repaint();
        });
    }
    pub(super) fn background_events(&mut self, _ctx: &Context) {
        let mut changed = false;
        while let Ok(event) = self.background.rx.try_recv() {
            match event {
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
                        if std::mem::take(&mut self.pending_hide) && visible {
                            _ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                        }
                    }
                }
                #[cfg(windows)]
                Notice::AgentStopped(error) => {
                    self.tray = None;
                    self.pending_hide = false;
                    self.problem(format!("Tray and Ctrl + drag unavailable. {error}"));
                    self.show_home(_ctx);
                }
                #[cfg(windows)]
                Notice::Gesture(enabled) => {
                    self.prefs.gesture = enabled;
                    changed = true;
                }
                #[cfg(windows)]
                Notice::Open(quit) => {
                    self.quit = quit;
                    if quit {
                        _ctx.send_viewport_cmd(ViewportCommand::Close);
                    } else {
                        self.show_home(_ctx);
                    }
                }
                #[cfg(windows)]
                Notice::Queue(paths) => {
                    self.show_home(_ctx);
                    if self.busy() {
                        self.problem(
                            "The batch is still running. Drop the files again when it finishes."
                                .into(),
                        );
                    } else {
                        self.add(paths);
                        self.home = false;
                    }
                }
            }
        }
        if changed {
            self.save_profile();
        }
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
