//! End-to-end Windows check for a disposable, hosted Windows CI desktop.
//! This test never drives a developer's desktop. It confines a local test drag
//! to a temporary source window and the instance of the wheel under test.
use super::*;
use std::io::Write;
use windows::Win32::{
    Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK},
    System::{
        Ole::{DoDragDrop, IDropSource, IDropSource_Impl},
        SystemServices::MK_LBUTTON,
    },
    UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName},
};
use windows_core::{HRESULT, HSTRING};

#[windows::core::implement(IDropSource)]
struct Source {
    wheel: isize,
    start: Instant,
}
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: windows_core::BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() || self.start.elapsed() > Duration::from_secs(8) {
            return DRAGDROP_S_CANCEL;
        }
        if keys.0 & MK_LBUTTON.0 != 0 {
            return S_OK;
        }
        let mut at = POINT::default();
        // SAFETY: never drop the test file onto another application.
        unsafe {
            if GetCursorPos(&mut at) != 0 {
                let target = WindowFromPoint(at);
                let wheel = self.wheel as HWND;
                let guard = FindWindowW(w!("STATIC"), w!("Rile cancel drop"));
                if target == wheel
                    || (!guard.is_null()
                        && target == guard
                        && GetWindowThreadProcessId(guard, null_mut())
                            == GetWindowThreadProcessId(wheel, null_mut()))
                {
                    return DRAGDROP_S_DROP;
                }
            }
        }
        DRAGDROP_S_CANCEL
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

fn ctrl_mouse(press: bool) -> bool {
    let key = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_LCONTROL,
                dwFlags: if press { 0 } else { KEYEVENTF_KEYUP },
                ..Default::default()
            },
        },
    };
    let mouse = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: if press {
                    MOUSEEVENTF_LEFTDOWN
                } else {
                    MOUSEEVENTF_LEFTUP
                },
                ..Default::default()
            },
        },
    };
    let pair = if press { [key, mouse] } else { [mouse, key] };
    // SAFETY: two initialized INPUT values only on the disposable CI desktop.
    unsafe { SendInput(2, pair.as_ptr(), size_of::<INPUT>() as i32) == 2 }
}

struct Release;
impl Drop for Release {
    fn drop(&mut self) {
        ctrl_mouse(false);
    }
}

#[test]
fn hosted_windows_ctrl_drag_cancel_and_convert() -> anyhow::Result<()> {
    let env = |name| std::env::var(name).unwrap_or_default();
    if env("GITHUB_ACTIONS") != "true"
        || env("RUNNER_ENVIRONMENT") != "github-hosted"
        || env("RUNNER_OS") != "Windows"
    {
        return Ok(());
    }
    let _exclusive = INPUT_TEST.lock().unwrap();
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("test.png");
    image::RgbImage::new(20, 12).save(&file)?;
    let (send, rx) = mpsc::channel();
    let (events, notices) = mpsc::channel();
    let (startup, ready) = mpsc::channel();
    assert!(send.send((Profile::default(), Engines::default())).is_ok());
    let worker = thread::spawn(move || {
        let mut first = true;
        agent(
            rx,
            mpsc::channel().1,
            |notice| {
                let _ = events.send(notice);
            },
            |hwnd, _, _| {
                if first {
                    let _ = startup.send(hwnd as isize);
                    first = false;
                }
                mouse::sample()
            },
        )
    });
    let wheel = ready.recv_timeout(Duration::from_secs(10))?;
    let at = POINT { x: 290, y: 300 };
    // SAFETY: a temporary, blank and otherwise inert source. Windows service
    // sessions without an input desktop cannot exercise SendInput.
    unsafe {
        OleInitialize(None)?;
        let host = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("STATIC"),
            w!("Rile drag test"),
            WS_POPUP | WS_VISIBLE,
            120,
            90,
            560,
            440,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!host.is_null());
        let mut old = POINT::default();
        let interactive = GetCursorPos(&mut old) != 0
            && SetCursorPos(at.x, at.y) != 0
            && WindowFromPoint(at) == host;
        if interactive {
            let item: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(file.as_os_str()), None)?;
            let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
            assert_eq!(shell_paths(&data)?.len(), 1);
            for cancel in [true, false] {
                let source: IDropSource = Source {
                    wheel,
                    start: Instant::now(),
                }
                .into();
                let release = Release;
                assert!(ctrl_mouse(true));
                let driver = thread::spawn(move || {
                    let _release = release;
                    thread::sleep(Duration::from_millis(120));
                    SetCursorPos(at.x + 80, at.y);
                    for _ in 0..100 {
                        thread::sleep(Duration::from_millis(20));
                        let mut r = RECT::default();
                        if IsWindowVisible(wheel as HWND) != 0
                            && GetWindowRect(wheel as HWND, &mut r) != 0
                        {
                            let x = (r.left + r.right) / 2;
                            let y = r.top + (r.bottom - r.top) * 14 / 100;
                            SetCursorPos(x, (r.top + r.bottom) / 2 - 6);
                            thread::sleep(Duration::from_millis(180));
                            SetCursorPos(x, y);
                            thread::sleep(Duration::from_millis(250));
                            if cancel {
                                // A transparent corner must reject a drop even though
                                // it is not part of the painted wheel.
                                let corner = POINT {
                                    x: r.left + 6,
                                    y: r.top + 6,
                                };
                                SetCursorPos(corner.x, corner.y);
                                thread::sleep(Duration::from_millis(120));
                                let guard = FindWindowW(w!("STATIC"), w!("Rile cancel drop"));
                                return !guard.is_null() && WindowFromPoint(corner) == guard;
                            }
                            return true;
                        }
                    }
                    false
                });
                let mut effect = DROPEFFECT_NONE;
                let result = DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect);
                let opened = driver.join().unwrap();
                SetCursorPos(old.x, old.y);
                assert!(
                    opened,
                    "the real Ctrl + button path did not display the wheel"
                );
                if cancel {
                    assert!(result == DRAGDROP_S_CANCEL || result == DRAGDROP_S_DROP);
                    assert_eq!(effect.0, DROPEFFECT_NONE.0);
                    thread::sleep(Duration::from_millis(400));
                    assert_eq!(IsWindowVisible(wheel as HWND), 0);
                    assert!(FindWindowW(w!("STATIC"), w!("Rile cancel drop")).is_null());
                    assert_eq!(std::fs::read_dir(temp.path())?.count(), 1);
                    assert!(file.is_file());
                    SetCursorPos(at.x, at.y);
                } else {
                    assert_eq!(result, DRAGDROP_S_DROP);
                    assert_eq!(effect.0, DROPEFFECT_COPY.0);
                }
            }
            let mut converted = false;
            while let Ok(notice) = notices.recv_timeout(Duration::from_secs(5)) {
                match notice {
                    Notice::Item(item) => {
                        assert!(!item.failed());
                        converted = true;
                        break;
                    }
                    Notice::Problem(error) => panic!("{error}"),
                    _ => {}
                }
            }
            assert!(converted && file.is_file() && file.with_extension("jpg").is_file());
            writeln!(
                std::io::stdout(),
                "Hosted Windows Ctrl input, off-wheel cancellation and JPEG conversion passed"
            )?;
        } else {
            writeln!(
                std::io::stdout(),
                "No interactive input desktop on this runner"
            )?;
        }
        DestroyWindow(host);
        OleUninitialize();
    }
    drop(send);
    worker.join().unwrap()?;
    Ok(())
}
