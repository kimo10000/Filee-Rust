//! Diagnose this account's sign-in command separately from the running app.
//! Only an existing, enabled legacy command can be migrated by Setup.
//! Neither manual repairs nor updates edit StartupApproved.
mod registration;
mod session;
#[cfg(test)]
mod tests;

use super::{Palette, Ui, bold, rgb};
use anyhow::{Context, Result, ensure};
use eframe::egui::{Align, Button, Frame, Layout, RichText};
use registration::{Entry, Key, LAUNCHER, RUN, launcher};
use session::Session;
use std::path::PathBuf;

pub(super) const ARG: &str = "--startup";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// Setup invokes this on the new launcher before reopening Home. Only the
/// running executable can become the target. No path comes from arguments.
pub fn migrate_startup() -> Result<bool> {
    let target = launcher(std::env::current_exe()?, true);
    ensure!(
        target
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(LAUNCHER)),
        "Unexpected desktop launcher name."
    );
    Key(RUN.into()).migrate_legacy(&target, &Key(APPROVED.into()))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Launch {
    SignIn,
    Tray,
    Home,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Approval {
    Default,
    Enabled,
    Disabled,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Check,
    Register(bool),
    Windows,
    Installer,
}

#[derive(PartialEq, Eq, Debug)]
struct Status {
    title: &'static str,
    detail: &'static str,
    fix: Option<Action>,
}

struct Check {
    key: Key,
    target: PathBuf,
    current: Option<Entry>,
    available: bool,
    approval: Approval,
    session: Session,
}

impl Check {
    fn load(standalone: bool) -> Result<Self> {
        Self::read(
            Key(RUN.into()),
            launcher(std::env::current_exe()?, standalone),
            &Key(APPROVED.into()),
        )
    }

    fn read(key: Key, target: PathBuf, approval: &Key) -> Result<Self> {
        let current = key
            .read()
            .context("Cannot read the Windows startup entry")?;
        if let Some(old) = &current {
            ensure!(
                old.path == target
                    || old
                        .path
                        .file_name()
                        .is_some_and(|name| name.eq_ignore_ascii_case(LAUNCHER)),
                "Another app uses the Rile startup entry. It was left unchanged."
            );
        }
        Ok(Self {
            available: target.is_file(),
            key,
            target,
            current,
            approval: approval.approval(),
            session: Session::now(),
        })
    }

    fn status(&self) -> Status {
        use Action::*;
        let repair = Some(Register(true));
        let (title, detail, fix) = match &self.current {
            _ if !self.available => (
                "Launcher missing",
                "Fix opens the download page. Run the full installer to restore Rile.",
                Some(Installer),
            ),
            None => (
                "Off",
                "Fix turns on tray startup for this Windows account.",
                repair,
            ),
            Some(e) if e.path != self.target => (
                "Another copy is registered",
                "Fix switches startup to this copy of Rile.",
                repair,
            ),
            Some(e) if e.launch == Launch::Home => (
                "Startup opens Home",
                "Fix starts Rile quietly in the tray at sign-in.",
                repair,
            ),
            _ if self.approval == Approval::Disabled => (
                "Disabled in Windows",
                "Fix opens Startup apps. Turn on Rile there, then check again.",
                Some(Windows),
            ),
            _ if self.approval == Approval::Unknown => (
                "Check Windows permission",
                "Fix opens Startup apps so you can check if Rile is enabled.",
                Some(Windows),
            ),
            Some(e) if e.launch == Launch::Tray => (
                "Older startup entry",
                "Fix keeps tray startup and adds launch verification for the next sign-in.",
                repair,
            ),
            _ if self.session.launch == Launch::SignIn => (
                "Startup command active",
                "This copy is running with the registered sign-in command.",
                None,
            ),
            _ => (
                "Ready for sign-in",
                "After signing in, open Settings from the Rile tray icon.",
                None,
            ),
        };
        Status { title, detail, fix }
    }

    fn apply(&self, action: Action) -> Result<()> {
        match action {
            Action::Register(enabled) => self.key.change(
                self.current.as_ref(),
                enabled.then_some(self.target.as_path()),
            ),
            Action::Check => Ok(()),
            Action::Windows => open("ms-settings:startupapps"),
            Action::Installer => open(concat!(
                "https://github.com/kimo10000/Rile/releases/tag/v",
                env!("CARGO_PKG_VERSION")
            )),
        }
    }
}

// Only fixed Settings and release URLs reach this function, never the contents
// of the Run key or a command typed by the user.
fn open(uri: &str) -> Result<()> {
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        w,
    };
    let link = windows_core::HSTRING::from(uri);
    // SAFETY: the UTF-16 verb and target remain valid until the call returns.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            link.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!(result as isize > 32, "Windows could not open {uri}.");
    Ok(())
}

#[derive(Default)]
pub(super) struct Control {
    pub(super) standalone: bool,
    cached: Option<Result<Check>>,
    error: Option<String>,
}

impl Control {
    pub(super) fn refresh(&mut self) {
        self.cached = None;
        self.error = None;
    }

    pub(super) fn ui(&mut self, ui: &mut Ui, t: Palette) {
        let standalone = self.standalone;
        self.show(ui, t, || Check::load(standalone));
    }

    fn show(&mut self, ui: &mut Ui, t: Palette, load: impl FnOnce() -> Result<Check>) {
        let cached = self.cached.get_or_insert_with(load);
        let mut action = None;
        let warning = if t.dark { rgb(0xffca80) } else { rgb(0x8e4800) };
        let ok = if t.dark { rgb(0x78e5c6) } else { rgb(0x09664f) };
        Frame::NONE
            .fill(t.field)
            .corner_radius(10.)
            .inner_margin(11)
            .show(ui, |ui| {
                let check = cached.as_ref().ok();
                let mut enabled = check.is_some_and(|c| c.current.is_some());
                let status = check.map(Check::status);
                ui.horizontal(|ui| {
                    let inactive = &mut ui.visuals_mut().widgets.inactive;
                    inactive.bg_fill = t.panel;
                    inactive.bg_stroke = (1., t.sub).into();
                    if ui
                        .add_enabled(
                            check.is_some_and(|c| c.available || enabled),
                            eframe::egui::Checkbox::new(&mut enabled, "Start with Windows"),
                        )
                        .changed()
                    {
                        action = Some(Action::Register(enabled));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(fix) = status.as_ref().and_then(|s| s.fix)
                            && ui
                                .add_sized(
                                    [56., 28.],
                                    Button::new(
                                        RichText::new("Fix").color(t.on_accent()).font(bold(13.)),
                                    )
                                    .fill(t.accent)
                                    .stroke(eframe::egui::Stroke::NONE)
                                    .corner_radius(7.),
                                )
                                .clicked()
                        {
                            action = Some(fix);
                        }
                        if ui
                            .add_sized(
                                [90., 28.],
                                Button::new(RichText::new("Check now").color(t.fg))
                                    .fill(t.panel)
                                    .stroke((1., t.line))
                                    .corner_radius(7.),
                            )
                            .clicked()
                        {
                            action = Some(Action::Check);
                        }
                    });
                });
                if let (Some(check), Some(status)) = (check, status) {
                    let color = if status.fix.is_none() {
                        ok
                    } else if enabled || !check.available {
                        warning
                    } else {
                        t.sub
                    };
                    ui.horizontal(|ui| {
                        let label =
                            ui.label(RichText::new(status.title).font(bold(13.)).color(color));
                        if let Some(old) = &check.current {
                            label.on_hover_text(old.path.display().to_string());
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(&check.session.checked).small().color(t.sub));
                        });
                    });
                    ui.small(status.detail);
                    ui.separator();
                    let session = match check.session.launch {
                        Launch::SignIn => "Sign-in command",
                        Launch::Tray => "Tray launch",
                        Launch::Home => "App launch",
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.small(format!(
                            "Windows boot ≈ {}    ·    Rile started {}",
                            check.session.boot, check.session.started
                        ));
                    });
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("This session · {session}"))
                                .small()
                                .color(t.sub),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .link(
                                    RichText::new("Windows startup apps")
                                        .small()
                                        .color(t.accent),
                                )
                                .clicked()
                            {
                                action = Some(Action::Windows);
                            }
                        });
                    });
                } else if let Err(e) = cached.as_ref() {
                    ui.colored_label(warning, format!("{e:#}"));
                    if ui.link("Windows startup apps").clicked() {
                        action = Some(Action::Windows);
                    }
                }
            });
        if let Some(action) = action {
            self.error = match cached {
                Ok(check) => check.apply(action),
                Err(_) if action == Action::Windows => open("ms-settings:startupapps"),
                Err(_) => Ok(()),
            }
            .err()
            .map(|e| format!("{e:#}"));
            self.cached = None;
            ui.ctx().request_repaint();
        }
        if let Some(error) = &self.error {
            ui.colored_label(warning, error);
        }
    }
}
