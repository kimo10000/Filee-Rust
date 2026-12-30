//! Windows sign-in is an explicit, per-account setting. Reading or saving
//! a portable profile never changes the user's startup applications.
use super::{ARG, Approval, Launch};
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

pub(super) const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub(super) const VALUE: *const u16 = w!("Rile");
pub(super) const LAUNCHER: &str = "rile-desktop.exe";
pub(super) const MAX_COMMAND: usize = 260;

pub(super) fn launcher(mut path: PathBuf, standalone: bool) -> PathBuf {
    // The CLI's 'gui' command opens Home. Register only the GUI-subsystem
    // launcher, which accepts the sign-in argument without opening Home.
    if !standalone {
        path.set_file_name(LAUNCHER);
    }
    dunce::simplified(&path).to_owned()
}

pub(super) fn command(path: &Path) -> Result<Vec<u16>> {
    ensure!(path.is_absolute(), "The startup path must be absolute.");
    let quote = u16::from(b'"');
    let mut cmd = vec![quote];
    cmd.extend(path.as_os_str().encode_wide());
    ensure!(
        !cmd[1..].contains(&quote) && !cmd.contains(&0),
        "Invalid startup path."
    );
    cmd.push(quote);
    cmd.extend(format!(" {ARG}").encode_utf16());
    cmd.push(0);
    ensure!(
        cmd.len() <= MAX_COMMAND,
        "Move Rile to a shorter path to enable startup."
    );
    Ok(cmd)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub path: PathBuf,
    pub launch: Launch,
}

fn parse(wide: &[u16]) -> Result<Entry> {
    let quote = u16::from(b'"');
    let [first, rest @ .., 0] = wide else {
        anyhow::bail!("Unexpected Rile startup entry.");
    };
    ensure!(
        *first == quote && !rest.contains(&0),
        "Unrecognized startup command. Entry left unchanged."
    );
    let end = rest
        .iter()
        .position(|v| *v == quote)
        .context("Missing closing quote in startup entry.")?;
    let path = PathBuf::from(OsString::from_wide(&rest[..end]));
    ensure!(path.is_absolute(), "Invalid Rile startup path.");
    let args = &rest[end + 1..];
    let launch = if args.is_empty() {
        Launch::Tray
    } else if args.iter().copied().eq(format!(" {ARG}").encode_utf16()) {
        Launch::SignIn
    } else if args.iter().copied().eq(" --home".encode_utf16()) {
        Launch::Home
    } else {
        anyhow::bail!("Another command uses the Rile entry. It was left unchanged.");
    };
    Ok(Entry { path, launch })
}

pub(super) struct Key(pub HSTRING);

impl Key {
    pub fn read(&self) -> Result<Option<Entry>> {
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
        ensure!(size.is_multiple_of(2), "Invalid startup value.");
        parse(&buffer[..size as usize / 2]).map(Some)
    }

    // Startup Apps has a separate user preference. Its binary record is
    // undocumented. Only interpret known layouts, never change that record.
    pub fn approval(&self) -> Approval {
        use windows_sys::Win32::System::Registry::RRF_RT_REG_BINARY;
        let mut data = [0u8; 12];
        let mut size = data.len() as u32;
        // SAFETY: all input strings are terminated. Size is in bytes.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                self.0.as_ptr(),
                VALUE,
                RRF_RT_REG_BINARY,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match code {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Approval::Default,
            ERROR_SUCCESS if size == 12 => {
                match u32::from_le_bytes([data[0], data[1], data[2], data[3]]) {
                    2 | 6 => Approval::Enabled,
                    3 | 7 => Approval::Disabled,
                    _ => Approval::Unknown,
                }
            }
            _ => Approval::Unknown,
        }
    }

    // Never call the general Fix action during an update. It can enable
    // startup, replace a different copy or open Windows Settings.
    pub fn migrate_legacy(&self, target: &Path, approval: &Key) -> Result<bool> {
        let Some(old) = self.read()? else {
            return Ok(false);
        };
        if old.launch != Launch::Tray
            || !old
                .path
                .as_os_str()
                .eq_ignore_ascii_case(target.as_os_str())
            || !matches!(approval.approval(), Approval::Default | Approval::Enabled)
        {
            return Ok(false);
        }
        // change rechecks the value immediately before writing and verifies
        // the new command. Missing files and overlong commands fail safely.
        self.change(Some(&old), Some(target))?;
        Ok(true)
    }

    pub fn change(&self, before: Option<&Entry>, after: Option<&Path>) -> Result<()> {
        ensure!(
            self.read()?.as_ref() == before,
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
            self.read()?
                == after.map(|path| Entry {
                    path: path.to_owned(),
                    launch: Launch::SignIn
                }),
            "Windows did not keep the startup change."
        );
        Ok(())
    }
}
