//! Observe only the mouse events needed for one Ctrl-drag gesture. Windows can
//! deliver an entire first movement between two asynchronous button samples.
//! Never block the system mouse callback on rendering or an OLE call.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

#[derive(Clone, Copy)]
struct Down {
    origin: POINT,
    armed: bool,
    sent: bool,
}

thread_local! {
    static DEST: Cell<HWND> = const { Cell::new(null_mut()) };
    static DOWN: Cell<Option<Down>> = const { Cell::new(None) };
    static THRESHOLD: Cell<Vec2> = const { Cell::new(Vec2::ZERO) };
}

fn key(k: VIRTUAL_KEY) -> bool {
    // SAFETY: only the high bit of the current key state is used.
    unsafe { GetAsyncKeyState(k as i32) < 0 }
}

pub(super) fn ctrl() -> bool {
    key(VK_LCONTROL) || key(VK_RCONTROL) || key(VK_CONTROL)
}

unsafe extern "system" fn press(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: HC_ACTION supplies an MSLLHOOKSTRUCT valid only inside this
    // callback. Send one press, at most one threshold crossing and one up.
    unsafe {
        if code == HC_ACTION as i32 {
            let point = (*(lp as *const MSLLHOOKSTRUCT)).pt;
            let post = |message| {
                PostMessageW(DEST.get(), message, point.x as WPARAM, point.y as LPARAM);
            };
            match wp as u32 {
                WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                    let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
                    if (wp as u32 == WM_RBUTTONDOWN) == swapped {
                        let armed = ctrl();
                        DOWN.set(Some(Down {
                            origin: point,
                            armed,
                            sent: false,
                        }));
                        post(if armed { CTRL_PRESS } else { PRESS });
                    }
                }
                WM_MOUSEMOVE => {
                    if let Some(mut down) = DOWN.get()
                        && !down.sent
                    {
                        let limit = THRESHOLD.get();
                        let moved = point.x.abs_diff(down.origin.x) > limit.x as u32
                            || point.y.abs_diff(down.origin.y) > limit.y as u32;
                        if moved && (down.armed || ctrl()) {
                            down.sent = true;
                            DOWN.set(Some(down));
                            post(CTRL_MOVE);
                        }
                    }
                }
                WM_LBUTTONUP | WM_RBUTTONUP => {
                    let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
                    if (wp as u32 == WM_RBUTTONUP) == swapped && DOWN.take().is_some() {
                        post(RELEASE);
                    }
                }
                _ => {}
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

// Polling stays available if a desktop policy prevents installing the observer.
pub(super) struct Observer(u32);
impl Observer {
    pub(super) fn start(hwnd: HWND, threshold: Vec2) -> Option<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let window = hwnd as isize;
        thread::Builder::new()
            .name("filee-press".into())
            .spawn(move || {
                // SAFETY: The hook and its message queue belong to this thread.
                // Initialize the queue before publishing its id to the owner.
                unsafe {
                    let mut msg = MSG::default();
                    PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                    DEST.set(window as HWND);
                    THRESHOLD.set(threshold);
                    let hook =
                        SetWindowsHookExW(WH_MOUSE_LL, Some(press), GetModuleHandleW(null()), 0);
                    if hook.is_null() {
                        return;
                    }
                    if tx.send(GetCurrentThreadId()).is_ok() {
                        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                            DispatchMessageW(&msg);
                        }
                    }
                    UnhookWindowsHookEx(hook);
                }
            })
            .ok()?;
        rx.recv().ok().map(Self)
    }
}
impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: The owning thread created its queue before sending its id.
        unsafe {
            PostThreadMessageW(self.0, WM_QUIT, 0, 0);
        }
    }
}

pub(super) fn sample() -> quick::Pointer {
    // SAFETY: These queries read only the current desktop's pointer, button
    // and shortcut state. There is no global keyboard hook.
    unsafe {
        let mut p = POINT::default();
        if GetCursorPos(&mut p) == 0 {
            return quick::Pointer::default();
        }
        let primary = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
            VK_LBUTTON
        } else {
            VK_RBUTTON
        };
        let down = key(primary);
        quick::Pointer {
            at: pos2(p.x as f32, p.y as f32),
            down,
            modifier: ctrl(),
            tab: key(VK_TAB),
            escape: key(VK_ESCAPE),
            press: None,
        }
    }
}
