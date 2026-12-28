//! Optional Windows drag wheel. Poll only the two gesture buttons while
//! enabled. Windows supplies paths to the drop target via native drag-and-drop.
use super::*;
use std::time::Instant;
#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetCursorPos(point: *mut Point) -> i32;
}
fn poll() -> Option<(Pos2, bool)> {
    let mut p = Point::default();
    // SAFETY: GetCursorPos receives a valid, writable POINT for this call.
    // GetAsyncKeyState takes only the documented virtual key constants.
    unsafe {
        if GetCursorPos(&mut p) == 0 {
            return None;
        }
        Some((
            pos2(p.x as f32, p.y as f32),
            GetAsyncKeyState(0x11) < 0 && GetAsyncKeyState(1) < 0,
        ))
    }
}
#[derive(Default)]
pub(super) struct Gesture {
    pub(super) enabled: bool,
    start: Option<Pos2>,
    center: Option<Pos2>,
    release: Option<Instant>,
    page: usize,
}
impl Desktop {
    pub(super) fn gesture(&mut self, ctx: &Context, t: Palette) {
        if !self.overlay.enabled || self.busy() || self.modal.is_some() || !self.queue.is_empty() {
            self.overlay = Gesture {
                enabled: self.overlay.enabled,
                ..Default::default()
            };
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(if self.overlay.center.is_some() {
            20
        } else {
            65
        }));
        let Some((pointer, held)) = poll() else {
            return;
        };
        if held {
            self.overlay.release = None;
            let origin = self.overlay.start.get_or_insert(pointer);
            if origin.distance(pointer) > 9. && self.overlay.center.is_none() {
                self.overlay.center = Some(pointer / ctx.pixels_per_point())
            }
        } else {
            self.overlay.start = None;
            if self.overlay.center.is_none() {
                return;
            }
            if self
                .overlay
                .release
                .get_or_insert_with(Instant::now)
                .elapsed()
                > Duration::from_millis(350)
            {
                self.overlay.center = None;
                self.overlay.page = 0;
                return;
            }
        }
        let Some(center) = self.overlay.center else {
            return;
        };
        let view = ViewportBuilder::default()
            .with_title("Filee Quick Convert")
            .with_decorations(false)
            .with_inner_size([430., 430.])
            .with_position(center - vec2(215., 215.))
            .with_resizable(false)
            .with_active(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_transparent(true)
            .with_drag_and_drop(true);
        let mut add = vec![];
        let mut choice = None;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("drop_overlay"), view, |sub, _| {
            let incoming = sub.input(|i| {
                i.raw
                    .hovered_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>()
            });
            add = sub.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect()
            });
            let opts = self.choices(if add.is_empty() { &incoming } else { &add });
            let count = opts.len().div_ceil(8).max(1);
            self.overlay.page = self.overlay.page.min(count - 1);
            if sub.input(|i| i.key_pressed(Key::Tab) || i.raw_scroll_delta.y.abs() > 5.) {
                self.overlay.page = (self.overlay.page + 1) % count
            }
            let side = side(&opts, self.overlay.page);
            let at = sub
                .input(|i| i.viewport().inner_rect.map(|r| r.min))
                .unwrap_or(center - vec2(215., 215.));
            let o = sub.content_rect().center();
            choice = hit(
                o,
                190.,
                (pointer / sub.pixels_per_point() - at).to_pos2(),
                side,
            );
            let painter = sub.layer_painter(LayerId::background());
            ring(&painter, o, 190., side, "", choice, t);
            label(
                &painter,
                o - vec2(0., 12.),
                Align2::CENTER_CENTER,
                choice.map_or_else(|| "Add to queue".into(), |k| k.to_uppercase()),
                17.,
                t.fg,
                true,
            );
            label(
                &painter,
                o + vec2(0., 16.),
                Align2::CENTER_CENTER,
                "Release to drop",
                13.,
                t.sub,
                false,
            );
        });
        if !add.is_empty() {
            self.overlay.center = None;
            self.overlay.page = 0;
            self.add(add);
            if let Some(target) = choice {
                self.select(target);
                self.start()
            }
        }
    }
}
