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
    agent(rx, mpsc::channel().1, notify, |hwnd, _, _| {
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
                    assert!(opened.get(), "a tray click opens Home");
                    assert_eq!(IsWindowVisible(hwnd), 0, "no wheel on tray click");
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
            receipts: vec![],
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
fn settings_opens_from_tray_on_first_use_and_after_hiding() {
    let mut app = Desktop::new(vec![], Engines::default());
    assert!(app.background.tx.send(Notice::Settings).is_ok());
    assert!(app.wait_for_home().unwrap());
    assert!(app.modal == Some(Dialog::General));
    app.modal = None;
    app.home = false;
    assert!(app.background.tx.send(Notice::Settings).is_ok());
    app.background_events(&Context::default());
    assert!(app.home && app.modal == Some(Dialog::General));
}

#[test]
fn home_opens_only_on_explicit_request() {
    let mut app = Desktop::new(vec![], Engines::default());
    assert!(app.background.tx.send(Notice::Open(false)).is_ok());
    assert!(app.wait_for_home().unwrap());
    assert!(app.home);
    assert!(app.queue.is_empty());
}

// Exercise actual Shell data and the registered target on a noninteractive
// Windows runner. Pointer samples are local to the test, including Ctrl.
#[test]
fn ctrl_drag_miss_stays_in_tray_and_next_drag_accepts_a_delayed_drop() -> anyhow::Result<()> {
    use std::cell::Cell;
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
    use windows_core::HSTRING;

    let _exclusive = INPUT_TEST.lock().unwrap();
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("drag.png");
    image::RgbImage::new(12, 12).save(&file)?;
    let original = std::fs::read(&file)?;
    let (tx, rx) = mpsc::channel();
    assert!(tx.send((Profile::default(), Engines::default())).is_ok());
    let mut sender = Some(tx);
    let mut tick = 0;
    let completed = Cell::new(false);
    let notify = |event| match event {
        Notice::Open(_) => panic!("a drag must never open Home or quit the app"),
        Notice::AgentStopped(e) | Notice::Problem(e) => panic!("{e}"),
        Notice::Tray(health) => assert!(health.drop_error.is_none()),
        Notice::Item(out) => {
            assert!(!out.failed());
            assert!(!completed.replace(true), "unexpected second conversion");
        }
        _ => {}
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    agent(rx, mpsc::channel().1, notify, |hwnd, target, _| {
        assert!(
            Instant::now() < deadline,
            "conversion timeout at step {tick}"
        );
        tick += 1;
        let mut pointer = quick::Pointer {
            at: pos2(350., 300.),
            modifier: true,
            ..Default::default()
        };
        // SAFETY: All Shell objects and window calls stay on the agent STA.
        // The local image is the only data object passed to the target.
        unsafe {
            match tick {
                1 | 3 => assert_eq!(IsWindowVisible(hwnd), 0),
                2 => {
                    assert_eq!(IsWindowVisible(hwnd), 0);
                    pointer.down = true;
                    pointer.press = Some(pointer.at);
                }
                4 | 6 | 10 => {
                    assert!(FindWindowW(w!("STATIC"), w!("Rile cancel drop")).is_null());
                    assert_eq!(IsWindowVisible(hwnd), 0, "stale wheel at {tick}");
                    assert!(!completed.get());
                    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
                    pointer.down = true;
                    pointer.press = Some(pos2(245., 300.));
                }
                5 => {
                    // Releasing before Explorer sends a file is a quiet miss.
                    assert_ne!(IsWindowVisible(hwnd), 0);
                }
                13 => {
                    // Already moved away after releasing on JPG. The Shell
                    // hasn't delivered Drop yet and the target must stay alive.
                    pointer.at = pos2(4., 4.);
                }
                7..=9 | 11..=12 | 14 => {
                    assert_ne!(IsWindowVisible(hwnd), 0);
                    let mut r = RECT::default();
                    assert_ne!(GetWindowRect(hwnd, &mut r), 0);
                    let center = POINTL {
                        x: (r.left + r.right) / 2,
                        y: (r.top + r.bottom) / 2,
                    };
                    let top = POINTL {
                        x: center.x,
                        y: r.top + (r.bottom - r.top) * 14 / 100,
                    };
                    let pt = if matches!(tick, 8 | 12 | 14) {
                        top
                    } else {
                        center
                    };
                    pointer.at = pos2(pt.x as f32, pt.y as f32);
                    pointer.down = matches!(tick, 7 | 8 | 11);
                    let mut effect = DROPEFFECT_COPY;
                    let keys = MODIFIERKEYS_FLAGS(0);
                    if matches!(tick, 8 | 12) {
                        let guard = FindWindowW(w!("STATIC"), w!("Rile cancel drop"));
                        assert!(!guard.is_null() && IsWindowVisible(guard) != 0);
                        target.DragOver(keys, pt, &mut effect).unwrap();
                        assert_eq!(effect.0, DROPEFFECT_COPY.0);
                    } else {
                        let item: IShellItem =
                            SHCreateItemFromParsingName(&HSTRING::from(file.as_os_str()), None)
                                .unwrap();
                        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).unwrap();
                        if matches!(tick, 7 | 11) {
                            target.DragEnter(&data, keys, pt, &mut effect).unwrap();
                            assert_eq!(
                                effect.0, DROPEFFECT_NONE.0,
                                "center must never offer a copy"
                            );
                        } else {
                            target.Drop(&data, keys, pt, &mut effect).unwrap();
                            let expected = if tick == 9 {
                                DROPEFFECT_NONE
                            } else {
                                DROPEFFECT_COPY
                            };
                            assert_eq!(effect.0, expected.0);
                        }
                    }
                }
                _ if completed.get() => {
                    assert_eq!(IsWindowVisible(hwnd), 0, "finished job left a popup");
                    drop(sender.take());
                }
                _ => {}
            }
        }
        pointer
    })?;
    assert!(completed.get());
    assert_eq!(std::fs::read(&file)?, original);
    assert!(file.with_extension("jpg").is_file());
    assert_eq!(std::fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}

// Exercise a real MP3 conversion on a disposable Windows test runner. Use
// Shell data with simulated pointer samples, leaving the system mouse alone.
#[test]
fn hosted_mp3_progress_closes_on_publication() -> anyhow::Result<()> {
    let Some(ffmpeg) = std::env::var_os("RILE_TEST_FFMPEG") else {
        return Ok(());
    };
    assert_eq!(std::env::var("RUNNER_ENVIRONMENT")?, "github-hosted");
    let _exclusive = INPUT_TEST.lock().unwrap();
    check_mp3(&ffmpeg, false)?;
    check_mp3(&ffmpeg, true)
}

fn check_mp3(ffmpeg: &std::ffi::OsStr, cancel: bool) -> anyhow::Result<()> {
    use std::cell::Cell;
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
    use windows_core::HSTRING;

    let temp = tempfile::tempdir()?;
    let wav = temp.path().join("tone.wav");
    let mp3 = wav.with_extension("mp3");
    let mut engines = Engines::default();
    engines.0.insert("ffmpeg", ffmpeg.into());
    let mut synth = crate::external::command("ffmpeg", &engines)?;
    synth
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=180",
            "-ac",
            "2",
        ])
        .arg(&wav);
    crate::external::run(synth, &Settings::default())?;
    let source = crate::receipt::Receipt::record(&wav, &Settings::default())?;
    let (tx, rx) = mpsc::channel();
    let prefs = Profile {
        check_updates: false,
        ..Default::default()
    };
    assert!(tx.send((prefs, engines.clone())).is_ok());
    let mut sender = Some(tx);
    let window = Cell::new(null_mut());
    let finished = Cell::new(None::<Instant>);
    let notify = |notice| match notice {
        Notice::Item(out) => {
            if cancel {
                assert_eq!(out.state, "cancelled", "{out:?}");
                assert!(out.outputs.is_empty() && !mp3.exists());
            } else {
                assert!(!out.failed(), "{out:?}");
                assert!(mp3.is_file());
            }
            assert!(wav.is_file());
            // SAFETY: the tray owns this HWND for the duration of the callback.
            assert_eq!(
                unsafe { IsWindowVisible(window.get()) },
                0,
                "progress visible during history delivery"
            );
            assert!(finished.replace(Some(Instant::now())).is_none());
        }
        Notice::Problem(error) | Notice::AgentStopped(error) => panic!("{error}"),
        Notice::Open(_) | Notice::Need(_) => panic!("unexpected interaction"),
        _ => {}
    };
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut tick = 0;
    let mut samples = Vec::new();
    let mut clicked = None;
    let mut observer = None;
    agent(rx, mpsc::channel().1, notify, |hwnd, target, view| {
        assert!(Instant::now() < deadline, "MP3 drop timeout at step {tick}");
        window.set(hwnd);
        tick += 1;
        let mut pointer = quick::Pointer::default();
        // SAFETY: all drag calls are on the target's STA, using one temporary
        // WAV and the bounds of the actual registered layered window.
        unsafe {
            match tick {
                1 => {
                    pointer.down = true;
                    pointer.modifier = true;
                    pointer.at = pos2(350., 300.);
                    pointer.press = Some(pos2(245., 300.));
                }
                2 | 3 => {
                    let mut rect = RECT::default();
                    assert_ne!(GetWindowRect(hwnd, &mut rect), 0);
                    let point = POINTL {
                        x: (rect.left + rect.right) / 2,
                        y: rect.top + (rect.bottom - rect.top) * 14 / 100,
                    };
                    pointer.at = pos2(point.x as f32, point.y as f32);
                    let item: IShellItem =
                        SHCreateItemFromParsingName(&HSTRING::from(wav.as_os_str()), None).unwrap();
                    let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).unwrap();
                    let mut effect = DROPEFFECT_COPY;
                    let keys = MODIFIERKEYS_FLAGS(0);
                    if tick == 2 {
                        pointer.down = true;
                        target.DragEnter(&data, keys, point, &mut effect).unwrap();
                    } else {
                        let output = mp3.clone();
                        let handle = hwnd as isize;
                        if !cancel {
                            observer = Some(thread::spawn(move || {
                                while !output.is_file() {
                                    assert!(Instant::now() < deadline);
                                    thread::sleep(Duration::from_millis(2));
                                }
                                let published = Instant::now();
                                while IsWindowVisible(handle as HWND) != 0 {
                                    assert!(Instant::now() < deadline);
                                    thread::sleep(Duration::from_millis(2));
                                }
                                published.elapsed()
                            }));
                        }
                        target.Drop(&data, keys, point, &mut effect).unwrap();
                        assert_eq!(effect.0, DROPEFFECT_COPY.0);
                    }
                }
                _ => {
                    if let Some(end) = finished.get() {
                        assert_eq!(IsWindowVisible(hwnd), 0, "progress reappeared");
                        if end.elapsed() > Duration::from_millis(400) {
                            drop(sender.take());
                        }
                    } else if let Some(face) = view
                        && let Some(popup::Meter::Percent(n)) = face.progress
                    {
                        assert_ne!(IsWindowVisible(hwnd), 0);
                        assert_eq!(face.caption, format!("{n}%"));
                        assert!(face.can_cancel() && n < 100);
                        assert!(samples.last().is_none_or(|prior| *prior <= n));
                        if samples.last() != Some(&n) {
                            samples.push(n);
                        }
                        if clicked.is_none() && n > 0 {
                            let mut r = RECT::default();
                            assert_ne!(GetClientRect(hwnd, &mut r), 0);
                            let center = r.right / 2;
                            let y = r.bottom * 207 / 344;
                            let button = ((y << 16) | center) as isize;
                            let outside = ((center << 16) | center) as isize;
                            // On the successful pass press on the button and
                            // release outside it, which must leave the job running.
                            assert_ne!(PostMessageW(hwnd, WM_LBUTTONDOWN, 1, button), 0);
                            let release = if cancel { button } else { outside };
                            assert_ne!(PostMessageW(hwnd, WM_LBUTTONUP, 0, release), 0);
                            clicked = Some(Instant::now());
                        }
                    }
                }
            }
        }
        pointer
    })?;
    println!("MP3 popup percentages (cancel={cancel}): {samples:?}");
    let click = clicked.expect("no measurable MP3 progress");
    assert_eq!(
        source,
        crate::receipt::Receipt::record(&wav, &Settings::default())?
    );
    if cancel {
        let stop = finished.get().unwrap().duration_since(click);
        println!("Cancel click to worker exit and cleanup: {stop:?}");
        assert!(stop < Duration::from_secs(4));
        assert_eq!(std::fs::read_dir(temp.path())?.count(), 1);
        return Ok(());
    }
    assert!(samples.len() > 1 && finished.get().is_some());
    let delay = observer.unwrap().join().unwrap();
    println!("MP3 output observed to popup hidden: {delay:?}");
    assert!(delay < Duration::from_millis(500));
    let mut decode = crate::external::command("ffmpeg", &engines)?;
    decode
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(&mp3)
        .args(["-f", "null", "-"]);
    crate::external::run(decode, &Settings::default())
}
