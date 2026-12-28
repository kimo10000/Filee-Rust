//! Keep only the primary press location for the current gesture. Windows can
//! deliver an entire first movement between two asynchronous button samples.
//! Never block the system mouse callback on rendering or an OLE call.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

thread_local! {
    static DEST: Cell<HWND> = const { Cell::new(null_mut()) };
}

unsafe extern "system" fn press(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: For HC_ACTION Windows supplies an MSLLHOOKSTRUCT which is
    // valid only in this callback. Copy the point, never the pointer.
    unsafe {
        if code == HC_ACTION as i32 && matches!(wp as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
            let primary = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
                WM_LBUTTONDOWN
            } else {
                WM_RBUTTONDOWN
            };
            if wp as u32 == primary {
                let at = (*(lp as *const MSLLHOOKSTRUCT)).pt;
                PostMessageW(DEST.get(), PRESS, at.x as WPARAM, at.y as LPARAM);
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

// Polling stays available if a desktop policy prevents installing the observer.
pub(super) struct Observer(u32);
impl Observer {
    pub(super) fn start(hwnd: HWND) -> Option<Self> {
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
        let key = |k: VIRTUAL_KEY| GetAsyncKeyState(k as i32) < 0;
        let primary = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
            VK_LBUTTON
        } else {
            VK_RBUTTON
        };
        let down = key(primary);
        quick::Pointer {
            at: pos2(p.x as f32, p.y as f32),
            down,
            modifier: key(VK_CONTROL),
            tab: down && key(VK_TAB),
            escape: down && key(VK_ESCAPE),
            press: None,
        }
    }
}
