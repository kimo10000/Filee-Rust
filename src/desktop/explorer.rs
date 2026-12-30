//! The classic Explorer verb passes one IDataObject per invocation. A
//! running tray receives it directly. Otherwise COM starts the registered
//! launcher, which collects the paths before starting the batch editor.
use super::gesture;
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc::{self, Sender},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{CLASS_E_NOAGGREGATION, E_POINTER, POINTL},
    System::{
        Com::{
            CLSCTX_LOCAL_SERVER, CoRegisterClassObject, CoRevokeClassObject, IClassFactory,
            IClassFactory_Impl, IDataObject, REGCLS, REGCLS_MULTIPLEUSE, REGCLS_SINGLEUSE,
        },
        Ole::{DROPEFFECT, IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize},
        SystemServices::MODIFIERKEYS_FLAGS,
    },
};
use windows_core::{BOOL, GUID, IUnknown, Interface, Ref, Result};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, PostThreadMessageW, QS_ALLINPUT, TranslateMessage, WM_NULL, WM_QUIT,
};

// Matches the per-user DropTarget and LocalServer32 in Rile.iss.
const CLASS: GUID = GUID::from_u128(0x5d72d13f_719d_44c0_b2a2_b27d0c2d570c);

#[derive(Clone)]
struct Delivery {
    paths: Sender<Vec<PathBuf>>,
    owner: u32,
}

impl Delivery {
    fn send(&self, paths: Vec<PathBuf>) {
        if self.paths.send(paths).is_ok() {
            // A COM callback can run on a different thread. The Rust
            // channel alone cannot wake a Windows message wait.
            // SAFETY: WM_NULL has no payload and the owning STA has a queue.
            unsafe {
                PostThreadMessageW(self.owner, WM_NULL, 0, 0);
            }
        }
    }
}

#[windows::core::implement(IClassFactory)]
struct Factory(Delivery);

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
struct Selection(Delivery);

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

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        gesture::accept(effect, true);
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.0.send(Vec::new());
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
        self.0.send(paths);
        Ok(())
    }
}

// Only the installed launcher may answer requests for this account.
// A portable build or a second copy must not claim the installed verb.
pub(super) fn owns_verb(exe: &Path) -> bool {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{HKEY_CURRENT_USER, RRF_NOEXPAND, RRF_RT_REG_SZ, RegGetValueW},
    };
    let key = windows_core::HSTRING::from(
        format!(r"Software\Classes\CLSID\{{{CLASS:?}}}\LocalServer32").as_str(),
    );
    let mut expected = OsString::from("\"");
    expected.push(dunce::simplified(exe));
    expected.push("\" --explorer");
    let mut data = vec![0u16; expected.len() + 1];
    let mut size = size_of_val(data.as_slice()) as u32;
    // SAFETY: Read the default string into a bounded UTF-16 buffer. The
    // registry command is compared as data and never executed here.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            null(),
            RRF_RT_REG_SZ | RRF_NOEXPAND,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    status == ERROR_SUCCESS
        && size >= 2
        && size.is_multiple_of(2)
        && OsString::from_wide(&data[..size as usize / 2 - 1]).eq_ignore_ascii_case(&expected)
}

pub(super) struct Server {
    cookie: u32,
    pub selections: mpsc::Receiver<Vec<PathBuf>>,
}

impl Server {
    pub fn for_tray() -> Option<Self> {
        if !owns_verb(&std::env::current_exe().ok()?) {
            return None;
        }
        Self::register(&CLASS, REGCLS_MULTIPLEUSE).ok()
    }

    fn register(class: &GUID, mode: REGCLS) -> Result<Self> {
        let (paths, selections) = mpsc::channel();
        // SAFETY: This is the thread that will pump the server's messages.
        let owner = unsafe { GetCurrentThreadId() };
        let factory: IClassFactory = Factory(Delivery { paths, owner }).into();
        // SAFETY: COM holds a reference until we revoke on the owning STA.
        let cookie = unsafe { CoRegisterClassObject(class, &factory, CLSCTX_LOCAL_SERVER, mode)? };
        Ok(Self { cookie, selections })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // SAFETY: The server is scoped to the thread's OLE lifetime.
        unsafe {
            let _ = CoRevokeClassObject(self.cookie);
        }
    }
}

fn receive(class: &GUID, ready: impl FnOnce()) -> Result<Vec<PathBuf>> {
    let deadline = Instant::now() + Duration::from_secs(30);
    // SAFETY: The caller owns an initialized STA. Pump its COM messages
    // until Drop returns or the shell abandons the request. No handles are
    // passed to the wait. Revoke the single-use class before exiting the STA.
    unsafe {
        let mut msg = MSG::default();
        // Create the queue before any callback can post a wake-up.
        PeekMessageW(&mut msg, null_mut(), 0, 0, 0);
        let server = Server::register(class, REGCLS_SINGLEUSE)?;
        ready();
        let files = loop {
            let posted = PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0;
            if let Ok(files) = server.selections.try_recv() {
                break files;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break vec![];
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
