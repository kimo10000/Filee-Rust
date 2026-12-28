//! The Windows desktop executable owns its tray and GUI in the same process.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(not(windows))]
fn main() -> std::io::Result<()> {
    let mut path = std::env::current_exe()?;
    path.set_file_name(format!("filee{}", std::env::consts::EXE_SUFFIX));
    let mut command = std::process::Command::new(path);
    command
        .arg("gui")
        .arg("--")
        .args(std::env::args_os().skip(1))
        .spawn()?;
    Ok(())
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use filee_rs::{catalog::Engines, desktop};
    use std::{path::PathBuf, process::ExitCode};

    let files = std::env::args_os().skip(1).map(PathBuf::from).collect();
    match desktop::launch(files, Engines::discover()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            use windows_sys::{Win32::UI::WindowsAndMessaging::*, w};
            let message: Vec<_> = format!("Filee could not start.\n\n{error:#}\0")
                .encode_utf16()
                .collect();
            // SAFETY: The message and title are terminated and live for the modal call.
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    message.as_ptr(),
                    w!("Filee Rust"),
                    MB_OK | MB_ICONERROR,
                );
            }
            ExitCode::FAILURE
        }
    }
}
