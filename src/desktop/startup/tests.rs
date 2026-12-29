use super::*;
use std::fs;
use windows_sys::Win32::System::Registry::RegDeleteKeyW;

#[test]
fn quoted_launcher_with_spaces_and_unicode_has_no_arguments() -> Result<()> {
    let folder = Path::new(r"C:\My Tools\تحويل");
    let desktop = folder.join(LAUNCHER);
    assert_eq!(launcher(folder.join("rile.exe"), false), desktop);
    assert_eq!(launcher(desktop.clone(), true), desktop);
    let cmd = command(&desktop)?;
    assert_eq!(cmd.last(), Some(&0));
    assert_eq!(
        String::from_utf16(&cmd[..cmd.len() - 1])?,
        r#""C:\My Tools\تحويل\rile-desktop.exe""#
    );
    Ok(())
}

#[test]
fn rejects_relative_paths_arguments_and_overlong_commands() {
    for invalid in [
        "rile-desktop.exe",
        "C:\\rile.exe\" --extra",
        "C:\\bad\0path",
    ] {
        assert!(command(Path::new(invalid)).is_err());
    }
    let long = PathBuf::from(r"C:\").join("a".repeat(MAX_COMMAND));
    assert!(command(&long).is_err());
}

// Never use the real Run key in tests, even on a developer's computer.
struct TestKey(Key);
impl Drop for TestKey {
    fn drop(&mut self) {
        // SAFETY: the key name is a unique test-only, terminated UTF-16 string.
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, self.0.0.as_ptr()) };
    }
}

#[test]
fn sign_in_registration_round_trip_uses_only_the_test_key() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let name = dir.path().file_name().unwrap().to_string_lossy();
    let subkey = HSTRING::from(format!(r"Software\Rile-Test-{name}").as_str());
    let test = TestKey(Key(subkey.clone()));
    let key = &test.0;
    let first = dir.path().join("old folder").join(LAUNCHER);
    let next = dir.path().join("تحديث").join(LAUNCHER);
    for file in [&first, &next] {
        fs::create_dir(file.parent().unwrap())?;
        fs::write(file, [])?;
    }
    assert_eq!(key.read()?, None);
    assert!(
        key.change(None, Some(&dir.path().join("missing.exe")))
            .is_err()
    );
    assert_eq!(key.read()?, None);
    key.change(None, Some(&first))?;
    let state = Registration::read(Key(subkey.clone()), next.clone())?;
    assert_eq!(state.current.as_ref(), Some(&first));
    assert_ne!(state.current.as_ref(), Some(&state.target));
    assert!(key.change(None, Some(&next)).is_err());
    assert_eq!(key.read()?.as_ref(), Some(&first));
    key.change(Some(&first), Some(&next))?;
    assert_eq!(key.read()?.as_ref(), Some(&next));
    key.change(Some(&next), None)?;
    assert_eq!(key.read()?, None);

    let other = dir.path().join("unrelated.exe");
    fs::write(&other, [])?;
    key.change(None, Some(&other))?;
    assert!(Registration::read(Key(subkey), next).is_err());
    assert_eq!(key.read()?.as_ref(), Some(&other));
    Ok(())
}
