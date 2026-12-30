//! The Windows tray and OLE drop target run on their own STA. Explorer can
//! perform a complete drag even when the main eframe viewport is hidden.
use super::*;
mod cancel;
#[cfg(test)]
mod interaction;
mod layer;
mod mouse;
mod progress;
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
    sync::{Mutex, OnceLock, mpsc::Sender},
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

const CLASS: *const u16 = w!("Rile.QuickDrop");
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
const TRAY: u32 = WM_APP + 17;
const REOPEN: u32 = WM_APP + 18;
const ACTION: u32 = WM_APP + 19;
const PRESS: u32 = WM_APP + 20;
const RECOVER: u32 = WM_APP + 21;
const CTRL_PRESS: u32 = WM_APP + 22;
const CTRL_MOVE: u32 = WM_APP + 23;
const RELEASE: u32 = WM_APP + 24;
const BUTTON: u32 = WM_APP + 25;
static TASKBAR: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

fn window_title() -> Vec<u16> {
    concat!("Rile ", env!("CARGO_PKG_VERSION"), "\0")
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
            // A pre-rename tray process would compete for the same Ctrl drags.
            anyhow::ensure!(
                FindWindowW(w!("FileeRust.QuickDrop"), null()).is_null(),
                "An older version is running. Quit it from its tray menu before starting Rile."
            );
            return Ok(false);
        }
        let same_version = FindWindowW(CLASS, window_title().as_ptr());
        if same_version.is_null() {
            anyhow::bail!(
                "Another version is still running. Choose Quit Rile from its tray menu or Settings, then start version {} again.",
                env!("CARGO_PKG_VERSION")
            );
        }
        anyhow::ensure!(
            !show || PostMessageW(same_version, REOPEN, 0, 0) != 0,
            "Cannot reopen the running copy. Quit it and start Rile normally, without administrator privileges."
        );
        Ok(true)
    }
}
enum Drag {
    Enter(Vec<PathBuf>),
    Unsupported,
    Leave,
    Cancel,
    Drop(Vec<PathBuf>, &'static str),
}

// OLE callbacks can run before the next pointer sample. Only the formats
// actually shown at the time of release can start a conversion.
#[derive(Default)]
struct Face {
    bounds: Bounds,
    formats: Vec<&'static str>,
}
#[derive(Clone, Default)]
struct DropZone(Arc<Mutex<Face>>);
impl DropZone {
    fn set(&self, bounds: Bounds, formats: &[&'static str]) {
        let mut face = self.0.lock().unwrap_or_else(|e| e.into_inner());
        face.bounds = bounds;
        face.formats.clear();
        face.formats.extend_from_slice(formats);
    }
    fn pick(&self, pt: &POINTL) -> Option<&'static str> {
        let face = self.0.lock().ok()?;
        if face.formats.is_empty() {
            return None;
        }
        popup::target(face.bounds.position(pt.x, pt.y), &face.formats)
    }
}

#[windows::core::implement(IDropTarget)]
struct Target(Sender<Drag>, DropZone);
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
pub(super) fn files(data: &Ref<'_, IDataObject>) -> Vec<PathBuf> {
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
pub(super) fn accept(out: *mut DROPEFFECT, ok: bool) -> bool {
    // SAFETY: supplied by OLE as an in/out parameter for this callback.
    if let Some(effect) = unsafe { out.as_mut() } {
        *effect = if ok && effect.0 & DROPEFFECT_COPY.0 != 0 {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
        return *effect == DROPEFFECT_COPY;
    }
    false
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        e: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let paths = files(&data);
        // Shell providers may defer CF_HDROP data until the drop.
        // SAFETY: the borrowed object and format are valid during DragEnter.
        let offered = !paths.is_empty()
            || data
                .as_ref()
                .is_some_and(|object| unsafe { object.QueryGetData(&file_format()).is_ok() });
        // Never advertise a copy while over Cancel, even on first entry.
        accept(e, offered && self.1.pick(pt).is_some());
        let _ = self.0.send(if offered {
            Drag::Enter(paths)
        } else {
            Drag::Unsupported
        });
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> WinResult<()> {
        accept(e, self.1.pick(pt).is_some());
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
        let event = if let Some(format) = self.1.pick(pt) {
            let paths = files(&data);
            if accept(e, !paths.is_empty()) {
                Drag::Drop(paths, format)
            } else {
                Drag::Cancel
            }
        } else {
            accept(e, false);
            Drag::Cancel
        };
        let _ = self.0.send(event);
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
            TRAY if lp as u32 == NIN_BALLOONUSERCLICK => {
                PostMessageW(hwnd, ACTION, 7, 0);
                0
            }
            TRAY if matches!(
                lp as u32,
                WM_LBUTTONUP | NIN_SELECT | NIN_KEYSELECT | WM_RBUTTONUP | WM_CONTEXTMENU
            ) =>
            {
                PostMessageW(
                    hwnd,
                    ACTION,
                    if matches!(lp as u32, WM_RBUTTONUP | WM_CONTEXTMENU) {
                        2
                    } else {
                        1
                    },
                    0,
                );
                0
            }
            WM_MOUSEWHEEL => {
                PostMessageW(hwnd, ACTION, if (wp >> 16) as i16 > 0 { 3 } else { 4 }, 0);
                0
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE => {
                PostMessageW(hwnd, BUTTON, msg as usize, lp);
                DefWindowProcW(hwnd, msg, wp, lp)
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
    let mut pixels = super::logo_pixels().data().to_vec();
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
        .zip("Rile  ·  Click to open Home  ·  Ctrl + drag to convert".encode_utf16())
    {
        *slot = v;
    }
    data
}
fn announce_update(hwnd: HWND, version: &str) {
    let mut info = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    let title = format!("Rile {version} is available");
    let body = "Click to review the update. Your conversion tools stay installed.";
    for (slot, c) in info.szInfoTitle.iter_mut().zip(title.encode_utf16()) {
        *slot = c;
    }
    for (slot, c) in info.szInfo.iter_mut().zip(body.encode_utf16()) {
        *slot = c;
    }
    // SAFETY: Send a notification to our existing tray entry with fixed-size buffers.
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &info);
    }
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
        AppendMenuW(menu, MF_STRING, 1, w!("Open Home"));
        SetMenuDefaultItem(menu, 1, 0);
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
        AppendMenuW(menu, MF_STRING, 5, w!("Settings"));
        AppendMenuW(menu, MF_STRING, 3, w!("Quit Rile"));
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
            .name("rile-tray".into())
            .spawn(move || {
                let notify = |event| {
                    let show = matches!(
                        &event,
                        Notice::Open(false)
                            | Notice::Explorer(_)
                            | Notice::Settings
                            | Notice::ShowUpdate
                            | Notice::Need(_)
                            | Notice::Frames(_)
                            | Notice::AgentStopped(_)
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
                if let Err(error) = agent(rx, commands, notify, |_, _, _| mouse::sample()) {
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
    mut sample: impl FnMut(HWND, &IDropTarget, Option<&View>) -> quick::Pointer,
) -> anyhow::Result<()> {
    let (mut prefs, mut engines) = rx.recv()?;
    let (drag_tx, drag_rx) = mpsc::channel();
    let zone = DropZone::default();
    let mut overlay = layer::Overlay::new(zone.clone());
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
        let mut notifier = updates::Notifier::default();
        let target: IDropTarget = Target(drag_tx, zone.clone()).into();
        let handle = windows::Win32::Foundation::HWND(hwnd);
        let mut ole_ready = false;
        let mut explorer: Option<explorer::Server> = None;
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
        let mut incoming = vec![];
        let mut choices = vec![];
        let mut error_until = None;
        let mut job: Option<progress::Job> = None;
        let mut press = quick::Press::default();
        let mut released_at = None;
        let mut preview_until = None;
        let mut cancel_area = None;
        let mut trace = Trace::default();
        let mut last_trace = None;
        'pump: loop {
            let mut manual = commands.try_recv().is_ok();
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == BUTTON && msg.hwnd == hwnd {
                    if overlay.button(hwnd, msg.wParam as u32, msg.lParam)
                        && let Some(active) = &job
                    {
                        active.cancel();
                    }
                } else if msg.message == RECOVER {
                    health.icon = false;
                    next_retry = Instant::now();
                } else if matches!(msg.message, PRESS | CTRL_PRESS | CTRL_MOVE | RELEASE) {
                    let position = pos2(msg.wParam as i32 as f32, msg.lParam as i32 as f32);
                    match msg.message {
                        RELEASE => {
                            press = quick::Press::default();
                            released_at = Some(position);
                        }
                        CTRL_MOVE => press.moved(position, Instant::now()),
                        _ => {
                            released_at = None;
                            let armed = msg.message == CTRL_PRESS;
                            press.begin(position, armed, Instant::now());
                            if armed {
                                trace.last = "Ctrl and the mouse button were detected.";
                            }
                        }
                    }
                } else if msg.message == REOPEN || msg.message == ACTION {
                    let action = match msg.wParam {
                        2 => {
                            // TrackPopupMenu runs a nested message loop. Do not leave
                            // a progress window above it while the user chooses.
                            if let Some(job) = &mut job {
                                job.dismiss();
                                overlay.hide(hwnd);
                            }
                            menu(hwnd, prefs.gesture, health.drop_error.is_none())
                        }
                        7 => 7,
                        6 => 3, // close the tray host through the normal Quit path
                        3 | 4 => {
                            trigger.turn(choices.len(), if msg.wParam == 3 { -1 } else { 1 });
                            0
                        }
                        _ => 1,
                    };
                    if matches!(action, 1 | 3 | 5 | 7) {
                        manual = false;
                        preview_until = None;
                        error_until = None;
                        if let Some(job) = &mut job {
                            job.dismiss();
                        }
                        trigger.cancel();
                        cancel_area = None;
                        overlay.hide(hwnd);
                    }
                    if action == 4 {
                        manual = true;
                    } else if action == 7 {
                        notify(Notice::ShowUpdate);
                    } else if action == 5 {
                        notify(Notice::Settings);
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
            if let Some(server) = &explorer {
                for paths in server.selections.try_iter() {
                    if !paths.is_empty() {
                        notify(Notice::Explorer(paths));
                    }
                }
            }
            let now = Instant::now();
            if let Some(update) = notifier.poll(prefs.check_updates) {
                if health.icon {
                    announce_update(hwnd, &update.version);
                }
                notify(Notice::Available(update));
            }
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
                    if !ole_ready && init.is_ok() {
                        explorer = explorer::Server::for_tray();
                        ole_ready = true;
                    }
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
            let mut input = if enabled || preview_until.is_some() || job.is_some() {
                sample(hwnd, &target, overlay.last.as_ref())
            } else {
                quick::Pointer::default()
            };
            trace.observer = observer.is_some();
            trace.ctrl = input.modifier;
            if enabled && preview_until.is_none() {
                press.merge(&mut input, now);
            }
            // Keep the release point fixed while OLE finishes the drop. The
            // cursor can already have moved away by the next button sample.
            if trigger.center.is_none() || input.down || manual {
                released_at = None;
            } else if preview_until.is_none() || !choices.is_empty() {
                input.at = *released_at.get_or_insert(input.at);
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
            let opened = trigger.center.is_some() && (was != trigger.center || fresh);
            if opened
                || input.press.is_some()
                || input.escape
                || !watching && preview_until.is_none()
            {
                cancel_area = None;
            }
            if opened {
                trace.last = if manual {
                    "Drop wheel open. Drag a local file onto it."
                } else {
                    "Ctrl-drag detected. Waiting for Explorer to send files."
                };
                incoming.clear();
                choices.clear();
                error_until = None;
                bounds = Bounds::new(cursor);
            }
            for event in drag_rx.try_iter() {
                if trigger.center.is_none() || job.is_some() {
                    continue;
                }
                match event {
                    Drag::Enter(paths) => {
                        // Only a file drag that actually reached the wheel owns
                        // the rest of the gesture. Ordinary Ctrl use passes through.
                        if cancel_area.is_none() && input.down {
                            match cancel::CancelArea::behind(hwnd) {
                                Ok(area) => cancel_area = Some(area),
                                Err(error) => notify(Notice::Problem(format!(
                                    "Cannot protect drops outside the wheel. Use Esc to cancel. {error}"
                                ))),
                            }
                        }
                        trace.last = if paths.is_empty() {
                            "Drag received. Waiting for a local file path."
                        } else {
                            "Explorer supplied the files. Release over a format."
                        };
                        if incoming != paths || choices.is_empty() {
                            trigger.page = 0;
                            choices = quick::choices(&paths, &engines, &prefs);
                            incoming = paths;
                        }
                    }
                    Drag::Leave => {
                        trace.last = "The pointer left the wheel before the drop.";
                    }
                    Drag::Unsupported | Drag::Cancel => {
                        cancel_area = None;
                        preview_until = None;
                        trigger.cancel();
                    }
                    Drag::Drop(paths, target) => {
                        cancel_area = None;
                        preview_until = None;
                        trigger.cancel();
                        // A delayed data provider may change the available formats.
                        // Keep the displayed choice or cancel. Never remap its angle.
                        if paths != incoming
                            && !quick::choices(&paths, &engines, &prefs).contains(&target)
                        {
                            continue;
                        }
                        trace.last = "File drop received.";
                        overlay.hide(hwnd);
                        job = Some(progress::Job::start(hwnd, paths, target, &prefs, &engines));
                    }
                }
            }
            // A miss may end with DragLeave instead of Drop. Dismiss it on
            // mouse-up, but preserve the grace period for a delayed valid drop.
            if trigger.center.is_some()
                && (preview_until.is_none() || !choices.is_empty())
                && !input.down
                && zone
                    .pick(&POINTL {
                        x: cursor.x,
                        y: cursor.y,
                    })
                    .is_none()
            {
                preview_until = None;
                trigger.cancel();
            }
            if cancel_area.as_mut().is_some_and(|area| {
                if input.down {
                    trigger.center.is_none()
                } else {
                    area.finished(now)
                }
            }) {
                cancel_area = None;
            }
            if was.is_some() && trigger.center.is_none() && job.is_none() {
                if input.escape {
                    trace.last = "Wheel closed with Esc.";
                } else {
                    trace.last = "Wheel closed without a conversion.";
                }
            }
            if trigger.center.is_none() {
                incoming.clear();
                choices.clear();
            }
            if input.escape {
                error_until = None;
                if let Some(job) = &mut job {
                    job.dismiss();
                }
            }
            if let Some(active) = &mut job
                && active.poll(now, || overlay.hide(hwnd), &notify)
            {
                if active.report_error() {
                    error_until = Some(now + Duration::from_millis(1250));
                }
                job = None;
            }
            let view = if trigger.center.is_some() {
                let visible = side(&choices, trigger.page);
                let hot = popup::target(bounds.position(cursor.x, cursor.y), visible);
                Some(View {
                    dark: prefs.dark,
                    accent: prefs.accent,
                    options: visible.to_vec(),
                    hot,
                    caption: match hot {
                        Some(target) => target.to_uppercase(),
                        None if choices.is_empty() => "Drag files here".into(),
                        None => "Cancel".into(),
                    },
                    hint: if let Some(target) = hot {
                        quick::action(&incoming, target).to_owned()
                    } else if !choices.is_empty() {
                        "Release or press Esc".into()
                    } else if choices.len() > 8 {
                        format!("Tab   {} / {}", trigger.page + 1, choices.len().div_ceil(8))
                    } else {
                        "Esc to close".into()
                    },
                    progress: None,
                    cancel_hot: false,
                })
            } else if error_until.is_some_and(|until| now < until) {
                Some(View {
                    dark: prefs.dark,
                    accent: prefs.accent,
                    caption: "Error".into(),
                    hint: "See history".into(),
                    progress: Some(popup::Meter::Error),
                    ..Default::default()
                })
            } else {
                job.as_ref()
                    .and_then(|active| active.view(now))
                    .map(|mut view| {
                        view.cancel_hot = view.can_cancel()
                            && popup::cancel_hit(bounds.position(cursor.x, cursor.y));
                        view
                    })
            };
            let visible = view.is_some();
            if let Err(error) = overlay.update(hwnd, bounds, view, opened, now) {
                cancel_area = None;
                trace.last = "Windows could not display the wheel.";
                preview_until = None;
                trigger.cancel();
                overlay.hide(hwnd);
                notify(Notice::Problem(format!(
                    "Cannot display the Ctrl-drag wheel. {error}"
                )));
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
                } else if visible {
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
        if let Some(active) = job {
            active.cancel();
        }
        drop(cancel_area);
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
        drop(explorer);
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
            let zone = DropZone::default();
            // A 150% wheel on a display to the left of the primary one.
            zone.set(
                Bounds {
                    at: POINT { x: -503, y: 229 },
                    size: 516,
                },
                &["webp", "jpg"],
            );
            let target: IDropTarget = Target(tx, zone).into();
            let mut effect = DROPEFFECT_COPY;
            let position = POINTL { x: -245, y: 301 };
            let center = POINTL { x: -245, y: 487 };
            let keys = MODIFIERKEYS_FLAGS(0);
            // Move off a real format before releasing. A stale highlight
            // must not convert the file or tell Explorer it was copied.
            target.DragEnter(&object, keys, position, &mut effect)?;
            target.DragOver(keys, position, &mut effect)?;
            assert_eq!(effect.0, DROPEFFECT_COPY.0);
            target.DragOver(keys, center, &mut effect)?;
            assert_eq!(effect.0, DROPEFFECT_NONE.0);
            effect = DROPEFFECT_COPY;
            target.Drop(&object, keys, center, &mut effect)?;
            assert_eq!(effect.0, DROPEFFECT_NONE.0);
            assert!(matches!(rx.try_recv()?, Drag::Enter(_)));
            assert!(matches!(rx.try_recv()?, Drag::Cancel));
            assert!(rx.try_recv().is_err());
            effect = DROPEFFECT_COPY;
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
    let Drag::Drop(files, format) = rx.try_recv()? else {
        anyhow::bail!("Missing drop")
    };
    assert_eq!(hover, files);
    assert_eq!(files.len(), 1);
    assert_eq!(dunce::canonicalize(&files[0])?, dunce::canonicalize(&file)?);
    assert_eq!(format, "webp");
    let settings = Profile::default().quick(format);
    let updates = quick::worker(files, settings, Engines::default());
    assert!(matches!(
        updates.recv_timeout(Duration::from_secs(20))?,
        Update::Started(1)
    ));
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
            "See Windows status in Settings"
        })
        .clicked()
        {
            if ready {
                self.prefs.gesture = !enabled;
                self.save_profile();
            } else {
                self.tab = Default::default();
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
            "Keep Rile running in the Windows notification area"
        } else {
            "See Windows status in Settings"
        })
        .clicked()
        {
            if icon {
                ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
            } else {
                self.tab = Default::default();
                self.modal = Some(Dialog::General);
            }
        }
    }

    pub(super) fn windows_status(&self, ui: &mut Ui) {
        if let Some(health) = self.tray_health() {
            ui.small(if health.icon {
                "Click the tray icon to open Home. Right-click for settings and shortcuts."
            } else {
                "Waiting for the Windows tray. Rile retries every two seconds. Closing now exits."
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
                    ui.colored_label(RED, "Rile is running as administrator. Quit it and open normally so Explorer can drop files.");
                }
            }
        } else if self.tray.is_some() {
            ui.small("Connecting to Windows…");
        } else {
            ui.small("Windows tray and Ctrl + drag are unavailable. Restart Rile.");
        }
    }
}
