//! Windows sign-in is an explicit, per-account setting. Reading or saving
//! a portable profile never changes the user's startup applications.
use super::{RED, Ui};
use anyhow::{Context, Result, ensure};
use std::{
    ffi::OsString,
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_core::HSTRING;
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_NOEXPAND, RRF_RT_REG_SZ, RegDeleteKeyValueW,
            RegGetValueW, RegSetKeyValueW,
        },
    },
    w,
};

#[cfg(test)]
mod tests;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: *const u16 = w!("Rile");
const LAUNCHER: &str = "rile-desktop.exe";
const MAX_COMMAND: usize = 260;

fn launcher(mut path: PathBuf, standalone: bool) -> PathBuf {
    // The CLI's 'gui' command opens Home. Register only the GUI-subsystem
    // launcher, which starts in the tray when invoked without arguments.
    if !standalone {
        path.set_file_name(LAUNCHER);
    }
    dunce::simplified(&path).to_owned()
}

fn command(path: &Path) -> Result<Vec<u16>> {
    ensure!(path.is_absolute(), "The startup path must be absolute.");
    let quote = u16::from(b'"');
    let mut cmd = vec![quote];
    cmd.extend(path.as_os_str().encode_wide());
    ensure!(
        !cmd[1..].contains(&quote) && !cmd.contains(&0),
        "Invalid startup path."
    );
    cmd.extend([quote, 0]);
    ensure!(
        cmd.len() <= MAX_COMMAND,
        "Move Rile to a shorter path to enable startup."
    );
    Ok(cmd)
}

struct Key(HSTRING);

impl Key {
    fn read(&self) -> Result<Option<PathBuf>> {
        let mut buffer = [0u16; MAX_COMMAND + 1];
        let mut size = size_of_val(&buffer) as u32;
        // SAFETY: the subkey and value are terminated UTF-16. The output
        // buffer stays live and its size is given to Windows in bytes.
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                self.0.as_ptr(),
                VALUE,
                RRF_RT_REG_SZ | RRF_NOEXPAND,
                null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match result {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => return Ok(None),
            ERROR_SUCCESS => {}
            code => return Err(io::Error::from_raw_os_error(code as i32).into()),
        }
        let wide = &buffer[..size as usize / 2];
        let quote = u16::from(b'"');
        let [first, path @ .., last, 0] = wide else {
            anyhow::bail!("Unexpected Rile startup entry.");
        };
        ensure!(
            *first == quote && *last == quote && !path.contains(&quote) && !path.contains(&0),
            "Another command already uses the Rile startup entry."
        );
        let path = PathBuf::from(OsString::from_wide(path));
        ensure!(path.is_absolute(), "Invalid Rile startup entry.");
        Ok(Some(path))
    }

    fn change(&self, before: Option<&Path>, after: Option<&Path>) -> Result<()> {
        ensure!(
            self.read()?.as_deref() == before,
            "Startup changed outside Rile. Check the setting again."
        );
        let result = if let Some(target) = after {
            ensure!(
                target.is_file(),
                "Keep rile-desktop.exe in the Rile folder to enable startup."
            );
            let cmd = command(target)?;
            // SAFETY: cmd includes its terminator and remains valid for the
            // call. Only the named value in this user's key is written.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    self.0.as_ptr(),
                    VALUE,
                    REG_SZ,
                    cmd.as_ptr().cast(),
                    size_of_val(cmd.as_slice()) as u32,
                )
            }
        } else {
            // SAFETY: both string pointers are terminated and valid. This
            // deletes only the named value, never the shared Run key.
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, self.0.as_ptr(), VALUE) }
        };
        if result != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(result as i32).into());
        }
        ensure!(
            self.read()?.as_deref() == after,
            "Windows did not keep the startup change."
        );
        Ok(())
    }
}

struct Registration {
    key: Key,
    target: PathBuf,
    current: Option<PathBuf>,
}

impl Registration {
    fn load(standalone: bool) -> Result<Self> {
        Self::read(
            Key(RUN.into()),
            launcher(std::env::current_exe()?, standalone),
        )
    }

    fn read(key: Key, target: PathBuf) -> Result<Self> {
        let current = key
            .read()
            .context("Cannot read the Windows startup entry")?;
        if let Some(old) = &current {
            ensure!(
                old == &target
                    || old
                        .file_name()
                        .is_some_and(|name| name.eq_ignore_ascii_case(LAUNCHER)),
                "Another app uses the Rile startup entry. It was left unchanged."
            );
        }
        Ok(Self {
            key,
            target,
            current,
        })
    }
}

#[derive(Default)]
pub(super) struct Control {
    pub(super) standalone: bool,
    cached: Option<Result<Registration>>,
    error: Option<String>,
}

impl Control {
    pub(super) fn refresh(&mut self) {
        self.cached = None;
        self.error = None;
    }

    pub(super) fn ui(&mut self, ui: &mut Ui) {
        let registration = self
            .cached
            .get_or_insert_with(|| Registration::load(self.standalone));
        let entry = match registration {
            Ok(entry) => entry,
            Err(e) => {
                ui.add_enabled(
                    false,
                    eframe::egui::Checkbox::new(&mut false, "Start with Windows"),
                );
                ui.colored_label(RED, format!("{e:#}"));
                return;
            }
        };
        let mut enabled = entry.current.is_some();
        let changed = ui.checkbox(&mut enabled, "Start with Windows").changed();
        let update = if let Some(old) = &entry.current
            && old != &entry.target
        {
            ui.horizontal(|ui| {
                ui.small("Startup points to a different copy.")
                    .on_hover_text(old.display().to_string());
                ui.button("Use this copy").clicked()
            })
            .inner
        } else {
            ui.small("Open Rile in the system tray when you sign in to this account.");
            false
        };
        if changed || update {
            let target = enabled.then_some(entry.target.as_path());
            self.error = entry
                .key
                .change(entry.current.as_deref(), target)
                .err()
                .map(|e| format!("Cannot change startup. {e:#}"));
            self.cached = None;
            ui.ctx().request_repaint();
        }
        if let Some(error) = &self.error {
            ui.colored_label(RED, error);
        }
    }
}
