use super::*;
use crate::desktop::configure;
use eframe::egui::{
    CentralPanel, Context as Gui, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput,
    Rect, Shape, vec2,
};
use registration::{MAX_COMMAND, VALUE, command};
use std::{fs, path::Path};
use windows_core::HSTRING;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_BINARY, REG_SZ, RegDeleteKeyW, RegSetKeyValueW,
};

#[test]
fn quoted_launcher_with_spaces_and_unicode_has_one_sign_in_argument() -> Result<()> {
    let folder = Path::new(r"C:\My Tools\تحويل");
    let desktop = folder.join(LAUNCHER);
    assert_eq!(launcher(folder.join("rile.exe"), false), desktop);
    assert_eq!(launcher(desktop.clone(), true), desktop);
    let cmd = command(&desktop)?;
    assert_eq!(cmd.last(), Some(&0));
    assert_eq!(
        String::from_utf16(&cmd[..cmd.len() - 1])?,
        r#""C:\My Tools\تحويل\rile-desktop.exe" --startup"#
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

// Test writes are always directed at unique, disposable keys. No developer
// or runner startup entry is modified, including the Windows approval flag.
struct TestKey(Key);
impl TestKey {
    fn new(dir: &Path, label: &str) -> Self {
        let name = dir.file_name().unwrap().to_string_lossy();
        Self(Key(HSTRING::from(
            format!(r"Software\Rile-Test-{name}-{label}").as_str(),
        )))
    }

    fn write(&self, kind: u32, bytes: &[u8]) {
        // SAFETY: terminated UTF-16 key and value, valid byte slice.
        assert_eq!(
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    self.0.0.as_ptr(),
                    VALUE,
                    kind,
                    bytes.as_ptr().cast(),
                    bytes.len() as u32,
                )
            },
            0
        );
    }

    fn text(&self, text: &str) {
        let bytes: Vec<_> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        self.write(REG_SZ, &bytes);
    }

    fn check(&self, target: &Path, approval: &TestKey) -> Result<Check> {
        Check::read(Key(self.0.0.clone()), target.to_owned(), &approval.0)
    }
}

impl Drop for TestKey {
    fn drop(&mut self) {
        // SAFETY: the name is a unique, test-only, terminated UTF-16 string.
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, self.0.0.as_ptr()) };
    }
}

#[test]
fn repair_respects_windows_permission_and_separates_launch_from_registration() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let key = TestKey::new(dir.path(), "Run");
    let win = TestKey::new(dir.path(), "Approval");
    let target = dir.path().join(LAUNCHER);
    fs::write(&target, [])?;
    assert_eq!(win.0.approval(), Approval::Default);
    let check = || key.check(&target, &win);
    assert_eq!(check()?.status().title, "Off");
    assert!(key.0.read()?.is_none());
    check()?.apply(Action::Register(true))?;
    let original = key.0.read()?;
    let mut ready = check()?;
    assert_ne!(ready.session.started, "Unavailable");
    assert_ne!(ready.session.boot, "Unavailable");
    for mode in [Launch::Home, Launch::Tray] {
        ready.session.launch = mode;
        assert_eq!(ready.status().title, "Ready for sign-in");
    }
    ready.session.launch = Launch::SignIn;
    assert_eq!(ready.status().title, "Startup command active");
    for (code, expected) in [
        (2, Approval::Enabled),
        (3, Approval::Disabled),
        (6, Approval::Enabled),
        (7, Approval::Disabled),
        (99, Approval::Unknown),
    ] {
        let mut value = [0u8; 12];
        value[0] = code;
        win.write(REG_BINARY, &value);
        let state = check()?;
        assert_eq!(state.approval, expected);
        assert_eq!(
            state.status().fix,
            (expected != Approval::Enabled).then_some(Action::Windows)
        );
        assert_eq!(key.0.read()?, original);
        assert_eq!(win.0.approval(), expected);
    }
    win.write(REG_BINARY, &[2]);
    assert_eq!(win.0.approval(), Approval::Unknown);
    win.text("unsupported");
    assert_eq!(win.0.approval(), Approval::Unknown);
    fs::remove_file(&target)?;
    assert_eq!(check()?.status().fix, Some(Action::Installer));
    assert!(ready.apply(Action::Register(true)).is_err());
    assert_eq!(key.0.read()?, original);
    Ok(())
}

#[test]
fn upgrade_only_migrates_enabled_legacy_commands_once() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let key = TestKey::new(dir.path(), "Run");
    let win = TestKey::new(dir.path(), "Approval");
    let target = dir.path().join("My tools تحويل").join(LAUNCHER);
    fs::create_dir(target.parent().unwrap())?;
    fs::write(&target, [])?;
    let upgrade = || key.0.migrate_legacy(&target, &win.0);
    let old = format!("\"{}\"", target.display());
    assert!(!upgrade()?);
    assert!(key.0.read()?.is_none());
    for (state, allowed) in [
        (None, true),
        (Some(2), true),
        (Some(6), true),
        (Some(3), false),
        (Some(7), false),
        (Some(55), false),
    ] {
        if let Some(code) = state {
            let mut record = [0; 12];
            record[0] = code;
            win.write(REG_BINARY, &record);
        }
        key.text(&old);
        let approval = win.0.approval();
        assert_eq!(upgrade()?, allowed);
        let entry = key.0.read()?.unwrap();
        assert_eq!(entry.path, target);
        assert_eq!(
            entry.launch,
            if allowed {
                Launch::SignIn
            } else {
                Launch::Tray
            }
        );
        assert_eq!(win.0.approval(), approval);
        assert!(!upgrade()?);
        assert_eq!(key.0.read()?.as_ref(), Some(&entry));
    }
    win.write(REG_BINARY, &[2]);
    assert!(!upgrade()?);
    assert_eq!(key.0.read()?.unwrap().launch, Launch::Tray);
    Ok(())
}

#[test]
fn upgrade_preserves_other_copies_unrecognized_values_and_missing_launchers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let key = TestKey::new(dir.path(), "Run");
    let win = TestKey::new(dir.path(), "Approval");
    let target = dir.path().join(LAUNCHER);
    let upgrade = || key.0.migrate_legacy(&target, &win.0);
    let old = format!("\"{}\"", target.display());
    key.text(&old);
    assert!(upgrade().is_err());
    assert_eq!(key.0.read()?.unwrap().launch, Launch::Tray);
    fs::write(&target, [])?;
    for text in [
        format!("\"{}\"", dir.path().join("other").join(LAUNCHER).display()),
        format!("\"{}\"", dir.path().join("different.exe").display()),
        format!("{old} --home"),
        format!("{old} --startup"),
    ] {
        key.text(&text);
        let before = key.0.read()?;
        assert!(!upgrade()?);
        assert_eq!(key.0.read()?, before);
    }
    for text in ["invalid", &format!("{old} --custom")] {
        key.text(text);
        assert!(upgrade().is_err());
        assert!(key.0.read().is_err());
    }
    Ok(())
}

#[test]
fn old_entries_are_repairable_but_foreign_and_changed_commands_are_preserved() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let key = TestKey::new(dir.path(), "Run");
    let approval = TestKey::new(dir.path(), "Approval");
    let target = dir.path().join(LAUNCHER);
    fs::write(&target, [])?;
    let check = || key.check(&target, &approval);
    let old = format!("\"{}\"", target.display());
    for suffix in ["", " --home"] {
        key.text(&format!("{old}{suffix}"));
        let old_check = check()?;
        assert_eq!(old_check.status().fix, Some(Action::Register(true)));
        old_check.apply(old_check.status().fix.unwrap())?;
        assert_eq!(key.0.read()?.unwrap().launch, Launch::SignIn);
        assert!(old_check.apply(Action::Register(false)).is_err());
    }
    let stale = check()?;
    let unrelated = dir.path().join("different.exe");
    key.text(&format!("\"{}\"", unrelated.display()));
    assert!(check().is_err());
    assert!(stale.apply(Action::Register(true)).is_err());
    assert_eq!(key.0.read()?.unwrap().path, unrelated);
    for command in [
        "\"relative.exe\"",
        "malformed",
        &format!("{old} --extra"),
        &format!("{old} --startup --home"),
    ] {
        key.text(command);
        assert!(check().is_err());
        assert!(stale.apply(Action::Register(false)).is_err());
    }
    Ok(())
}

fn position(frame: &FullOutput, text: &str) -> Option<Pos2> {
    frame.shapes.iter().find_map(|s| {
        if let Shape::Text(t) = &s.shape
            && t.galley.text() == text
        {
            Some(t.pos + t.galley.size() * 0.5)
        } else {
            None
        }
    })
}

fn click(draw: &mut impl FnMut(Vec<Event>) -> FullOutput, text: &str) -> Result<()> {
    let pos = position(&draw(vec![]), text).with_context(|| format!("Missing {text}"))?;
    draw(vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        draw(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        }]);
    }
    Ok(())
}

// Exercise the actual controls. On a hosted Windows runner, use the command
// read back after repair to test a real installed Rile launch and relaunch.
#[test]
fn startup_checkbox_controls_the_tray_launcher() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let key = TestKey::new(dir.path(), "Run");
    let approval = TestKey::new(dir.path(), "Approval");
    let installed = std::env::var_os("RILE_TEST_STARTUP").map(PathBuf::from);
    let target = match &installed {
        Some(path) => {
            assert_eq!(std::env::var("RUNNER_ENVIRONMENT")?, "github-hosted");
            assert!(crate::desktop::explorer::owns_verb(path));
            let foreign = dir.path().join(LAUNCHER);
            assert!(!crate::desktop::explorer::owns_verb(&foreign));
            launcher(path.clone(), true)
        }
        None => {
            let copy = dir.path().join("Rile test تطبيق").join(LAUNCHER);
            fs::create_dir(copy.parent().unwrap())?;
            fs::write(&copy, [])?;
            copy
        }
    };
    assert_eq!(target, launcher(target.with_file_name("rile.exe"), false));
    let ctx = Gui::default();
    configure(&ctx);
    let mut control = Control::default();
    let mut draw = |events| {
        ctx.run(
            RawInput {
                events,
                focused: true,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(472., 400.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let palette = Palette::new(true, Default::default());
                    control.show(ui, palette, || key.check(&target, &approval));
                });
            },
        )
    };
    assert!(position(&draw(vec![]), "Off").is_some());
    click(&mut draw, "Check now")?;
    assert_eq!(key.0.read()?, None);
    click(&mut draw, "Start with Windows")?;
    let registered = key.0.read()?.context("Not enabled")?;
    assert_eq!(registered.path, target);
    assert_eq!(registered.launch, Launch::SignIn);
    assert!(position(&draw(vec![]), "Fix").is_none());
    click(&mut draw, "Start with Windows")?;
    assert_eq!(key.0.read()?, None);
    click(&mut draw, "Fix")?;
    assert_eq!(key.0.read()?.as_ref(), Some(&registered));
    draw(vec![]);
    let old = dir.path().join("missing").join(LAUNCHER);
    key.text(&format!("\"{}\"", old.display()));
    click(&mut draw, "Check now")?;
    assert!(position(&draw(vec![]), "Another copy is registered").is_some());
    assert_eq!(key.0.read()?.unwrap().path, old);
    click(&mut draw, "Fix")?;
    let repaired = key.0.read()?.context("Missing repair")?;
    assert_eq!(repaired, registered);
    assert!(position(&draw(vec![]), "Ready for sign-in").is_some());
    println!("Check now found a stale path and Fix restored the startup command");
    if installed.is_some() {
        let test_runner = std::env::current_exe()?.with_file_name("tray-test.exe");
        let status = std::process::Command::new(test_runner)
            .arg("--nocapture")
            .env("RILE_PACKAGED_EXE", repaired.path)
            .env("RILE_TEST_STARTUP_ARG", ARG)
            .status()?;
        assert!(status.success());
        println!("Registered launcher opened in tray, stayed hidden on relaunch and quit cleanly");
    }
    click(&mut draw, "Start with Windows")?;
    assert_eq!(key.0.read()?, None);
    println!("Start with Windows checkbox enabled and removed the isolated startup entry");
    Ok(())
}
