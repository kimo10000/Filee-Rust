//! Launch the GUI-subsystem executable in tray or Windows sign-in mode.
//! Works on a headless runner, without creating or sending keyboard input.
#![cfg(all(windows, feature = "desktop"))]
use std::{
    path::Path,
    process::{Child, Command, ExitStatus},
    ptr::null,
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::*,
    },
    w,
};

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
impl Process {
    fn launch(root: &Path) -> Self {
        let exe = std::env::var_os("RILE_PACKAGED_EXE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_rile-desktop").into());
        let mut command = Command::new(exe);
        if let Some(arg) = std::env::var_os("RILE_TEST_STARTUP_ARG") {
            assert_eq!(arg, "--startup");
            command.arg(arg);
        }
        let child = command
            .current_dir(root)
            .env("APPDATA", root)
            .spawn()
            .unwrap();
        Self(child)
    }
    fn wait(&mut self) -> ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "tray process did not exit");
            thread::sleep(Duration::from_millis(25));
        }
    }
}
unsafe extern "system" fn hidden(hwnd: HWND, pid: LPARAM) -> i32 {
    // SAFETY: EnumWindows provides a top-level handle. Stop on the first
    // visible window belonging to the test's own process.
    unsafe {
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, &mut owner);
        (owner != pid as u32 || IsWindowVisible(hwnd) == 0) as i32
    }
}

#[test]
fn tray_executable_stays_hidden_on_launch_relaunch_and_quit() {
    let profile = tempfile::tempdir().unwrap();
    let class = w!("Rile.QuickDrop");
    // SAFETY: We only send WM_CLOSE after verifying ownership. Leave any
    // already running developer instance alone.
    unsafe {
        if !FindWindowW(class, null()).is_null()
            || !FindWindowW(w!("FileeRust.QuickDrop"), null()).is_null()
        {
            assert!(
                std::env::var_os("RILE_PACKAGED_EXE").is_none(),
                "Another Rile instance prevents package verification"
            );
            return;
        }
        let mut first = Process::launch(profile.path());
        let pid = first.0.id();
        let deadline = Instant::now() + Duration::from_secs(8);
        let hwnd = loop {
            assert_ne!(
                EnumWindows(Some(hidden), pid as LPARAM),
                0,
                "unexpected visible window"
            );
            let hwnd = FindWindowW(class, null());
            if !hwnd.is_null() {
                break hwnd;
            }
            assert!(first.0.try_wait().unwrap().is_none());
            assert!(Instant::now() < deadline, "no tray host appeared");
            thread::sleep(Duration::from_millis(25));
        };
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, &mut owner);
        assert_eq!(owner, pid);
        assert_ne!(
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW,
            0
        );
        assert!(Process::launch(profile.path()).wait().success());
        for _ in 0..12 {
            assert!(first.0.try_wait().unwrap().is_none());
            assert_ne!(
                EnumWindows(Some(hidden), pid as LPARAM),
                0,
                "a second launch opened a window"
            );
            thread::sleep(Duration::from_millis(25));
        }
        assert_ne!(PostMessageW(hwnd, WM_CLOSE, 0, 0), 0);
        assert!(first.wait().success());
        assert_eq!(IsWindow(hwnd), 0);
    }
}
