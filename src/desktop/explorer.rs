//! The classic Explorer verb passes one IDataObject per invocation. Keep
//! the local server on this STA only until we own a copy of the paths.
use super::gesture;
use std::{
    ffi::c_void,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::mpsc::{self, Sender},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{CLASS_E_NOAGGREGATION, E_POINTER, POINTL},
    System::{
        Com::{
            CLSCTX_LOCAL_SERVER, CoRegisterClassObject, CoRevokeClassObject, IClassFactory,
            IClassFactory_Impl, IDataObject, REGCLS_SINGLEUSE,
        },
        Ole::{DROPEFFECT, IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize},
        SystemServices::MODIFIERKEYS_FLAGS,
    },
};
use windows_core::{BOOL, GUID, IUnknown, Interface, Ref, Result};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, TranslateMessage, WM_QUIT,
};

// Matches the per-user DropTarget and LocalServer32 in Rile.iss.
const CLASS: GUID = GUID::from_u128(0x5d72d13f_719d_44c0_b2a2_b27d0c2d570c);

#[windows::core::implement(IClassFactory)]
struct Factory(Sender<Vec<PathBuf>>);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: COM supplies a writable interface slot and a valid IID.
        // QueryInterface transfers one owning reference on success.
        unsafe {
            *out = null_mut();
            if outer.as_ref().is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let target: IDropTarget = Selection(self.0.clone()).into();
            target.query(iid, out).ok()
        }
    }

    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

#[windows::core::implement(IDropTarget)]
struct Selection(Sender<Vec<PathBuf>>);

impl IDropTarget_Impl for Selection_Impl {
    fn DragEnter(
        &self,
        _: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        gesture::accept(effect, true);
        Ok(())
    }

    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        gesture::accept(effect, true);
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        let _ = self.0.send(Vec::new());
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let mut paths = gesture::files(&data);
        paths.retain(|p| p.is_absolute() && p.is_file());
        if !gesture::accept(effect, !paths.is_empty()) {
            paths.clear();
        }
        let _ = self.0.send(paths);
        Ok(())
    }
}

fn receive(class: &GUID, ready: impl FnOnce()) -> Result<Vec<PathBuf>> {
    let (send, rx) = mpsc::channel();
    let factory: IClassFactory = Factory(send).into();
    let deadline = Instant::now() + Duration::from_secs(30);
    // SAFETY: The caller owns an initialized STA. Pump its COM messages
    // until Drop returns or the shell abandons the request. No handles are
    // passed to the wait. Revoke the single-use class before exiting the STA.
    unsafe {
        let cookie = CoRegisterClassObject(class, &factory, CLSCTX_LOCAL_SERVER, REGCLS_SINGLEUSE)?;
        ready();
        let mut msg = MSG::default();
        let files = loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break vec![];
            }
            let posted = PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0;
            if let Ok(files) = rx.try_recv() {
                break files;
            }
            if posted {
                if msg.message == WM_QUIT {
                    break vec![];
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else {
                MsgWaitForMultipleObjectsEx(
                    0,
                    null(),
                    remaining.as_millis() as u32,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
            }
        };
        CoRevokeClassObject(cookie)?;
        Ok(files)
    }
}

pub fn explorer_files() -> anyhow::Result<Vec<PathBuf>> {
    gesture::prepare_dpi();
    // SAFETY: All COM objects are dropped before the matching uninitialize.
    unsafe {
        OleInitialize(None)?;
        let files = receive(&CLASS, || {});
        OleUninitialize();
        Ok(files?)
    }
}

#[cfg(test)]
mod tests;
