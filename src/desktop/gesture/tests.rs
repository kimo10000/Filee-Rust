use super::*;

#[test]
fn close_waits_for_shell_and_quit_always_exits() {
    let ctx = Context::default();
    let mut app = Desktop::new(vec![], Engines::default());
    let (send, _rx) = mpsc::channel();
    app.tray = Some(Tray {
        send,
        health: None,
        trace: Trace::default(),
        manual: mpsc::channel().0,
        stopped: mpsc::channel().1,
        home: Arc::default(),
    });
    let frame = |app: &mut Desktop, close| {
        let mut input = RawInput::default();
        if close {
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .events
                .push(ViewportEvent::Close);
        }
        ctx.run(input, |ctx| {
            app.background_events(ctx);
            app.handle_close(ctx);
        })
        .viewport_output[&ViewportId::ROOT]
            .commands
            .clone()
    };
    let hide = ViewportCommand::Visible(false);
    let cancel = ViewportCommand::CancelClose;
    let commands = frame(&mut app, true);
    assert!(commands.contains(&cancel));
    assert!(!commands.contains(&hide));
    assert!(!app.can_gesture());
    let health = |app: &Desktop, icon: bool, failed: bool| {
        assert!(
            app.background
                .tx
                .send(Notice::Tray(Health {
                    icon,
                    drop_error: failed.then(|| "OLE error".to_string())
                }))
                .is_ok()
        );
    };
    health(&app, true, true);
    assert!(frame(&mut app, false).contains(&hide));
    assert!(!app.can_gesture());
    health(&app, false, false);
    let commands = frame(&mut app, true);
    assert!(!commands.contains(&hide) && !commands.contains(&cancel));
    assert!(app.can_gesture());
    health(&app, true, false);
    let commands = frame(&mut app, true);
    assert!(commands.contains(&hide) && commands.contains(&cancel));
    assert!(app.background.tx.send(Notice::Open(false)).is_ok());
    assert!(frame(&mut app, false).contains(&ViewportCommand::Visible(true)));
    app.quit = true;
    assert!(!frame(&mut app, true).contains(&cancel));
}

// Exercise the real STA, registered HWND, layered wheel and notification
// callback. Feed pointer samples directly, without moving the system mouse.
#[test]
fn windows_agent_shows_wheel_and_handles_tray_callback() -> anyhow::Result<()> {
    let _exclusive = INPUT_TEST.lock().unwrap();
    use std::cell::Cell;
    let (send, rx) = mpsc::channel();
    assert!(send.send((Profile::default(), Engines::default())).is_ok());
    let mut sender = Some(send);
    let mut tick = 0;
    let icon = Cell::new(false);
    let opened = Cell::new(false);
    let tray_exists = || {
        // SAFETY: This only looks up the Explorer tray window by class.
        unsafe { !FindWindowW(w!("Shell_TrayWnd"), null()).is_null() }
    };
    let notify = |notice| match notice {
        Notice::Tray(health) => {
            assert!(health.drop_error.is_none(), "{health:?}");
            // Service sessions may run without Explorer or any notification area.
            assert!(health.icon || !tray_exists(), "{health:?}");
            icon.set(health.icon);
        }
        Notice::Problem(problem) | Notice::AgentStopped(problem) => panic!("{problem}"),
        Notice::Open(false) => opened.set(true),
        _ => {}
    };
    let mut window = null_mut();
    agent(rx, mpsc::channel().1, notify, |hwnd| {
        window = hwnd;
        tick += 1;
        let mut pointer = quick::Pointer {
            down: true,
            modifier: true,
            at: pos2(360., 310.),
            ..Default::default()
        };
        // SAFETY: The test is running on the owner thread of this live HWND.
        unsafe {
            match tick {
                1 => {
                    assert_eq!(IsWindowVisible(hwnd), 0);
                    pointer.press = Some(pos2(40., 50.));
                }
                2 => {
                    assert_ne!(IsWindowVisible(hwnd), 0);
                    let mut rect = RECT::default();
                    assert_ne!(GetWindowRect(hwnd, &mut rect), 0);
                    assert!(rect.right - rect.left > 100);
                    assert_ne!(PostMessageW(hwnd, TRAY, 1, WM_LBUTTONUP as isize), 0);
                    // Simulate the broadcast sent after Explorer drops the icon.
                    if icon.get() {
                        let data = NOTIFYICONDATAW {
                            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                            hWnd: hwnd,
                            uID: 1,
                            ..Default::default()
                        };
                        assert_ne!(Shell_NotifyIconW(NIM_DELETE, &data), 0);
                        SendMessageW(hwnd, *TASKBAR.get().unwrap(), 0, 0);
                    }
                    pointer.modifier = false;
                }
                3 => {
                    assert!(!opened.get(), "a tray click must not open Home");
                    assert_ne!(IsWindowVisible(hwnd), 0);
                    if icon.get() {
                        let data = NOTIFYICONDATAW {
                            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                            hWnd: hwnd,
                            uID: 1,
                            ..Default::default()
                        };
                        assert_ne!(Shell_NotifyIconW(NIM_MODIFY, &data), 0);
                    }
                    pointer.escape = true;
                }
                _ => {
                    assert_eq!(IsWindowVisible(hwnd), 0);
                    drop(sender.take());
                }
            }
        }
        pointer
    })?;
    assert_eq!(tick, 4);
    // SAFETY: IsWindow accepts a handle which may have been destroyed.
    assert_eq!(unsafe { IsWindow(window) }, 0);
    Ok(())
}

#[test]
fn background_notices_persist_settings_and_history_without_opening_home() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut app = Desktop::new(vec![], Engines::default());
    app.save_path = Some(path.clone());
    let tx = &app.background.tx;
    for event in [
        Notice::Tray(Health {
            icon: true,
            drop_error: None,
        }),
        Notice::Input(Trace {
            ctrl: true,
            observer: true,
            last: "Ctrl detected",
        }),
        Notice::Gesture(false),
        Notice::Item(Outcome {
            source: dir.path().join("a.png"),
            state: "done".into(),
            outputs: vec![dir.path().join("a.jpg")],
            error: None,
        }),
        Notice::Open(true),
    ] {
        assert!(tx.send(event).is_ok());
    }
    assert!(!app.wait_for_home().unwrap());
    assert!(app.background.wake.get().is_none());
    let profile = Profile::load(&path).unwrap();
    assert!(!profile.gesture);
    assert_eq!(profile.history.len(), 1);
}

#[test]
fn home_and_batch_are_only_created_on_request() {
    let mut app = Desktop::new(vec![], Engines::default());
    assert!(app.background.tx.send(Notice::Open(false)).is_ok());
    assert!(app.wait_for_home().unwrap());
    assert!(app.home);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("wheel.png");
    image::RgbImage::new(4, 3).save(&file).unwrap();
    assert!(app.background.tx.send(Notice::Queue(vec![file])).is_ok());
    assert!(app.wait_for_home().unwrap());
    assert!(!app.home);
    assert_eq!(app.queue.len(), 1);
}
