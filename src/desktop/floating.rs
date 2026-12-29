//! X11 and macOS offer global pointer state. Native Wayland clients use the
//! Home drop zone because global screen coordinates are unavailable there.
use super::*;
use quick::Trigger;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Floating {
    trigger: Trigger,
    pointer: Option<platform::Pointer>,
    hovered: Vec<PathBuf>,
}
impl Floating {
    pub fn connect(&mut self, _ctx: &Context) {
        self.pointer = platform::Pointer::connect();
    }
    pub fn available(&self) -> bool {
        self.pointer.is_some()
    }
}
#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use x11rb::{
        connection::Connection,
        protocol::xproto::{ConnectionExt, KeyButMask as Mask},
        rust_connection::RustConnection,
    };
    pub struct Pointer {
        connection: RustConnection,
        root: u32,
        tab: u8,
        esc: u8,
    }
    impl Pointer {
        pub fn connect() -> Option<Self> {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                return None;
            }
            let (connection, index) = x11rb::connect(None).ok()?;
            let setup = connection.setup();
            let root = setup.roots.get(index)?.root;
            let first = setup.min_keycode;
            let map = connection
                .get_keyboard_mapping(first, setup.max_keycode - first + 1)
                .ok()?
                .reply()
                .ok()?;
            let key = |symbol| {
                map.keysyms
                    .chunks(map.keysyms_per_keycode.max(1) as usize)
                    .position(|row| row.contains(&symbol))
                    .map(|i| first + i as u8)
                    .unwrap_or(0)
            };
            Some(Self {
                connection,
                root,
                tab: key(0xff09),
                esc: key(0xff1b),
            })
        }
        pub fn poll(&self, scale: f32) -> Option<(Pos2, bool, bool, bool)> {
            let p = self
                .connection
                .query_pointer(self.root)
                .ok()?
                .reply()
                .ok()?;
            let held = p.mask.contains(Mask::CONTROL | Mask::BUTTON1);
            let keys = if held {
                self.connection.query_keymap().ok()?.reply().ok()?.keys
            } else {
                [0; 32]
            };
            let down = |code: u8| keys[(code / 8) as usize] & (1 << (code % 8)) != 0;
            Some((
                pos2(p.root_x as f32, p.root_y as f32) / scale,
                held,
                down(self.tab),
                down(self.esc),
            ))
        }
    }
}
#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::ffi::c_void;
    #[repr(C)]
    struct Point {
        x: f64,
        y: f64,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
        fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
        fn CGEventCreate(source: *const c_void) -> *const c_void;
        fn CGEventGetLocation(event: *const c_void) -> Point;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }
    pub struct Pointer;
    impl Pointer {
        pub fn connect() -> Option<Self> {
            Some(Self)
        }
        pub fn poll(&self, _: f32) -> Option<(Pos2, bool, bool, bool)> {
            // SAFETY: these are read-only CoreGraphics queries. Pair every
            // successful CGEventCreate with one CFRelease.
            unsafe {
                if CGEventSourceFlagsState(0) & (1 << 19) == 0 || !CGEventSourceButtonState(0, 0) {
                    return Some((Pos2::ZERO, false, false, false));
                }
                let event = CGEventCreate(std::ptr::null());
                if event.is_null() {
                    return None;
                }
                let p = CGEventGetLocation(event);
                CFRelease(event);
                Some((
                    pos2(p.x as f32, p.y as f32),
                    true,
                    CGEventSourceKeyState(0, 48),
                    CGEventSourceKeyState(0, 53),
                ))
            }
        }
    }
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod platform {
    use super::*;
    pub struct Pointer;
    impl Pointer {
        pub fn connect() -> Option<Self> {
            None
        }
        pub fn poll(&self, _: f32) -> Option<(Pos2, bool, bool, bool)> {
            None
        }
    }
}
impl Desktop {
    pub(super) fn floating_view(&mut self, ctx: &Context) {
        let f = &mut self.floating;
        if !self.prefs.gesture || !f.available() {
            f.trigger = Default::default();
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(if f.trigger.center.is_some() {
            16
        } else {
            55
        }));
        let Some((pointer, held, tab, esc)) = f
            .pointer
            .as_ref()
            .and_then(|p| p.poll(ctx.pixels_per_point()))
        else {
            return;
        };
        let flip = f.trigger.sample(pointer, held, tab, esc, Instant::now());
        let Some(center) = f.trigger.center else {
            f.hovered.clear();
            return;
        };
        let pos = center - vec2(190., 190.);
        let view = ViewportBuilder::default()
            .with_title("Rile Quick Convert")
            .with_decorations(false)
            .with_inner_size([380., 380.])
            .with_position(pos)
            .with_resizable(false)
            .with_active(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_transparent(true)
            .with_drag_and_drop(true);
        let mut files = vec![];
        let mut choice = None;
        let t = Palette::new(self.dark, self.prefs.accent);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("rile-drop"), view, |sub, _| {
            let (incoming, drops, delta) = sub.input(|i| {
                (
                    i.raw
                        .hovered_files
                        .iter()
                        .filter_map(|f| f.path.clone())
                        .collect::<Vec<_>>(),
                    i.raw
                        .dropped_files
                        .iter()
                        .filter_map(|f| f.path.clone())
                        .collect::<Vec<_>>(),
                    i.raw_scroll_delta.y,
                )
            });
            if !incoming.is_empty() {
                f.hovered = incoming;
            }
            files = drops;
            let options = quick::choices(
                if files.is_empty() { &f.hovered } else { &files },
                &self.engines,
                &self.prefs,
            );
            if flip || delta.abs() > 4. {
                f.trigger
                    .turn(options.len(), if delta > 4. { -1 } else { 1 });
            }
            let opts = side(&options, f.trigger.page);
            let at = sub
                .input(|i| i.viewport().inner_rect.map(|r| r.min))
                .unwrap_or(pos);
            let o = sub.content_rect().center();
            let cursor = if held {
                (pointer - at).to_pos2()
            } else {
                sub.pointer_latest_pos().unwrap_or((pointer - at).to_pos2())
            };
            choice = hit(o, 165., cursor, opts);
            let painter = sub.layer_painter(LayerId::background());
            ring(&painter, o, 165., opts, "", choice, t);
            label(
                &painter,
                o - vec2(0., 12.),
                Align2::CENTER_CENTER,
                choice.map_or_else(|| "Cancel".into(), str::to_uppercase),
                16.,
                t.fg,
                true,
            );
            label(
                &painter,
                o + vec2(0., 14.),
                Align2::CENTER_CENTER,
                choice.map_or_else(
                    || {
                        format!(
                            "Tab   {} / {}",
                            f.trigger.page + 1,
                            options.len().div_ceil(8)
                        )
                    },
                    |target| {
                        quick::action(if files.is_empty() { &f.hovered } else { &files }, target)
                            .to_owned()
                    },
                ),
                12.,
                t.sub,
                false,
            );
        });
        if !files.is_empty() {
            f.trigger.cancel();
            if let Some(target) = choice {
                let rx = quick::worker(files, self.prefs.quick(target), self.engines.clone());
                let tx = self.background.tx.clone();
                let ctx = ctx.clone();
                thread::spawn(move || {
                    for message in rx {
                        let event = match message {
                            Update::Started(_) => continue,
                            Update::Need(req) => Notice::Need(req),
                            Update::Frames(req) => Notice::Frames(req),
                            Update::Item(o) => Notice::Item(o),
                            Update::Done(Err(e)) => Notice::Problem(e),
                            Update::Done(Ok(())) => break,
                        };
                        let _ = tx.send(event);
                        ctx.request_repaint();
                    }
                });
            }
        }
    }
}
