//! The Windows tray and OLE drop target run on their own STA. Explorer can
//! perform a complete drag even when the main eframe viewport is hidden.
use super::*;
#[cfg(test)]
mod interaction;
mod mouse;
#[cfg(test)]
mod tests;
#[cfg(test)]
static INPUT_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
use quick::{
    Trigger,
    popup::{self, View},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    ptr::{null, null_mut},
    sync::{OnceLock, mpsc::Sender},
    time::Instant,
};
use windows::Win32::{
    Foundation::POINTL,
    System::{
        Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
        Ole::{
            CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
            OleInitialize, OleUninitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
        },
        SystemServices::MODIFIERKEYS_FLAGS,
    },
};
use windows_core::{Ref, Result as WinResult};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::*,
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    w,
};

const CLASS: *const u16 = w!("FileeRust.QuickDrop");
const TRAY: u32 = WM_APP + 17;
const REOPEN: u32 = WM_APP + 18;
const ACTION: u32 = WM_APP + 19;
const PRESS: u32 = WM_APP + 20;
const RECOVER: u32 = WM_APP + 21;
const CTRL_PRESS: u32 = WM_APP + 22;
const CTRL_MOVE: u32 = WM_APP + 23;
const RELEASE: u32 = WM_APP + 24;
static TASKBAR: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

fn window_title() -> Vec<u16> {
    concat!("Filee Rust ", env!("CARGO_PKG_VERSION"), "\0")
        .encode_utf16()
        .collect()
}
pub(super) fn prepare_dpi() {
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    // SAFETY: set the coordinate space before creating any window. An
    // existing process-level DPI policy is left in place by Windows.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub(super) fn reopen(show: bool) -> anyhow::Result<bool> {
    // SAFETY: class and title are terminated UTF-16 strings. No pointers
    // cross the process boundary in the reopen message.
    unsafe {
        let hwnd = FindWindowW(CLASS, null());
        if hwnd.is_null() {
            return Ok(false);
        }
        let same_version = FindWindowW(CLASS, window_title().as_ptr());
        if same_version.is_null() {
            anyhow::bail!(
                "Another version is still running. Choose Quit Filee from its tray menu or General, then start version {} again.",
                env!("CARGO_PKG_VERSION")
            );
        }
        anyhow::ensure!(
            !show || PostMessageW(same_version, REOPEN, 0, 0) != 0,
            "Cannot reopen the running copy. Quit it and start Filee normally, without administrator privileges."
        );
        Ok(true)
    }
}
enum Drag {
    Enter(Vec<PathBuf>),
    Leave,
    Drop(Vec<PathBuf>, POINTL),
}
#[windows::core::implement(IDropTarget)]
struct Target(Sender<Drag>);
fn file_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}
fn shell_paths(object: &IDataObject) -> WinResult<Vec<PathBuf>> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{IShellItemArray, SHCreateShellItemArrayFromDataObject, SIGDN_FILESYSPATH},
    };
    // SAFETY: Keep the shell objects in this STA. Each display name is a
    // COM allocation which we copy before freeing. Ignore virtual items.
    unsafe {
        let array: IShellItemArray = SHCreateShellItemArrayFromDataObject(object)?;
        let count = array.GetCount()?;
        if count > 50_000 {
            return Ok(Vec::new());
        }
        let mut paths = Vec::new();
        for index in 0..count {
            if let Ok(name) = array.GetItemAt(index)?.GetDisplayName(SIGDN_FILESYSPATH)
                && !name.is_null()
            {
                let path = PathBuf::from(OsString::from_wide(name.as_wide()));
                CoTaskMemFree(Some(name.0.cast()));
                if path.is_absolute() {
                    paths.push(path);
                }
            }
        }
        Ok(paths)
    }
}
fn files(data: &Ref<'_, IDataObject>) -> Vec<PathBuf> {
    let format = file_format();
    let mut paths = vec![];
    // SAFETY: OLE owns the incoming object. Request only CF_HDROP in an
    // HGLOBAL, copy its UTF-16 paths and release the medium exactly once.
    unsafe {
        if let Some(object) = data.as_ref()
            && let Ok(mut medium) = object.GetData(&format)
        {
            if medium.tymed == format.tymed {
                let h = medium.u.hGlobal.0;
                let count = DragQueryFileW(h, u32::MAX, null_mut(), 0);
                if count <= 50_000 {
                    for i in 0..count {
                        let len = DragQueryFileW(h, i, null_mut(), 0);
                        if len == 0 || len > 32767 {
                            paths.clear();
                            break;
                        }
                        let mut buf = vec![0; len as usize + 1];
                        if DragQueryFileW(h, i, buf.as_mut_ptr(), len + 1) != len {
                            paths.clear();
                            break;
                        }
                        paths.push(PathBuf::from(OsString::from_wide(&buf[..len as usize])));
                    }
                }
            }
            ReleaseStgMedium(&mut medium);
        }
        if paths.is_empty()
            && let Some(object) = data.as_ref()
        {
            paths = shell_paths(object).unwrap_or_default();
        }
    }
    paths
}
fn accept(out: *mut DROPEFFECT, ok: bool) {
    // SAFETY: supplied by OLE as an in/out parameter for this callback.
    if let Some(effect) = unsafe { out.as_mut() } {
        *effect = if ok && effect.0 & DROPEFFECT_COPY.0 != 0 {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        e: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let paths = files(&data);
        // Shell providers may defer CF_HDROP data until the drop.
        // SAFETY: the borrowed object and format are valid during DragEnter.
        let offered = !paths.is_empty()
            || data
                .as_ref()
                .is_some_and(|object| unsafe { object.QueryGetData(&file_format()).is_ok() });
        accept(e, offered);
        let _ = self.0.send(Drag::Enter(paths));
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> WinResult<()> {
        accept(e, true);
        Ok(())
    }
    fn DragLeave(&self) -> WinResult<()> {
        let _ = self.0.send(Drag::Leave);
        Ok(())
    }
    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        e: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let paths = files(&data);
        accept(e, !paths.is_empty());
        if !paths.is_empty() {
            let _ = self.0.send(Drag::Drop(paths, *pt));
        }
        Ok(())
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Windows invokes this procedure for our own window. Queue work
    // instead of calling into application state from nested COM callbacks.
    unsafe {
        match msg {
            // Explorer broadcasts this as a sent message as well as a
            // posted one. A sent message is invisible to PeekMessageW.
            id if id != 0 && TASKBAR.get() == Some(&id) => {
                PostMessageW(hwnd, RECOVER, 0, 0);
                0
            }
            TRAY if matches!(lp as u32, WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU) => {
                PostMessageW(
                    hwnd,
                    ACTION,
                    if lp as u32 == WM_LBUTTONUP { 5 } else { 2 },
                    0,
                );
                0
            }
            WM_MOUSEWHEEL => {
                PostMessageW(hwnd, ACTION, if (wp >> 16) as i16 > 0 { 3 } else { 4 }, 0);
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_CLOSE => {
                if IsWindowVisible(hwnd) == 0 {
                    PostMessageW(hwnd, ACTION, 6, 0);
                } else {
                    ShowWindow(hwnd, SW_HIDE);
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
fn tray(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut pixels = super::icon().rgba;
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2)
    }
    // SAFETY: CreateIcon copies the 64x64 mask and BGRA pixel buffers.
    let icon = unsafe {
        CreateIcon(
            null_mut(),
            64,
            64,
            1,
            32,
            [0u8; 512].as_ptr(),
            pixels.as_ptr(),
        )
    };
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: TRAY,
        // SAFETY: CopyIcon gives us a private handle to destroy at shutdown.
        hIcon: if icon.is_null() {
            unsafe { CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION)) }
        } else {
            icon
        },
        ..Default::default()
    };
    for (slot, v) in data
        .szTip
        .iter_mut()
        .zip("Filee Rust  ·  Ctrl + drag to convert".encode_utf16())
    {
        *slot = v;
    }
    data
}
fn register_icon(entry: &NOTIFYICONDATAW) -> bool {
    // SAFETY: Both calls use the same live window/icon pair. A duplicate
    // TaskbarCreated broadcast can mean our icon is already registered.
    unsafe {
        !entry.hIcon.is_null()
            && (Shell_NotifyIconW(NIM_ADD, entry) != 0 || Shell_NotifyIconW(NIM_MODIFY, entry) != 0)
    }
}
fn menu(hwnd: HWND, enabled: bool, available: bool) -> i32 {
    // SAFETY: the menu and all its items live until TrackPopupMenu returns.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        AppendMenuW(
            menu,
            if available { MF_STRING } else { MF_GRAYED },
            4,
            w!("Show drop wheel"),
        );
        AppendMenuW(
            menu,
            if !available {
                MF_GRAYED
            } else if enabled {
                MF_CHECKED
            } else {
                MF_STRING
            },
            2,
            w!("Ctrl + drag"),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, 1, w!("Open Home"));
        AppendMenuW(menu, MF_STRING, 3, w!("Quit Filee"));
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let action = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        action
    }
}
#[derive(Clone, Copy, Default)]
struct Bounds {
    at: POINT,
    size: i32,
}
impl Bounds {
    fn new(pt: POINT) -> Self {
        // SAFETY: monitor and DPI calls only populate the local outputs.
        unsafe {
            let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let (mut x, mut y) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let mut size = (popup::SIZE * x.clamp(96, 384) as f32 / 96.) as i32;
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let mut at = POINT {
                x: pt.x - size / 2,
                y: pt.y - size / 2,
            };
            if GetMonitorInfoW(monitor, &mut info) != 0 {
                let r = info.rcWork;
                size = size.min(r.right - r.left).min(r.bottom - r.top);
                at.x = (pt.x - size / 2).clamp(r.left, r.right - size);
                at.y = (pt.y - size / 2).clamp(r.top, r.bottom - size);
            }
            Self { at, size }
        }
    }
    fn position(&self, x: i32, y: i32) -> Pos2 {
        pos2((x - self.at.x) as f32, (y - self.at.y) as f32) * (popup::SIZE / self.size as f32)
    }
    fn show(&self, hwnd: HWND, mut pixels: Vec<u8>) -> std::io::Result<()> {
        let n = self.size;
        if n <= 0 || pixels.len() != n as usize * n as usize * 4 {
            return Err(std::io::Error::other("Invalid wheel dimensions"));
        }
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2)
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: n,
                biHeight: -n,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the top-down DIB is n*n*4 bytes. UpdateLayeredWindow copies
        // the premultiplied pixels. Restore the original object before release.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                let error = std::io::Error::last_os_error();
                DeleteDC(dc);
                return Err(error);
            }
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
            let old = SelectObject(dc, bitmap);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let shown = UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &self.at,
                &SIZE { cx: n, cy: n },
                dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            );
            let failure = (shown == 0).then(std::io::Error::last_os_error);
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            if let Some(error) = failure {
                return Err(error);
            }
            if SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) == 0
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Health {
    pub icon: bool,
    pub drop_error: Option<String>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Trace {
    pub ctrl: bool,
    pub observer: bool,
    pub last: &'static str,
}
pub(super) struct Tray {
    pub send: Sender<(Profile, Engines)>,
    pub health: Option<Health>,
    pub trace: Trace,
    pub manual: Sender<()>,
    stopped: Receiver<()>,
    home: Arc<OnceLock<isize>>,
}
impl Tray {
    pub fn shutdown(self) {
        drop(self.send);
        // Allow the STA to revoke the target and delete the tray icon, even
        // when quitting from the menu. Never wait forever for a busy shell.
        let _ = self.stopped.recv_timeout(Duration::from_millis(800));
    }

    pub fn attach(&self, cc: &eframe::CreationContext<'_>) {
        if let Ok(handle) = cc.window_handle()
            && let RawWindowHandle::Win32(win) = handle.as_raw()
        {
            let _ = self.home.set(win.hwnd.get());
        }
    }
    pub fn start(
        prefs: Profile,
        engines: Engines,
        events: Sender<Notice>,
        wake: Arc<OnceLock<Context>>,
    ) -> Option<Self> {
        let home = Arc::new(OnceLock::<isize>::new());
        let window = home.clone();
        let (send, rx) = mpsc::channel();
        let (manual, commands) = mpsc::channel();
        let (finished, stopped) = mpsc::channel();
        let _ = send.send((prefs, engines));
        let failed = events.clone();
        if let Err(error) = thread::Builder::new()
            .name("filee-tray".into())
            .spawn(move || {
                let notify = |event| {
                    let show = matches!(
                        &event,
                        Notice::Open(false) | Notice::Queue(_) | Notice::AgentStopped(_)
                    );
                    let quit = matches!(&event, Notice::Open(true));
                    if events.send(event).is_err() {
                        return;
                    }
                    if let Some(&hwnd) = window.get() {
                        // SAFETY: Home, if requested, owns this HWND on the
                        // main thread. Post work without waiting on its UI.
                        unsafe {
                            if show {
                                ShowWindowAsync(hwnd as HWND, SW_RESTORE);
                                SetForegroundWindow(hwnd as HWND);
                            } else if quit {
                                PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
                            }
                        }
                    }
                    if let Some(ctx) = wake.get() {
                        ctx.request_repaint();
                    }
                };
                if let Err(error) = agent(rx, commands, notify, |_| mouse::sample()) {
                    notify(Notice::AgentStopped(format!("{error:#}")));
                }
                let _ = finished.send(());
            })
        {
            let _ = failed.send(Notice::AgentStopped(error.to_string()));
            return None;
        }
        Some(Self {
            send,
            health: None,
            trace: Trace::default(),
            manual,
            stopped,
            home,
        })
    }
}
fn agent(
    rx: Receiver<(Profile, Engines)>,
    commands: Receiver<()>,
    notify: impl Fn(Notice),
    mut sample: impl FnMut(HWND) -> quick::Pointer,
) -> anyhow::Result<()> {
    let (mut prefs, mut engines) = rx.recv()?;
    let (drag_tx, drag_rx) = mpsc::channel();
    let fonts = popup::fonts();
    // SAFETY: this thread exclusively owns the OLE apartment, the native
    // popup and the tray icon. No Home window is required.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: CLASS,
            lpfnWndProc: Some(proc),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            anyhow::bail!(
                "Could not register the tray window. {}",
                std::io::Error::last_os_error()
            );
        }
        TASKBAR.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")));
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            CLASS,
            window_title().as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            anyhow::bail!(
                "Could not create the tray window. {}",
                std::io::Error::last_os_error()
            );
        }
        // The notification icon and the OLE drop target recover independently.
        let mut entry = tray(hwnd);
        let target: IDropTarget = Target(drag_tx).into();
        let handle = windows::Win32::Foundation::HWND(hwnd);
        let mut ole_ready = false;
        let mut health = Health {
            icon: false,
            drop_error: Some(String::new()),
        };
        let mut next_retry = Instant::now();
        let mut published = None;
        let mut observer = None;
        let mut watching = false;
        let threshold = vec2(
            GetSystemMetrics(SM_CXDRAG).max(1) as f32,
            GetSystemMetrics(SM_CYDRAG).max(1) as f32,
        );
        let mut trigger = Trigger::default();
        let mut bounds = Bounds::default();
        let mut previous = None;
        let mut incoming = vec![];
        let mut choices = vec![];
        let mut result_until = None;
        let mut result = View::default();
        let mut job: Option<Receiver<Update>> = None;
        let mut done = 0;
        let mut total = 0;
        let mut failed = false;
        let mut cancel = None::<Arc<std::sync::atomic::AtomicBool>>;
        let mut press = quick::Press::default();
        let mut preview_until = None;
        let mut trace = Trace::default();
        let mut last_trace = None;
        'pump: loop {
            let mut manual = commands.try_recv().is_ok();
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == RECOVER {
                    health.icon = false;
                    next_retry = Instant::now();
                } else if matches!(msg.message, PRESS | CTRL_PRESS | CTRL_MOVE | RELEASE) {
                    let position = pos2(msg.wParam as i32 as f32, msg.lParam as i32 as f32);
                    match msg.message {
                        RELEASE => press = quick::Press::default(),
                        CTRL_MOVE => press.moved(position, Instant::now()),
                        _ => {
                            let armed = msg.message == CTRL_PRESS;
                            press.begin(position, armed, Instant::now());
                            if armed {
                                trace.last = "Ctrl and the mouse button were detected.";
                            }
                        }
                    }
                } else if msg.message == REOPEN || msg.message == ACTION {
                    let action = match msg.wParam {
                        2 => menu(hwnd, prefs.gesture, health.drop_error.is_none()),
                        5 => 4, // left click requests the drop wheel, never Home
                        6 => 3, // close the tray host through the normal Quit path
                        3 | 4 => {
                            trigger.turn(choices.len(), if msg.wParam == 3 { -1 } else { 1 });
                            0
                        }
                        _ => 1,
                    };
                    if action == 4 {
                        manual = true;
                    } else if action == 2 {
                        prefs.gesture = !prefs.gesture;
                        notify(Notice::Gesture(prefs.gesture));
                    } else if action == 1 || action == 3 {
                        notify(Notice::Open(action == 3));
                    }
                } else {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            loop {
                match rx.try_recv() {
                    Ok((p, e)) => {
                        prefs = p;
                        engines = e;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => break 'pump,
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
            let now = Instant::now();
            if now >= next_retry && (!health.icon || health.drop_error.is_some()) {
                if !health.icon {
                    if entry.hIcon.is_null() {
                        entry = tray(hwnd);
                    }
                    health.icon = register_icon(&entry);
                }
                if health.drop_error.is_some() {
                    let init = if ole_ready {
                        Ok(())
                    } else {
                        OleInitialize(None)
                    };
                    ole_ready = init.is_ok();
                    health.drop_error = init
                        .and_then(|()| RegisterDragDrop(handle, &target))
                        .err()
                        .map(|e| e.to_string());
                }
                if published.as_ref() != Some(&health) {
                    notify(Notice::Tray(health.clone()));
                    published = Some(health.clone());
                }
                next_retry = now + Duration::from_secs(2);
            }
            let enabled = prefs.gesture && health.drop_error.is_none();
            if enabled != watching {
                observer = if enabled {
                    mouse::Observer::start(hwnd, threshold)
                } else {
                    None
                };
                watching = enabled;
                press = quick::Press::default();
                if !enabled {
                    trigger = Trigger::default();
                    preview_until = None;
                }
            }
            if manual && health.drop_error.is_none() && job.is_none() {
                preview_until = Some(now + Duration::from_secs(20));
            }
            let mut input = if enabled || preview_until.is_some() {
                sample(hwnd)
            } else {
                quick::Pointer::default()
            };
            trace.observer = observer.is_some();
            trace.ctrl = input.modifier;
            if enabled && preview_until.is_none() {
                press.merge(&mut input, now);
            }
            let cursor = POINT {
                x: input.at.x as i32,
                y: input.at.y as i32,
            };
            let was = trigger.center;
            let mut fresh = input.press.is_some();
            if let Some(until) = preview_until {
                if input.escape || now >= until {
                    preview_until = None;
                    trigger.cancel();
                } else if manual {
                    trigger.show_at(input.at);
                    fresh = true;
                } else if trigger.flip(input.tab) {
                    trigger.turn(choices.len(), 1);
                }
            } else if enabled && job.is_none() && trigger.observe(input, threshold, now) {
                trigger.turn(choices.len(), 1);
            }
            if trigger.center.is_some() && (was != trigger.center || fresh) {
                trace.last = if manual {
                    "Drop wheel open. Drag a local file onto it."
                } else {
                    "Ctrl-drag detected. Waiting for Explorer to send files."
                };
                previous = None;
                incoming.clear();
                choices.clear();
                result_until = None;
                bounds = Bounds::new(cursor);
            }
            for event in drag_rx.try_iter() {
                if trigger.center.is_none() || job.is_some() {
                    continue;
                }
                match event {
                    Drag::Enter(paths) => {
                        trace.last = if paths.is_empty() {
                            "Drag received. Waiting for a local file path."
                        } else {
                            "Explorer supplied the files. Release over a format."
                        };
                        if incoming != paths {
                            trigger.page = 0;
                        }
                        choices = quick::choices(&paths, &engines, &prefs);
                        incoming = paths;
                    }
                    Drag::Leave => {
                        trace.last = "The pointer left the wheel before the drop.";
                    }
                    Drag::Drop(paths, pt) => {
                        preview_until = None;
                        trace.last = "File drop received.";
                        let opts = quick::choices(&paths, &engines, &prefs);
                        let hit =
                            popup::target(bounds.position(pt.x, pt.y), side(&opts, trigger.page));
                        trigger.cancel();
                        if let Some(target) = hit {
                            let s = prefs.quick(target);
                            total = if catalog::PACK.contains(&target) {
                                1
                            } else {
                                paths.len()
                            };
                            cancel = Some(s.cancel.clone());
                            done = 0;
                            failed = false;
                            result = View {
                                dark: prefs.dark,
                                hint: target.to_uppercase(),
                                ..Default::default()
                            };
                            job = Some(quick::worker(paths, s, engines.clone()));
                        } else {
                            notify(Notice::Queue(paths));
                        }
                    }
                }
            }
            if was.is_some() && trigger.center.is_none() && job.is_none() {
                if input.escape {
                    trace.last = "Wheel closed with Esc.";
                } else if incoming.is_empty() {
                    trace.last =
                        "No local file reached the wheel. Use an extracted file in Explorer.";
                }
            }
            if let Some(r) = &job {
                loop {
                    match r.try_recv() {
                        Ok(Update::Item(o)) => {
                            done += 1;
                            failed |= o.failed();
                            notify(Notice::Item(o))
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        other => {
                            failed |= !matches!(other, Ok(Update::Done(Ok(()))));
                            if let Ok(Update::Done(Err(e))) = other {
                                notify(Notice::Problem(e))
                            }
                            result.caption = if failed { "Error" } else { "Done" }.into();
                            result.progress = Some(100);
                            if failed {
                                result.hint = "See history".into();
                            }
                            result_until = Some(now + Duration::from_millis(1250));
                            job = None;
                            cancel = None;
                            break;
                        }
                    }
                }
                if job.is_some() {
                    result.caption = format!("{done} / {total}");
                    result.progress = Some((100 * done / total.max(1)) as u32);
                }
            }
            let view = if trigger.center.is_some() {
                let visible = side(&choices, trigger.page);
                let hot = popup::target(bounds.position(cursor.x, cursor.y), visible);
                Some(View {
                    dark: prefs.dark,
                    options: visible.to_vec(),
                    hot,
                    caption: hot.map(|t| t.to_uppercase()).unwrap_or_else(|| {
                        match incoming.len() {
                            0 => "Drop files".into(),
                            1 => format!(
                                "1 {}",
                                detect(&incoming[0])
                                    .to_uppercase()
                                    .chars()
                                    .take(9)
                                    .collect::<String>()
                            ),
                            n => format!("{n} files"),
                        }
                    }),
                    hint: if choices.len() > 8 {
                        format!("Tab   {} / {}", trigger.page + 1, choices.len().div_ceil(8))
                    } else {
                        "Esc to close".into()
                    },
                    progress: None,
                })
            } else if job.is_some() || result_until.is_some_and(|until| now < until) {
                Some(result.clone())
            } else {
                None
            };
            if view != previous {
                if let Some(v) = &view {
                    let drawn = popup::render(v, bounds.size as u32, &fonts)
                        .ok_or_else(|| std::io::Error::other("Could not render the wheel"))
                        .and_then(|p| bounds.show(hwnd, p.take()));
                    if let Err(error) = drawn {
                        trace.last = "Windows could not display the wheel.";
                        preview_until = None;
                        trigger.cancel();
                        ShowWindow(hwnd, SW_HIDE);
                        notify(Notice::Problem(format!(
                            "Cannot display the Ctrl-drag wheel. {error}"
                        )));
                    }
                } else {
                    ShowWindow(hwnd, SW_HIDE);
                }
                previous = view;
            }
            if last_trace != Some(trace) {
                notify(Notice::Input(trace));
                last_trace = Some(trace);
            }
            MsgWaitForMultipleObjectsEx(
                0,
                null(),
                if input.down || input.modifier {
                    8
                } else if previous.is_some() {
                    16
                } else if enabled {
                    40
                } else {
                    150
                },
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
        if let Some(flag) = cancel {
            flag.store(true, Ordering::Relaxed);
        }
        drop(observer);
        if health.icon {
            Shell_NotifyIconW(NIM_DELETE, &entry);
        }
        if !entry.hIcon.is_null() {
            DestroyIcon(entry.hIcon);
        }
        if health.drop_error.is_none() {
            let _ = RevokeDragDrop(handle);
        }
        drop(target);
        DestroyWindow(hwnd);
        if ole_ready {
            OleUninitialize();
        }
    }
    Ok(())
}

/// Use Windows Shell's actual IDataObject and call the COM vtable. This
/// exercises CF_HDROP, non-ASCII filenames and physical screen coordinates
/// without taking control of the test machine's mouse.
#[cfg(test)]
#[test]
fn shell_drop_keeps_source_and_screen_position() -> anyhow::Result<()> {
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
    use windows_core::HSTRING;
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("sample résumé 01.png");
    image::RgbImage::new(20, 12).save(&file)?;
    let wide = HSTRING::from(file.as_os_str());
    let (tx, rx) = mpsc::channel();
    // SAFETY: all COM interfaces remain in this one STA and are dropped
    // before OleUninitialize. The sample is a local temporary file.
    unsafe {
        OleInitialize(None)?;
        {
            let item: IShellItem = SHCreateItemFromParsingName(&wide, None)?;
            let object: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
            let target: IDropTarget = Target(tx).into();
            let mut effect = DROPEFFECT_COPY;
            let position = POINTL { x: -245, y: 301 };
            let keys = MODIFIERKEYS_FLAGS(0);
            target.DragEnter(&object, keys, position, &mut effect)?;
            assert_eq!(effect.0, DROPEFFECT_COPY.0);
            target.DragOver(keys, position, &mut effect)?;
            target.Drop(&object, keys, position, &mut effect)?;
            assert_eq!(effect.0, DROPEFFECT_COPY.0);
        }
        OleUninitialize();
    }
    let Drag::Enter(hover) = rx.try_recv()? else {
        anyhow::bail!("Missing drag enter")
    };
    let Drag::Drop(files, point) = rx.try_recv()? else {
        anyhow::bail!("Missing drop")
    };
    assert_eq!(hover, files);
    assert_eq!(files.len(), 1);
    assert_eq!(dunce::canonicalize(&files[0])?, dunce::canonicalize(&file)?);
    assert_eq!((point.x, point.y), (-245, 301));
    let settings = Profile::default().quick("webp");
    let updates = quick::worker(files, settings, Engines::default());
    assert!(
        matches!(updates.recv_timeout(Duration::from_secs(20))?,Update::Item(o) if !o.failed())
    );
    assert!(matches!(
        updates.recv_timeout(Duration::from_secs(20))?,
        Update::Done(Ok(()))
    ));
    assert!(file.exists() && file.with_extension("webp").exists());
    Ok(())
}

impl Desktop {
    pub(super) fn tray_health(&self) -> Option<&Health> {
        self.tray.as_ref()?.health.as_ref()
    }
    pub(super) fn handle_close(&mut self, ctx: &Context) {
        if self.quit
            || !(self.tray_launch || self.prefs.tray)
            || !ctx.input(|i| i.viewport().close_requested())
        {
            return;
        }
        if let Some(tray) = &self.tray {
            match &tray.health {
                Some(h) if h.icon => {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                }
                None if !self.pending_hide => {
                    // A close during startup must wait for an actual shell acknowledgement.
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    self.pending_hide = true;
                }
                _ => {} // Never leave an invisible process without a working icon.
            }
        }
    }

    pub(super) fn windows_controls(&mut self, ui: &Ui, t: Palette, right: f32, y: f32) {
        let ready = self.can_gesture();
        let enabled = self.prefs.gesture;
        let ctrl = self.tray.as_ref().is_some_and(|tray| tray.trace.ctrl);
        let title = match (ready, enabled) {
            (true, true) if ctrl => "Ctrl detected",
            (true, true) => "Ctrl + drag on",
            (true, false) => "Ctrl + drag off",
            _ => "Ctrl + drag status",
        };
        if ready
            && button(
                ui,
                "open-wheel",
                box_at(right - 419., y - 17., 127., 34.),
                "Show wheel",
                "donut",
                t.field,
                t.fg,
            )
            .on_hover_text("Open the drop wheel for 20 seconds. Drag a file onto it without Ctrl.")
            .clicked()
            && let Some(tray) = &self.tray
        {
            let _ = tray.manual.send(());
        }
        if button(
            ui,
            "quick-ctrl",
            box_at(right - 282., y - 17., 152., 34.),
            title,
            "",
            if enabled && ready {
                blend(t.panel, t.accent, 0.13)
            } else {
                t.field
            },
            if enabled && ready { t.accent } else { t.fg },
        )
        .on_hover_text(if ready {
            "Toggle Ctrl + drag in Explorer and on the desktop"
        } else {
            "See Windows status in General"
        })
        .clicked()
        {
            if ready {
                self.prefs.gesture = !enabled;
                self.save_profile();
            } else {
                self.modal = Some(Dialog::General);
            }
        }
        let icon = self.tray_health().is_some_and(|s| s.icon);
        if button(
            ui,
            "quick-tray",
            box_at(right - 120., y - 17., 120., 34.),
            if icon { "Hide to tray" } else { "Tray status" },
            "",
            t.field,
            t.fg,
        )
        .on_hover_text(if icon {
            "Keep Filee running in the Windows notification area"
        } else {
            "See Windows status in General"
        })
        .clicked()
        {
            if icon {
                ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
            } else {
                self.modal = Some(Dialog::General);
            }
        }
    }

    pub(super) fn windows_status(&self, ui: &mut Ui) {
        if let Some(health) = self.tray_health() {
            ui.small(if health.icon {
                "Tray icon registered. Check the hidden icons arrow beside the Windows clock."
            } else {
                "Waiting for the Windows tray. Filee retries every two seconds. Closing now exits."
            });
            if let Some(error) = &health.drop_error {
                ui.small(format!(
                    "Explorer drop target unavailable. Retrying. {error}"
                ));
            } else if let Some(tray) = &self.tray {
                let trace = tray.trace;
                if self.prefs.gesture {
                    let mode = if trace.observer {
                        "Mouse monitor active"
                    } else {
                        "Using pointer polling"
                    };
                    let state = if trace.ctrl {
                        "Ctrl detected"
                    } else {
                        "Hold either Ctrl key to test"
                    };
                    ui.small(format!("{mode}  ·  {state}"));
                }
                if !trace.last.is_empty() {
                    ui.small(trace.last);
                }
                // SAFETY: IsUserAnAdmin checks membership of the effective token.
                if unsafe { IsUserAnAdmin() } != 0 {
                    ui.colored_label(RED, "Filee is running as administrator. Quit it and open normally so Explorer can drop files.");
                }
            }
        } else if self.tray.is_some() {
            ui.small("Connecting to Windows…");
        } else {
            ui.small("Windows tray and Ctrl + drag are unavailable. Restart Filee.");
        }
    }
}
