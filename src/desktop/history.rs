//! History removal is metadata-only. Recycling needs an explicit confirmation
//! and a successful identity check for every selected output.
use super::*;
use crate::receipt::Receipt;
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};
type Item = (PathBuf, Receipt);
type Report = Vec<(Item, Result<(), String>)>;

#[derive(Default)]
pub(super) struct Manager {
    pub selected: HashSet<Item>,
    pub pending: Vec<Item>,
    pub from_history: bool,
    work: Option<Receiver<Report>>,
    next: Option<Instant>,
    states: HashMap<(PathBuf, Option<Receipt>), State>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Ready,
    Legacy,
    Missing,
    Changed,
}
impl State {
    pub fn hint(self) -> &'static str {
        match self {
            Self::Ready => "Delete file from disk",
            Self::Legacy => "Unverified output. Only history removal is available.",
            Self::Missing => "Moved or deleted",
            Self::Changed => "Changed since conversion",
        }
    }
}
impl Manager {
    pub fn busy(&self) -> bool {
        self.work.is_some()
    }
    pub fn state(&mut self, path: &Path, receipt: Option<&Receipt>) -> State {
        *self
            .states
            .entry((path.to_owned(), receipt.cloned()))
            .or_insert_with(|| {
                if !path.exists() {
                    State::Missing
                } else if let Some(id) = receipt {
                    if id.matches_root(path) {
                        State::Ready
                    } else {
                        State::Changed
                    }
                } else {
                    State::Legacy
                }
            })
    }
}
fn forget(history: &mut Vec<Outcome>, removed: &HashSet<Item>) {
    history.retain_mut(|o| {
        if o.outputs.is_empty() {
            return true;
        }
        for i in (0..o.outputs.len()).rev() {
            if let Some(Some(id)) = o.receipts.get(i)
                && removed.contains(&(o.outputs[i].clone(), id.clone()))
            {
                o.outputs.remove(i);
                o.receipts.remove(i);
            }
        }
        !o.outputs.is_empty()
    });
}

#[cfg(windows)]
fn recycle(path: &Path) -> anyhow::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            UI::Shell::{
                FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
                FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IShellItem,
                SHCreateItemFromParsingName,
            },
        },
        core::HSTRING,
    };
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let root = path
        .ancestors()
        .last()
        .ok_or_else(|| anyhow::anyhow!("Missing drive"))?;
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: null-terminated drive path. Restrict this action to local fixed
    // volumes, where the Windows Recycle Bin is available.
    anyhow::ensure!(
        unsafe { GetDriveTypeW(wide.as_ptr()) } == 3,
        "Recycle Bin unavailable on this drive"
    );
    // SAFETY: this worker owns its COM apartment. Drop all COM interfaces before
    // uninitializing. Keep the Shell warning if recycling is unavailable.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| -> anyhow::Result<()> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOperationFlags(
                FOFX_RECYCLEONDELETE
                    | FOF_ALLOWUNDO
                    | FOF_WANTNUKEWARNING
                    | FOF_NOCONFIRMATION
                    | FOF_SILENT
                    | FOF_NOERRORUI,
            )?;
            let item: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
            op.DeleteItem(&item, None)?;
            op.PerformOperations()?;
            anyhow::ensure!(
                !op.GetAnyOperationsAborted()?.as_bool(),
                "Recycling cancelled"
            );
            Ok(())
        })();
        CoUninitialize();
        result?;
    }
    anyhow::ensure!(!path.try_exists()?, "Windows could not recycle the output");
    Ok(())
}
#[cfg(not(windows))]
fn recycle(path: &Path) -> anyhow::Result<()> {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let result = Command::new("osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "tell application \"Finder\" to delete (POSIX file (item 1 of argv) as alias)",
            "-e",
            "end run",
        ])
        .arg(path)
        .status()?;
    #[cfg(not(target_os = "macos"))]
    let result = Command::new("gio")
        .args(["trash", "--"])
        .arg(path)
        .status()?;
    anyhow::ensure!(
        result.success() && !path.try_exists()?,
        "Could not move this output to Trash"
    );
    Ok(())
}
fn process(
    items: Vec<Item>,
    protected: Vec<PathBuf>,
    trash: impl Fn(&Path) -> anyhow::Result<()>,
) -> Report {
    items
        .into_iter()
        .map(|item| {
            let (path, id) = &item;
            let result = id
                .verify(path, &protected)
                .and_then(|_| trash(path))
                .map_err(|e| e.to_string());
            (item, result)
        })
        .collect()
}

impl Desktop {
    pub(super) fn poll_files(&mut self, ctx: &Context) {
        if !self.history.is_empty()
            && (self.home || self.modal == Some(Dialog::History))
            && ctx.input(|i| i.viewport().minimized != Some(true))
        {
            let now = Instant::now();
            if self.files.next.is_none_or(|v| v <= now) {
                self.files.states.clear();
                self.files.next = Some(now + Duration::from_secs(2));
            }
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        let Some(rx) = &self.files.work else { return };
        ctx.request_repaint_after(Duration::from_millis(100));
        match rx.try_recv() {
            Ok(report) => {
                let mut removed = HashSet::new();
                let mut errors = vec![];
                for (item, result) in report {
                    match result {
                        Ok(()) => {
                            removed.insert(item);
                        }
                        Err(err) => errors.push(format!("{} · {err}", basename(&item.0))),
                    }
                }
                forget(&mut self.history, &removed);
                forget(&mut self.results, &removed);
                self.error = !errors.is_empty();
                self.status = if errors.is_empty() {
                    format!("{} moved to {}", removed.len(), trash_name())
                } else {
                    format!("{} kept · {}", errors.len(), errors.join("  ·  "))
                };
                self.files.work = None;
                self.files.selected.clear();
                self.files.states.clear();
                self.thumbs = Default::default();
                self.dismiss_delete();
                self.save_profile();
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.files.work = None;
                self.problem("Could not complete recycling. Check the output folder.".into());
                self.dismiss_delete();
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    pub(super) fn dismiss_delete(&mut self) {
        if self.files.busy() {
            return;
        }
        self.files.pending.clear();
        self.modal = self.files.from_history.then_some(Dialog::History);
    }
    pub(super) fn history_panel(&mut self, ui: &mut Ui, t: Palette) {
        if self.history.is_empty() {
            ui.label("Completed jobs and errors will appear here.");
            return;
        }
        let mut remove = None;
        let mut pending = vec![];
        let mut eligible = HashSet::new();
        ScrollArea::vertical()
            .id_salt("history-list")
            .min_scrolled_height(340.)
            .max_height(340.)
            .show(ui, |ui| {
                for (index, row) in self.history.iter().enumerate() {
                    ui.push_id(index, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(short(&basename(&row.source), 32)).font(bold(14.)),
                            )
                            .on_hover_text(row.source.display().to_string());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .button("Remove from history")
                                    .on_hover_text("Keep all files on disk")
                                    .clicked()
                                {
                                    remove = Some(index);
                                }
                            });
                        });
                        if let Some(err) = &row.error {
                            ui.colored_label(RED, err);
                        } else if row.outputs.is_empty() {
                            ui.colored_label(t.sub, &row.state);
                        }
                        for (i, path) in row.outputs.iter().enumerate() {
                            let id = row.receipts.get(i).and_then(Option::as_ref);
                            let state = self.files.state(path, id);
                            ui.horizontal(|ui| {
                                if let Some(receipt) = id.filter(|_| state == State::Ready) {
                                    let item = (path.clone(), receipt.clone());
                                    eligible.insert(item.clone());
                                    let mut on = self.files.selected.contains(&item);
                                    if ui
                                        .checkbox(&mut on, "")
                                        .on_hover_text("Select output")
                                        .changed()
                                    {
                                        if on {
                                            self.files.selected.insert(item.clone());
                                        } else {
                                            self.files.selected.remove(&item);
                                        }
                                    }
                                }
                                if matches!(state, State::Ready | State::Legacy) {
                                    if ui
                                        .link(short(&basename(path), 29))
                                        .on_hover_text(path.display().to_string())
                                        .clicked()
                                    {
                                        reveal(path);
                                    }
                                } else {
                                    ui.label(short(&basename(path), 25));
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if let Some(id) = id.filter(|_| state == State::Ready) {
                                        let (rect, _) =
                                            ui.allocate_exact_size(vec2(116., 29.), Sense::hover());
                                        if button(
                                            ui,
                                            ("trash", i),
                                            rect,
                                            if path.is_dir() {
                                                "Delete set"
                                            } else {
                                                "Delete file"
                                            },
                                            "trash",
                                            blend(t.panel, RED, 0.1),
                                            RED,
                                        )
                                        .on_hover_text(state.hint())
                                        .clicked()
                                        {
                                            pending.push((path.clone(), id.clone()));
                                        }
                                        ui.colored_label(
                                            t.sub,
                                            if path.is_dir() {
                                                format!("{} files", id.files)
                                            } else {
                                                format!("{:.2} MB", id.bytes as f64 / 1e6)
                                            },
                                        );
                                    } else {
                                        ui.colored_label(
                                            t.sub,
                                            if state == State::Legacy {
                                                "Unverified"
                                            } else {
                                                state.hint()
                                            },
                                        )
                                        .on_hover_text(state.hint());
                                    }
                                });
                            });
                        }
                        ui.separator();
                    });
                }
            });
        self.files.selected.retain(|i| eligible.contains(i));
        ui.horizontal(|ui| {
            if ui
                .button("Clear history")
                .on_hover_text("Keep all files on disk")
                .clicked()
            {
                self.history.clear();
                self.files.selected.clear();
                self.thumbs = Default::default();
                self.save_profile();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let count = self.files.selected.len();
                if ui
                    .add_enabled(
                        count > 0,
                        Button::new(RichText::new(format!("Delete selected ({count})")).color(RED))
                            .min_size(vec2(150., 32.)),
                    )
                    .clicked()
                {
                    pending.extend(self.files.selected.iter().cloned());
                }
                if !eligible.is_empty()
                    && ui
                        .button(if count == eligible.len() {
                            "Select none"
                        } else {
                            "Select all"
                        })
                        .clicked()
                {
                    if count == eligible.len() {
                        self.files.selected.clear();
                    } else {
                        self.files.selected = eligible;
                    }
                }
            });
        });
        if self.error && !self.status.is_empty() {
            ui.colored_label(RED, short(&self.status, 75))
                .on_hover_text(&self.status);
        }
        if let Some(i) = remove
            && i < self.history.len()
        {
            self.history.remove(i);
            self.files.selected.clear();
            self.save_profile();
        } else if !pending.is_empty() {
            self.files.pending = pending;
            self.files.from_history = true;
            self.modal = Some(Dialog::Delete);
        }
    }
    pub(super) fn delete_panel(&mut self, ui: &mut Ui, t: Palette) {
        let total: u64 = self.files.pending.iter().map(|(_, r)| r.files).sum();
        ui.label(
            RichText::new(format!(
                "Move {total} {} to the {}?",
                if total == 1 { "file" } else { "files" },
                trash_name()
            ))
            .font(bold(15.)),
        );
        ScrollArea::vertical()
            .min_scrolled_height(175.)
            .max_height(175.)
            .show(ui, |ui| {
                for (path, id) in &self.files.pending {
                    ui.horizontal(|ui| {
                        ui.label(short(&basename(path), 30))
                            .on_hover_text(path.display().to_string());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.colored_label(t.sub, format!("{:.2} MB", id.bytes as f64 / 1e6));
                            if path.is_dir() {
                                ui.colored_label(t.sub, format!("{} files", id.files));
                            }
                        });
                    });
                    ui.colored_label(t.sub, short(&path.display().to_string(), 57))
                        .on_hover_text(path.display().to_string());
                }
            });
        ui.label("Originals stay in place. Rile skips changed or replaced outputs.");
        ui.separator();
        if self.files.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking and recycling outputs…");
            });
            return;
        }
        ui.horizontal(|ui| {
            if ui.button("  Cancel  ").clicked() {
                self.dismiss_delete();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.busy() && !self.files.pending.is_empty(),
                        Button::new(
                            RichText::new(format!("Move to {}", trash_name()))
                                .font(bold(14.))
                                .color(Color32::WHITE),
                        )
                        .fill(rgb(0xb72e49))
                        .min_size(vec2(183., 35.)),
                    )
                    .clicked()
                {
                    let protected = self
                        .queue
                        .iter()
                        .cloned()
                        .chain(self.history.iter().map(|o| o.source.clone()))
                        .collect();
                    let items = self.files.pending.clone();
                    let (tx, rx) = mpsc::channel();
                    self.files.work = Some(rx);
                    thread::spawn(move || {
                        let _ = tx.send(process(items, protected, recycle));
                    });
                }
            });
        });
    }
}
fn trash_name() -> &'static str {
    if cfg!(windows) {
        "Recycle Bin"
    } else {
        "Trash"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_and_changed_results_are_kept() -> anyhow::Result<()> {
        let legacy: Outcome =
            serde_json::from_str(r#"{"source":"a","state":"done","outputs":["b"]}"#)?;
        assert!(legacy.receipts.is_empty());
        let dir = tempfile::tempdir()?;
        let mut items = vec![];
        for i in 0..3 {
            let path = dunce::canonicalize(dir.path())?.join(format!("{i}.jpg"));
            std::fs::write(&path, b"app output")?;
            items.push((path.clone(), Receipt::record(&path, &Settings::default())?));
        }
        let mut rows = vec![Outcome {
            source: "x.mp4".into(),
            state: "done".into(),
            outputs: items.iter().map(|v| v.0.clone()).collect(),
            receipts: items.iter().map(|v| Some(v.1.clone())).collect(),
            error: None,
        }];
        let mut app = Desktop::new(vec![], Engines::default());
        app.files.pending = items.clone();
        app.dismiss_delete();
        assert!(app.files.pending.is_empty() && items.iter().all(|i| i.0.exists()));
        std::fs::write(&items[2].0, b"user data")?;
        let report = process(items, vec![], |_| Ok(()));
        assert!(report[2].1.is_err());
        let removed = report
            .into_iter()
            .filter_map(|(item, res)| res.is_ok().then_some(item))
            .collect();
        forget(&mut rows, &removed);
        assert_eq!(rows[0].outputs.len(), 1);
        assert_eq!(std::fs::read(&rows[0].outputs[0])?, b"user data");
        rows.clear();
        assert_eq!(dir.path().read_dir()?.count(), 3);
        Ok(())
    }
}
