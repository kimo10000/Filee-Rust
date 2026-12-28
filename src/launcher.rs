//! Small Windows launcher so Explorer starts the UI without a console window.
#![cfg_attr(windows, windows_subsystem = "windows")]
fn main() -> std::io::Result<()> {
    let mut path = std::env::current_exe()?;
    path.set_file_name(format!("filee{}", std::env::consts::EXE_SUFFIX));
    let mut command = std::process::Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .arg("gui")
        .arg("--")
        .args(std::env::args_os().skip(1))
        .spawn()?;
    Ok(())
}
