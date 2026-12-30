//! The Windows desktop executable owns its tray and GUI in the same process.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(not(windows))]
fn main() -> std::io::Result<()> {
    let mut path = std::env::current_exe()?;
    path.set_file_name(format!("rile{}", std::env::consts::EXE_SUFFIX));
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
    use rile::{catalog::Engines, desktop};
    use std::{path::PathBuf, process::ExitCode};

    let files: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    // The update step must also work in silent installs with no window,
    // engine discovery, tray host or error dialogs.
    if files.len() == 1 && files[0] == std::path::Path::new("--migrate-startup") {
        return match desktop::migrate_startup() {
            Ok(_) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    // COM appends -Embedding to the registered local server command.
    let launch = if files
        .first()
        .is_some_and(|p| p == std::path::Path::new("--explorer"))
    {
        desktop::explorer_files().and_then(|paths| {
            if paths.is_empty() {
                return Ok(());
            }
            desktop::open(paths, Engines::discover())
        })
    } else {
        desktop::launch(files, Engines::discover())
    };
    match launch {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            use windows_sys::{Win32::UI::WindowsAndMessaging::*, w};
            let message: Vec<_> = format!("Rile could not start.\n\n{error:#}\0")
                .encode_utf16()
                .collect();
            // SAFETY: The message and title are terminated and live for the modal call.
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    message.as_ptr(),
                    w!("Rile"),
                    MB_OK | MB_ICONERROR,
                );
            }
            ExitCode::FAILURE
        }
    }
}
