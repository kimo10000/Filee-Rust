//! A running app can identify its own launch command directly. Uptime is
//! context for the user, never evidence that a manual start was automatic.
use super::{ARG, Launch};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::{
        SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64},
        Threading::{GetCurrentProcess, GetProcessTimes},
        Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    },
};

pub(super) struct Session {
    pub launch: Launch,
    pub boot: String,
    pub started: String,
    pub checked: String,
}

fn local(value: FILETIME) -> Option<SYSTEMTIME> {
    let mut utc = SYSTEMTIME::default();
    let mut here = SYSTEMTIME::default();
    // SAFETY: valid input and output buffers. Null selects the local time zone.
    unsafe {
        if FileTimeToSystemTime(&value, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut here) == 0
        {
            return None;
        }
    }
    Some(here)
}

fn stamp(value: FILETIME) -> String {
    local(value).map_or_else(
        || "Unavailable".into(),
        |t| {
            format!(
                "{:04}-{:02}-{:02}  {:02}:{:02}",
                t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute
            )
        },
    )
}

impl Session {
    pub fn now() -> Self {
        let mut args = std::env::args_os().skip(1);
        let launch = match (args.next(), args.next()) {
            (Some(arg), None) if arg == ARG => Launch::SignIn,
            (None, None) => Launch::Tray,
            _ => Launch::Home,
        };
        let mut now = FILETIME::default();
        let mut created = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: the current process pseudo-handle remains valid. All output
        // slots are distinct and live for the entire call.
        let (elapsed, ok) = unsafe {
            GetSystemTimeAsFileTime(&mut now);
            (
                GetTickCount64(),
                GetProcessTimes(
                    GetCurrentProcess(),
                    &mut created,
                    &mut exit,
                    &mut kernel,
                    &mut user,
                ),
            )
        };
        let ticks = (u64::from(now.dwHighDateTime) << 32) | u64::from(now.dwLowDateTime);
        let start = ticks.saturating_sub(elapsed.saturating_mul(10_000));
        let boot = stamp(FILETIME {
            dwHighDateTime: (start >> 32) as u32,
            dwLowDateTime: start as u32,
        });
        let checked = local(now).map_or_else(
            || "Just checked".into(),
            |t| format!("Checked {:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond),
        );
        Self {
            launch,
            boot,
            started: if ok != 0 {
                stamp(created)
            } else {
                "Unavailable".into()
            },
            checked,
        }
    }
}
