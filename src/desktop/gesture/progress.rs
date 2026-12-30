//! Only a running conversion owns the progress window. The final output
//! releases it before history delivery or worker teardown can delay the tray.
use super::*;
use popup::Meter;
use std::sync::atomic::AtomicBool;

const SHOW_AFTER: Duration = Duration::from_millis(300);

pub(super) struct Job {
    updates: Receiver<Update>,
    cancel: Arc<AtomicBool>,
    progress: crate::Progress,
    face: View,
    show_at: Option<Instant>,
    total: usize,
    done: usize,
    failed: bool,
    dismissed: bool,
}

impl Job {
    pub fn start(
        hwnd: HWND,
        paths: Vec<PathBuf>,
        target: &str,
        prefs: &Profile,
        engines: &Engines,
    ) -> Self {
        let mut settings = prefs.quick(target);
        let progress = crate::Progress::tracked();
        settings.progress = progress.clone();
        let cancel = settings.cancel.clone();
        let window = hwnd as isize;
        let updates = quick::worker_with_wake(paths, settings, engines.clone(), move || {
            // SAFETY: post a payload-free wake-up to the tray after queuing
            // each event. Only its owner thread touches the layered window.
            unsafe { PostMessageW(window as HWND, WM_NULL, 0, 0) };
        });
        Self {
            updates,
            progress,
            cancel,
            face: View {
                dark: prefs.dark,
                accent: prefs.accent,
                hint: target.to_uppercase(),
                ..Default::default()
            },
            show_at: None,
            total: 0,
            done: 0,
            failed: false,
            dismissed: false,
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn dismiss(&mut self) {
        self.dismissed = true;
    }

    pub fn report_error(&self) -> bool {
        self.failed && !self.dismissed && !self.cancel.load(Ordering::Relaxed)
    }

    pub fn view(&self, now: Instant) -> Option<View> {
        if self.dismissed || self.done >= self.total || now < self.show_at? {
            return None;
        }
        let mut face = self.face.clone();
        if self.cancel.load(Ordering::Relaxed) {
            face.caption = "Stopping…".into();
            face.progress = Some(Meter::Stopping);
        } else {
            let measured = self
                .progress
                .percent(self.total)
                .or_else(|| (self.total > 1).then(|| (100 * self.done / self.total) as u32));
            if let Some(value) = measured {
                let percent = value.min(99);
                face.caption = format!("{percent}%");
                face.progress = Some(Meter::Percent(percent));
            } else {
                // Unknown duration or an engine with no progress signal.
                let step = now.duration_since(self.show_at?).as_millis() / 100;
                face.caption = "Working…".into();
                face.progress = Some(Meter::Busy((step % 12) as u8));
            }
            if self.total > 1 && self.total < 1000 {
                face.hint = format!("{} · {}/{}", face.hint, self.done, self.total);
            }
        }
        Some(face)
    }

    /// Return true once the channel has reached a terminal state. A final
    /// Item can precede Done by an arbitrary interval, including on fast jobs.
    pub fn poll(&mut self, now: Instant, mut hide: impl FnMut(), notify: &impl Fn(Notice)) -> bool {
        loop {
            match self.updates.try_recv() {
                Ok(Update::Started(total)) => {
                    self.total = total;
                    self.show_at = Some(now + SHOW_AFTER);
                }
                Ok(Update::Frames(req)) => notify(Notice::Frames(req)),
                Ok(Update::Need(req)) => notify(Notice::Need(req)),
                Ok(Update::Item(out)) => {
                    self.done += 1;
                    self.failed |= out.failed();
                    if self.done >= self.total {
                        hide();
                    }
                    notify(Notice::Item(out));
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                terminal => {
                    hide();
                    self.show_at = None;
                    let error = match terminal {
                        Ok(Update::Done(Ok(()))) => return true,
                        Ok(Update::Done(Err(error))) => error,
                        _ => "Conversion worker stopped".into(),
                    };
                    self.failed = true;
                    notify(Notice::Problem(error));
                    return true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn channel() -> (Sender<Update>, Job) {
        let (tx, updates) = mpsc::channel();
        let job = Job {
            updates,
            cancel: Arc::default(),
            progress: crate::Progress::tracked(),
            face: View::default(),
            show_at: None,
            total: 0,
            done: 0,
            failed: false,
            dismissed: false,
        };
        (tx, job)
    }

    fn saved() -> Update {
        Update::Item(Outcome {
            source: "music.wav".into(),
            outputs: vec!["music.mp3".into()],
            error: None,
            receipts: vec![],
            state: "done".into(),
        })
    }

    #[test]
    fn hide_before_history_even_if_worker_exit_is_delayed() {
        let now = Instant::now();
        for total in [1, 2] {
            let (tx, mut job) = channel();
            let hidden = Cell::new(false);
            let hide = || hidden.set(true);
            assert!(tx.send(Update::Started(total)).is_ok());
            assert!(!job.poll(now, hide, &|_| unreachable!()));
            assert!(job.view(now).is_none());
            let shown = now + SHOW_AFTER;
            let face = job.view(shown).unwrap();
            if total == 1 {
                assert!(matches!(face.progress, Some(Meter::Busy(_))));
            } else {
                assert!(tx.send(saved()).is_ok());
                assert!(!job.poll(shown, hide, &|_| assert!(!hidden.get())));
                assert_eq!(job.view(shown).unwrap().caption, "50%");
            }
            assert!(tx.send(saved()).is_ok());
            assert!(!job.poll(shown, hide, &|_| assert!(hidden.get())));
            assert!(job.view(shown).is_none());
            let later = shown + Duration::from_secs(10);
            assert!(job.view(later).is_none());
            assert!(tx.send(Update::Done(Ok(()))).is_ok());
            assert!(job.poll(later, hide, &|_| unreachable!()));
            assert!(!job.report_error() && job.view(later).is_none());
        }
    }

    #[test]
    fn progress_is_measured_and_cancel_stops_the_worker() {
        let (tx, mut job) = channel();
        let now = Instant::now();
        let later = now + SHOW_AFTER;
        let worker = job.progress.task();
        let stop = job.cancel.clone();
        assert!(tx.send(Update::Started(1)).is_ok());
        assert!(!job.poll(now, || {}, &|_| {}));
        worker.report(37, 100);
        let view = job.view(later).unwrap();
        assert_eq!(view.caption, "37%");
        assert_eq!(view.progress, Some(Meter::Percent(37)));
        assert!(view.can_cancel());
        worker.report(100, 100);
        assert_eq!(job.view(later).unwrap().caption, "99%");
        job.cancel();
        assert!(stop.load(Ordering::Relaxed));
        assert!(!job.view(later).unwrap().can_cancel());
        assert!(tx.send(Update::Done(Err("Cancelled".into()))).is_ok());
        assert!(job.poll(later, || {}, &|_| {}));
        assert!(!job.report_error() && job.view(later).is_none());
    }

    #[test]
    fn quick_success_and_dismissal_stay_hidden() {
        let now = Instant::now();
        let (tx, mut job) = channel();
        assert!(tx.send(Update::Started(1)).is_ok());
        assert!(tx.send(saved()).is_ok());
        assert!(tx.send(Update::Done(Ok(()))).is_ok());
        assert!(job.poll(now, || {}, &|_| {}));
        assert!(!job.report_error() && job.view(now + SHOW_AFTER).is_none());

        let (tx, mut job) = channel();
        assert!(tx.send(Update::Started(1)).is_ok());
        assert!(!job.poll(now, || {}, &|_| {}));
        job.dismiss();
        assert!(job.view(now + SHOW_AFTER).is_none());
        assert!(!job.cancel.load(Ordering::Relaxed));
        assert!(tx.send(saved()).is_ok());
        assert!(tx.send(Update::Done(Ok(()))).is_ok());
        let recorded = Cell::new(false);
        assert!(job.poll(now, || {}, &|event| {
            recorded.set(matches!(event, Notice::Item(_)))
        }));
        assert!(recorded.get());
    }

    #[test]
    fn failed_and_disconnected_workers_clear_the_progress_view() {
        for disconnected in [false, true] {
            let now = Instant::now();
            let (tx, mut job) = channel();
            assert!(tx.send(Update::Started(1)).is_ok());
            assert!(!job.poll(now, || {}, &|_| {}));
            assert!(job.view(now + SHOW_AFTER).is_some());
            if !disconnected {
                assert!(tx.send(Update::Done(Err("failed".into()))).is_ok());
            }
            drop(tx);
            let hidden = Cell::new(false);
            assert!(job.poll(now, || hidden.set(true), &|event| {
                assert!(hidden.get() && matches!(event, Notice::Problem(_)));
            }));
            assert!(job.report_error() && job.view(now + SHOW_AFTER).is_none());
        }
    }
}
