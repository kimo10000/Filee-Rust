//! The Windows tray and OLE drop target run on their own STA. Explorer can
//! perform a complete drag even when the main eframe viewport is hidden.
use super::*;
use quick::{
    Trigger,
    popup::{self, View},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    ptr::{null, null_mut},
    sync::mpsc::Sender,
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

pub(super) fn reopen() -> bool {
    // SAFETY: the class name is a static, terminated wide string.
    unsafe {
        let hwnd = FindWindowW(CLASS, null());
        !hwnd.is_null() && PostMessageW(hwnd, REOPEN, 0, 0) != 0
    }
}
enum Drag {
    Enter(Vec<PathBuf>),
    Leave,
    Drop(Vec<PathBuf>, POINTL),
}
#[windows::core::implement(IDropTarget)]
struct Target(Sender<Drag>);
fn files(data: Ref<'_, IDataObject>) -> Vec<PathBuf> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    };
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
        let paths = files(data);
        accept(e, !paths.is_empty());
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
        let paths = files(data);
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
            TRAY if lp as u32 == WM_LBUTTONUP || lp as u32 == WM_RBUTTONUP => {
                PostMessageW(
                    hwnd,
                    ACTION,
                    if lp as u32 == WM_LBUTTONUP { 1 } else { 2 },
                    0,
                );
                0
            }
            WM_MOUSEWHEEL => {
                PostMessageW(hwnd, ACTION, if (wp >> 16) as i16 > 0 { 3 } else { 4 }, 0);
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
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
        hIcon: icon,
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
fn menu(hwnd: HWND, enabled: bool) -> i32 {
    // SAFETY: the menu and all its items live until TrackPopupMenu returns.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        AppendMenuW(menu, MF_STRING, 1, w!("Open Filee"));
        AppendMenuW(
            menu,
            if enabled { MF_CHECKED } else { MF_STRING },
            2,
            w!("Ctrl + drag"),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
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
    fn show(&self, hwnd: HWND, mut pixels: Vec<u8>) {
        let n = self.size;
        if n <= 0 || pixels.len() != n as usize * n as usize * 4 {
            return;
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
                return;
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !bitmap.is_null() {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
                let old = SelectObject(dc, bitmap);
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(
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
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                SelectObject(dc, old);
                DeleteObject(bitmap);
            }
            DeleteDC(dc);
        }
    }
}
pub(super) struct Tray {
    pub send: Sender<(Profile, Engines)>,
    pub active: bool,
}
impl Tray {
    pub fn start(
        cc: &eframe::CreationContext<'_>,
        prefs: Profile,
        engines: Engines,
        events: Sender<Notice>,
    ) -> Option<Self> {
        let RawWindowHandle::Win32(h) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        let home = h.hwnd.get();
        let ctx = cc.egui_ctx.clone();
        let (send, rx) = mpsc::channel();
        let _ = send.send((prefs, engines));
        thread::spawn(move || {
            let notify = |event| {
                let _ = events.send(event);
                ctx.request_repaint();
            };
            if let Err(e) = agent(home as HWND, rx, notify) {
                let _ = events.send(Notice::Problem(format!("Quick drop unavailable. {e}")));
                ctx.request_repaint();
            }
        });
        Some(Self {
            send,
            active: false,
        })
    }
}
fn agent(
    home: HWND,
    rx: Receiver<(Profile, Engines)>,
    notify: impl Fn(Notice),
) -> anyhow::Result<()> {
    let (mut prefs, mut engines) = rx.recv()?;
    let (drag_tx, drag_rx) = mpsc::channel();
    let fonts = popup::fonts();
    // SAFETY: this thread exclusively owns the OLE apartment, the native
    // popup and the tray icon. The Home HWND is only used for async show.
    unsafe {
        OleInitialize(None)?;
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: CLASS,
            lpfnWndProc: Some(proc),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            CLASS,
            CLASS,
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
            OleUninitialize();
            anyhow::bail!("Could not create the drop window")
        }
        let target: IDropTarget = Target(drag_tx).into();
        let handle = windows::Win32::Foundation::HWND(hwnd);
        if let Err(e) = RegisterDragDrop(handle, &target) {
            drop(target);
            DestroyWindow(hwnd);
            OleUninitialize();
            return Err(e.into());
        }
        let entry = tray(hwnd);
        let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
        let active = Shell_NotifyIconW(NIM_ADD, &entry) != 0;
        notify(Notice::Tray(active));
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
        let mut opened = Instant::now();
        let key = |k: VIRTUAL_KEY| GetAsyncKeyState(k as i32) < 0;
        'pump: loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == taskbar && taskbar != 0 {
                    notify(Notice::Tray(Shell_NotifyIconW(NIM_ADD, &entry) != 0));
                } else if msg.message == REOPEN || msg.message == ACTION {
                    let action = match msg.wParam {
                        2 => menu(hwnd, prefs.gesture),
                        3 | 4 => {
                            trigger.turn(choices.len(), if msg.wParam == 3 { -1 } else { 1 });
                            0
                        }
                        _ => 1,
                    };
                    if action == 2 {
                        prefs.gesture = !prefs.gesture;
                        notify(Notice::Gesture(prefs.gesture));
                    } else if action == 1 || action == 3 {
                        ShowWindowAsync(home, SW_RESTORE);
                        SetForegroundWindow(home);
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
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor);
            let held = prefs.gesture && key(VK_CONTROL) && key(VK_LBUTTON);
            let active = trigger.center.is_some();
            if !prefs.gesture {
                trigger.cancel();
            }
            if job.is_none()
                && trigger.sample(
                    pos2(cursor.x as f32, cursor.y as f32),
                    held,
                    active && key(VK_TAB),
                    active && key(VK_ESCAPE),
                    now,
                )
            {
                trigger.turn(choices.len(), 1);
            }
            if !active && trigger.center.is_some() {
                opened = now;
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
                        if paths.is_empty() {
                            trigger.cancel();
                            continue;
                        }
                        if incoming != paths {
                            trigger.page = 0;
                        }
                        choices = quick::choices(&paths, &engines, &prefs);
                        incoming = paths;
                    }
                    Drag::Leave => {}
                    Drag::Drop(paths, pt) => {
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
                            ShowWindowAsync(home, SW_RESTORE);
                            SetForegroundWindow(home);
                            notify(Notice::Queue(paths));
                        }
                    }
                }
            }
            if trigger.center.is_some()
                && incoming.is_empty()
                && now.duration_since(opened) > Duration::from_millis(900)
            {
                trigger.cancel();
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
                    if let Some(pixmap) = popup::render(v, bounds.size as u32, &fonts) {
                        bounds.show(hwnd, pixmap.take())
                    }
                } else {
                    ShowWindow(hwnd, SW_HIDE);
                }
                previous = view;
            }
            MsgWaitForMultipleObjectsEx(
                0,
                null(),
                if held || previous.is_some() { 16 } else { 48 },
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
        if let Some(flag) = cancel {
            flag.store(true, Ordering::Relaxed);
        }
        Shell_NotifyIconW(NIM_DELETE, &entry);
        DestroyIcon(entry.hIcon);
        let _ = RevokeDragDrop(handle);
        drop(target);
        DestroyWindow(hwnd);
        OleUninitialize();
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
