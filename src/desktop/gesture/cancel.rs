//! Keep a file drag that entered Rile from falling through the unpainted
//! parts of the wheel to Explorer. No keyboard interception or file cleanup.
use super::*;
use std::io::{Error, Result};

#[windows::core::implement(IDropTarget)]
struct Reject;
impl IDropTarget_Impl for Reject_Impl {
    fn DragEnter(
        &self,
        _: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        accept(effect, false);
        Ok(())
    }
    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        accept(effect, false);
        Ok(())
    }
    fn DragLeave(&self) -> WinResult<()> {
        Ok(())
    }
    fn Drop(
        &self,
        _: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        accept(effect, false);
        Ok(())
    }
}

pub(super) struct CancelArea {
    hwnd: HWND,
    until: Option<Instant>,
}

impl CancelArea {
    pub fn behind(wheel: HWND) -> Result<Self> {
        // SAFETY: created and destroyed on the wheel's OLE apartment. This
        // non-activating window has no parent, input hooks or file access.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Rile cancel drop"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if hwnd.is_null() {
                return Err(Error::last_os_error());
            }
            let reject: IDropTarget = Reject.into();
            if let Err(error) = RegisterDragDrop(windows::Win32::Foundation::HWND(hwnd), &reject) {
                DestroyWindow(hwnd);
                return Err(Error::other(error));
            }
            let area = Self { hwnd, until: None };
            // Fully transparent pixels pass OLE hit tests to the window below.
            // Use the lowest nonzero alpha across all monitors, below the wheel.
            if SetLayeredWindowAttributes(hwnd, 0, 1, LWA_ALPHA) == 0
                || SetWindowPos(
                    hwnd,
                    wheel,
                    GetSystemMetrics(SM_XVIRTUALSCREEN),
                    GetSystemMetrics(SM_YVIRTUALSCREEN),
                    GetSystemMetrics(SM_CXVIRTUALSCREEN),
                    GetSystemMetrics(SM_CYVIRTUALSCREEN),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ) == 0
            {
                return Err(Error::last_os_error());
            }
            Ok(area)
        }
    }

    // The observer sees mouse-up before Explorer resolves the final window.
    // Leave a rejecting target through that handoff, never through a new press.
    pub fn finished(&mut self, now: Instant) -> bool {
        now >= *self.until.get_or_insert(now + Duration::from_millis(150))
    }
}
impl Drop for CancelArea {
    fn drop(&mut self) {
        // SAFETY: the STA revokes its own registration before OleUninitialize.
        unsafe {
            let _ = RevokeDragDrop(windows::Win32::Foundation::HWND(self.hwnd));
            DestroyWindow(self.hwnd);
        }
    }
}
