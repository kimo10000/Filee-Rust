//! Reuse the window's bitmap for a whole gesture. The fade changes only
//! constant alpha, so it doesn't need SVG parsing or pixel copies.
use super::*;
use std::io::{Error, Result};

pub(super) struct Overlay {
    zone: DropZone,
    fonts: resvg::usvg::Options<'static>,
    frames: popup::Frames,
    surface: Option<Surface>,
    pub(super) last: Option<View>,
    opened: Instant,
    alpha: u8,
    pressed: bool,
}

impl Overlay {
    pub fn new(zone: DropZone) -> Self {
        Self {
            zone,
            fonts: popup::fonts(),
            frames: popup::Frames::default(),
            surface: None,
            last: None,
            opened: Instant::now(),
            alpha: 0,
            pressed: false,
        }
    }

    fn release(&mut self, hwnd: HWND) {
        // SAFETY: capture belongs to this thread. Never release another
        // window's capture, including a subsequent Explorer drag.
        if std::mem::take(&mut self.pressed) && unsafe { GetCapture() == hwnd } {
            unsafe { ReleaseCapture() };
        }
    }

    pub fn button(&mut self, hwnd: HWND, event: u32, coords: LPARAM) -> bool {
        let inside = self.last.as_ref().is_some_and(View::can_cancel)
            && self.surface.as_ref().is_some_and(|surface| {
                let x = coords as i16 as f32;
                let y = (coords >> 16) as i16 as f32;
                popup::cancel_hit(pos2(x, y) * (popup::SIZE / surface.size as f32))
            });
        let clicked = event == WM_LBUTTONUP && self.pressed && inside;
        self.release(hwnd);
        if event == WM_LBUTTONDOWN && inside {
            self.pressed = true;
            // SAFETY: local non-activating popup, only during a Cancel press.
            unsafe { SetCapture(hwnd) };
        }
        clicked
    }

    pub fn hide(&mut self, hwnd: HWND) {
        self.release(hwnd);
        if self.surface.take().is_some() {
            self.zone.set(Bounds::default(), &[]);
            // SAFETY: the owning thread calls this for its own popup.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
        self.last = None;
        self.alpha = 0;
    }

    pub fn update(
        &mut self,
        hwnd: HWND,
        bounds: Bounds,
        view: Option<View>,
        fresh: bool,
        now: Instant,
    ) -> Result<()> {
        let Some(view) = view else {
            self.hide(hwnd);
            return Ok(());
        };
        if fresh || self.last.is_none() {
            self.opened = now;
        }
        let alpha = if view.progress.is_none() {
            popup::opacity(now.duration_since(self.opened))
        } else {
            255
        };
        let resized = self.surface.as_ref().is_none_or(|s| s.size != bounds.size);
        let changed = fresh || resized || self.last.as_ref() != Some(&view);
        if !changed && self.alpha == alpha {
            return Ok(());
        }
        if resized {
            self.surface = Some(Surface::new(bounds.size)?);
        }
        let surface = self.surface.as_mut().unwrap();
        if changed {
            let pixels = self
                .frames
                .pixels(&view, bounds.size as u32, &self.fonts)
                .ok_or_else(|| Error::other("Could not render the wheel"))?;
            surface.upload(pixels)?;
        }
        surface.show(hwnd, bounds.at, alpha, fresh || self.last.is_none())?;
        if changed {
            self.zone.set(bounds, &view.options);
            self.last = Some(view);
        }
        self.alpha = alpha;
        Ok(())
    }
}

struct Surface {
    size: i32,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}
impl Surface {
    fn new(size: i32) -> Result<Self> {
        if !(1..=4096).contains(&size) {
            return Err(Error::other("Invalid wheel dimensions"));
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a private top-down 32-bit DIB and DC used on this STA only.
        // Release partial allocations here and completed allocations in Drop.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(Error::last_os_error());
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                let error = Error::last_os_error();
                DeleteDC(dc);
                return Err(error);
            }
            let old = SelectObject(dc, bitmap);
            if old.is_null() {
                let error = Error::last_os_error();
                DeleteObject(bitmap);
                DeleteDC(dc);
                return Err(error);
            }
            Ok(Self {
                size,
                dc,
                bitmap,
                old,
                bits: bits.cast(),
            })
        }
    }

    fn upload(&mut self, pixels: &[u8]) -> Result<()> {
        if pixels.len() != self.size as usize * self.size as usize * 4 {
            return Err(Error::other("Invalid pixel buffer"));
        }
        // SAFETY: the DIB owns size*size*4 bytes. The caller provides a
        // separate BGRA buffer. Finish any queued GDI operations first.
        unsafe {
            GdiFlush();
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), self.bits, pixels.len());
        }
        Ok(())
    }

    fn show(&self, hwnd: HWND, at: POINT, alpha: u8, raise: bool) -> Result<()> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let size = SIZE {
            cx: self.size,
            cy: self.size,
        };
        // SAFETY: the DC still owns the selected bitmap. Windows copies
        // the premultiplied pixels without activating the tool window.
        unsafe {
            if UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &at,
                &size,
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) == 0
            {
                return Err(Error::last_os_error());
            }
            if raise
                && SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ) == 0
            {
                return Err(Error::last_os_error());
            }
        }
        Ok(())
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: restore the original object before deleting the DIB and DC.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
