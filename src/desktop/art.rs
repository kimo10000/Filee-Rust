use crate::catalog::category;
use crate::profile::Accent;
use eframe::egui::*;
use std::f32::consts::{FRAC_PI_2, TAU};
pub const MINT: Color32 = Color32::from_rgb(104, 233, 194);
pub const NIGHT: Color32 = Color32::from_rgb(11, 21, 28);
pub const RED: Color32 = Color32::from_rgb(245, 122, 124);
pub fn rgb(n: u32) -> Color32 {
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let channel = |x, y| (x as f32 * (1. - t) + y as f32 * t) as u8;
    Color32::from_rgb(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}
#[derive(Copy, Clone)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub field: Color32,
    pub line: Color32,
    pub fg: Color32,
    pub sub: Color32,
    pub accent: Color32,
}
impl Accent {
    pub(super) fn rgb(self, dark: bool) -> u32 {
        let (light, night) = match self {
            Self::Classic => (0x6257b6, 0x68e9c2),
            Self::Blue => (0x215bc6, 0x85b9ff),
            Self::Teal => (0x007565, 0x49dfca),
            Self::Amber => (0xa04b00, 0xffbe62),
            Self::Rose => (0xb52958, 0xff91b1),
            Self::Violet => (0x7739bd, 0xc7a2ff),
        };
        if dark { night } else { light }
    }
}
impl Palette {
    pub fn new(dark: bool, choice: Accent) -> Self {
        let accent = rgb(choice.rgb(dark));
        if dark {
            Self {
                dark,
                bg: rgb(0x10131b),
                panel: rgb(0x181d28),
                field: rgb(0x222937),
                line: rgb(0x303747),
                fg: rgb(0xf4f6fb),
                sub: rgb(0xa2aec2),
                accent,
            }
        } else {
            Self {
                dark,
                bg: rgb(0xf8f8fb),
                panel: Color32::WHITE,
                field: rgb(0xf3f6fa),
                line: rgb(0xdce3ed),
                fg: rgb(0x19212e),
                sub: rgb(0x566781),
                accent,
            }
        }
    }
    pub fn on_accent(self) -> Color32 {
        if self.dark { NIGHT } else { Color32::WHITE }
    }
    pub fn tint(self, c: Color32) -> Color32 {
        if self.dark { c } else { blend(c, NIGHT, 0.42) }
    }
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Bold".into()))
}
pub fn label(
    p: &Painter,
    at: Pos2,
    align: Align2,
    text: impl ToString,
    size: f32,
    c: Color32,
    heavy: bool,
) {
    p.text(
        at,
        align,
        text,
        if heavy {
            bold(size)
        } else {
            FontId::proportional(size)
        },
        c,
    );
}
pub fn box_at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn line(p: &Painter, a: Pos2, b: Pos2, c: Color32) {
    p.line_segment([a, b], Stroke::new(1_f32, c));
}
pub fn button(
    ui: &Ui,
    id: impl std::hash::Hash,
    r: Rect,
    text: &str,
    icon: &str,
    bg: Color32,
    fg: Color32,
) -> Response {
    let resp = ui
        .interact(r, ui.id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let fill = if resp.hovered() {
        if bg == Color32::TRANSPARENT {
            fg.gamma_multiply(0.11)
        } else {
            blend(bg, fg, 0.09)
        }
    } else {
        bg
    };
    p.rect_filled(r, 9., fill);
    let size = if r.height() > 42. { 14. } else { 12.5 };
    let f = bold(size);
    let galley = p.layout_no_wrap(text.to_string(), f, fg);
    let iw = if icon.is_empty() {
        0.
    } else if text.is_empty() {
        18.
    } else {
        25.
    };
    let left = r.center().x - (iw + galley.size().x) / 2.;
    if !icon.is_empty() {
        glyph(p, pos2(left + 9., r.center().y), 18., icon, fg)
    }
    if !text.is_empty() {
        p.galley(
            pos2(left + iw, r.center().y - galley.size().y / 2.),
            galley,
            fg,
        )
    }
    resp
}
pub fn glyph(p: &Painter, o: Pos2, size: f32, name: &str, c: Color32) {
    let scale = size / 24.;
    let pt = |x, y| o + vec2(x - 12., y - 12.) * scale;
    let st = Stroke::new((1.8 * scale).max(1.2), c);
    let path = |v: &[(f32, f32)]| {
        p.add(Shape::line(v.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let circle = |x, y, r| {
        p.circle_stroke(pt(x, y), r * scale, st);
    };
    let rect = |x, y, w, h| {
        p.rect_stroke(
            Rect::from_min_size(pt(x, y), vec2(w, h) * scale),
            2.2 * scale,
            st,
            StrokeKind::Middle,
        );
    };
    match name {
        "upload" => {
            path(&[(5., 10.), (12., 3.), (19., 10.)]);
            path(&[(12., 3.), (12., 17.)]);
            path(&[(4., 21.), (20., 21.)]);
        }
        "home" => {
            path(&[(2., 11.), (12., 3.), (22., 11.)]);
            path(&[
                (5., 9.),
                (5., 21.),
                (10., 21.),
                (10., 14.),
                (14., 14.),
                (14., 21.),
                (19., 21.),
                (19., 9.),
            ])
        }
        "donut" => {
            circle(12., 12., 9.);
            circle(12., 12., 4.);
            path(&[(12., 3.), (12., 8.)]);
            path(&[(16., 12.), (21., 12.)]);
        }
        "presets" => {
            rect(3., 3., 7., 7.);
            rect(14., 3., 7., 7.);
            rect(3., 14., 7., 7.);
            rect(14., 14., 7., 7.)
        }
        "crop" => {
            path(&[(6., 2.), (6., 18.), (22., 18.)]);
            path(&[(2., 6.), (18., 6.), (18., 22.)])
        }
        "plus" => {
            path(&[(5., 12.), (19., 12.)]);
            path(&[(12., 5.), (12., 19.)])
        }
        "close" => {
            path(&[(6., 6.), (18., 18.)]);
            path(&[(6., 18.), (18., 6.)])
        }
        "right" => path(&[(9., 6.), (15., 12.), (9., 18.)]),
        "down" => path(&[(6., 9.), (12., 15.), (18., 9.)]),
        "up" => path(&[(6., 15.), (12., 9.), (18., 15.)]),
        "left" => path(&[(15., 6.), (9., 12.), (15., 18.)]),
        "check" => path(&[(4., 12.), (10., 18.), (21., 6.)]),
        "arrow" => {
            path(&[(4., 12.), (20., 12.)]);
            path(&[(13., 5.), (20., 12.), (13., 19.)])
        }
        "folder" => path(&[
            (3., 19.),
            (3., 5.),
            (9., 5.),
            (11.5, 8.),
            (21., 8.),
            (21., 19.),
            (3., 19.),
        ]),
        "trash" => {
            path(&[(3., 6.), (21., 6.)]);
            path(&[(9., 6.), (9., 3.), (15., 3.), (15., 6.)]);
            path(&[(5., 6.), (6.5, 21.), (17.5, 21.), (19., 6.)]);
            path(&[(10., 10.), (10., 17.)]);
            path(&[(14., 10.), (14., 17.)]);
        }
        "history" => {
            let pts = (0..=30)
                .map(|k| pt(12., 12.) + Vec2::angled(-2.6 + k as f32 * 0.18) * 8.8 * scale)
                .collect();
            p.add(Shape::line(pts, st));
            path(&[(3., 3.), (3., 9.), (9., 9.)]);
            path(&[(12., 7.), (12., 12.), (16., 14.)])
        }
        "settings" => {
            for (i, x) in [8., 16., 10.].iter().enumerate() {
                let y = 5. + 7. * i as f32;
                path(&[(3., y), (*x - 2., y)]);
                path(&[(*x + 2., y), (21., y)]);
                circle(*x, y, 2.)
            }
        }
        "shield" => {
            path(&[
                (12., 2.),
                (20., 5.),
                (20., 11.),
                (19., 15.),
                (16., 19.),
                (12., 22.),
                (8., 19.),
                (5., 15.),
                (4., 11.),
                (4., 5.),
                (12., 2.),
            ]);
            path(&[(8., 11.), (11., 14.), (16., 9.)])
        }
        "sun" => {
            circle(12., 12., 4.);
            for i in 0..8 {
                let d = Vec2::angled(i as f32 * TAU / 8.) * scale;
                p.line_segment([o + d * 7., o + d * 10.], st);
            }
        }
        "moon" => {
            p.add(Shape::line(
                (0..=32)
                    .map(|i| o + Vec2::angled(-0.1 + i as f32 * 0.145) * 9. * scale)
                    .collect(),
                st,
            ));
            path(&[
                (11., 3.),
                (10., 7.),
                (11., 11.),
                (14., 14.),
                (18., 14.),
                (21., 11.),
            ])
        }
        "engine" => {
            rect(5., 5., 14., 14.);
            rect(9., 9., 6., 6.);
            for x in [9., 15.] {
                path(&[(x, 2.), (x, 5.)]);
                path(&[(x, 19.), (x, 22.)]);
                path(&[(2., x), (5., x)]);
                path(&[(19., x), (22., x)])
            }
        }
        "queue" => {
            for i in [5., 12., 19.] {
                path(&[(9., i), (21., i)]);
                p.circle_filled(pt(4., i), 1.3 * scale, c);
            }
        }
        "convert" => {
            path(&[(3., 8.), (20., 8.), (15., 3.)]);
            path(&[(21., 16.), (4., 16.), (9., 21.)])
        }
        "image" => {
            rect(3., 3., 18., 18.);
            circle(8.2, 8., 1.6);
            path(&[(3., 18.), (9., 12.), (12., 15.), (16., 10.), (21., 15.)])
        }
        "video" => {
            rect(2., 5., 14., 14.);
            path(&[(16., 10.), (22., 6.), (22., 18.), (16., 14.)])
        }
        "audio" => {
            circle(6., 17., 3.);
            circle(17., 15., 3.);
            path(&[(9., 17.), (9., 6.), (20., 3.), (20., 15.)]);
            path(&[(9., 9.), (20., 6.)])
        }
        "data" | "spreadsheet" => {
            rect(3., 4., 18., 16.);
            path(&[(3., 10.), (21., 10.)]);
            path(&[(3., 15.), (21., 15.)]);
            path(&[(10., 10.), (10., 20.)])
        }
        "archive" => {
            rect(2.5, 4., 19., 5.);
            path(&[(4., 9.), (4., 20.), (20., 20.), (20., 9.)]);
            path(&[(9., 13.), (15., 13.)])
        }
        "pdf" => {
            path(&[
                (4., 21.),
                (4., 3.),
                (14., 3.),
                (20., 9.),
                (20., 21.),
                (4., 21.),
            ]);
            path(&[(14., 3.), (14., 9.), (20., 9.)]);
            path(&[(8., 17.), (12., 10.), (15., 17.), (10., 15.), (17., 14.)])
        }
        _ => {
            path(&[
                (4., 21.),
                (4., 3.),
                (14., 3.),
                (20., 9.),
                (20., 21.),
                (4., 21.),
            ]);
            path(&[(14., 3.), (14., 9.), (20., 9.)]);
            path(&[(8., 12.), (15., 12.)]);
            path(&[(8., 16.), (15., 16.)])
        }
    }
}
pub fn logo(p: &Painter, at: Pos2, s: f32) {
    let id = Id::new("rile-logo");
    let cached = p.ctx().data(|d| d.get_temp::<TextureHandle>(id));
    let texture = cached.unwrap_or_else(|| {
        let image = ColorImage::from_rgba_premultiplied([64, 64], super::logo_pixels().data());
        let texture = p.ctx().load_texture("Rile", image, TextureOptions::LINEAR);
        p.ctx().data_mut(|d| d.insert_temp(id, texture.clone()));
        texture
    });
    p.image(
        texture.id(),
        Rect::from_min_size(at, Vec2::splat(32. * s)),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
}
pub fn file_stack(p: &Painter, o: Pos2, s: f32, t: Palette) {
    let at = |x, y| o + vec2(x, y) * s;
    let pts = |v: &[(f32, f32)], col| {
        p.add(Shape::convex_polygon(
            v.iter().map(|&(x, y)| at(x, y)).collect(),
            col,
            Stroke::NONE,
        ));
    };
    pts(
        &[(-38., -15.), (-4., -26.), (11., 17.), (-24., 28.)],
        rgb(0x8694fc),
    );
    pts(
        &[(-8., -28.), (26., -22.), (18., 22.), (-16., 16.)],
        rgb(0x50b9a3),
    );
    let sheet = if t.dark { rgb(0xe1fff6) } else { rgb(0x183c47) };
    let ink = if t.dark { rgb(0x398d82) } else { MINT };
    pts(
        &[
            (-19., -27.),
            (8., -27.),
            (20., -15.),
            (20., 25.),
            (-19., 25.),
        ],
        sheet,
    );
    pts(&[(8., -27.), (8., -15.), (20., -15.)], rgb(0x84d5c3));
    for (y, w) in [(-5., 19.), (2., 14.), (9., 9.)] {
        p.line_segment([at(-10., y), at(-10. + w, y)], Stroke::new(2.5 * s, ink));
    }
    p.circle_filled(at(20., 17.), 14. * s, t.panel);
    p.circle_filled(at(20., 17.), 11. * s, MINT);
    glyph(p, at(20., 17.), 17. * s, "plus", NIGHT);
    for (x, y, k) in [(-34., -29., 4.), (37., -11., 3.5), (-35., 22., 2.)] {
        p.line_segment([at(x - k, y), at(x + k, y)], Stroke::new(1.8_f32, t.accent));
        p.line_segment([at(x, y - k), at(x, y + k)], Stroke::new(1.8_f32, t.accent));
    }
}
pub fn tone(fmt: &str) -> Color32 {
    rgb(match fmt {
        "jpg" => 0xfdbe80,
        "webp" => 0x85bfff,
        "png" => 0x6eebc1,
        "pdf" => 0xff939b,
        "gif" => 0xe5a2ff,
        "zip" | "7z" | "rar" | "tar" | "tar.gz" | "gz" => 0xf8d77a,
        _ => match category(fmt) {
            "image" => 0x7cddcc,
            "video" => 0xc2a6ff,
            "audio" => 0xf3a1d3,
            "data" | "spreadsheet" => 0x9cdca0,
            "document" | "text" => 0x91baff,
            _ => 0x94d8fd,
        },
    })
}
pub const PREVIEW: &[&str] = &["png", "jpg", "webp", "pdf", "mp4", "mp3", "docx", "zip"];
pub fn side<'a>(options: &'a [&'static str], page: usize) -> &'a [&'static str] {
    let pages = options.len().div_ceil(8).max(1);
    let page = page.min(pages - 1);
    // Keep eight primary positions stable, avoiding one-item last pages.
    let boundary = |n: usize| {
        let offset = (8 * n).min(options.len());
        if options.len() - offset == 1 && offset > 0 {
            offset - 1
        } else {
            offset
        }
    };
    &options[boundary(page)..boundary(page + 1)]
}
pub fn hit(o: Pos2, r: f32, point: Pos2, opts: &[&'static str]) -> Option<&'static str> {
    let v = point - o;
    if opts.is_empty() || v.length() < r * 0.58 || v.length() > r + 4. {
        return None;
    }
    let step = TAU / opts.len() as f32;
    let index = ((v.angle() + FRAC_PI_2 + step / 2.).rem_euclid(TAU) / step) as usize;
    opts.get(index).copied()
}
fn sector(
    p: &Painter,
    center: Pos2,
    r: f32,
    angle: f32,
    span: f32,
    outer: Color32,
    inner: Color32,
) {
    let mut mesh = Mesh::default();
    let n = (span * r / 3.).ceil() as u32;
    for i in 0..=n {
        let frac = i as f32 / n as f32 - 0.5;
        for (radius, tint) in [(r * 0.58, inner), (r, outer)] {
            let a = angle + frac * (span - 4.5 / radius);
            mesh.colored_vertex(center + Vec2::angled(a) * radius, tint);
        }
        if i > 0 {
            let j = 2 * i;
            mesh.add_triangle(j - 2, j - 1, j);
            mesh.add_triangle(j, j - 1, j + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}
pub fn ring(
    p: &Painter,
    o: Pos2,
    r: f32,
    opts: &[&str],
    selected: &str,
    hover: Option<&str>,
    t: Palette,
) {
    let span = TAU / opts.len().max(1) as f32;
    p.circle_filled(o, r + 6., t.bg);
    p.circle_stroke(o, r + 7., (1., t.line));
    for i in 0..96 {
        let angle = i as f32 * TAU / 96.;
        let d = Vec2::angled(angle);
        let len = if i % 4 == 0 { 6. } else { 2. };
        p.line_segment(
            [o + d * (r + 13.), o + d * (r + 13. + len)],
            Stroke::new(
                1.3_f32,
                if i % 4 == 0 {
                    blend(t.sub, t.bg, 0.42)
                } else {
                    t.line
                },
            ),
        );
    }
    for (i, &fmt) in opts.iter().enumerate() {
        let a = i as f32 * span - FRAC_PI_2;
        let active = fmt == selected;
        let hot = hover == Some(fmt);
        let color = tone(fmt);
        let (outer, inner, ink) = if active || hot {
            (color, blend(color, Color32::WHITE, 0.16), NIGHT)
        } else {
            (
                blend(t.panel, color, if t.dark { 0.19 } else { 0.35 }),
                blend(t.panel, color, if t.dark { 0.09 } else { 0.18 }),
                t.tint(color),
            )
        };
        sector(p, o, r, a, span, outer, inner);
        let loc = o + Vec2::angled(a) * r * 0.792;
        let scale = (r / 220.).clamp(0.78, 1.1);
        glyph(
            p,
            loc - vec2(0., 11. * scale),
            23. * scale,
            category(fmt),
            ink,
        );
        label(
            p,
            loc + vec2(0., 13. * scale),
            Align2::CENTER_CENTER,
            fmt.to_ascii_uppercase(),
            if fmt.len() >= 6 {
                11. * scale
            } else {
                13.5 * scale
            },
            ink,
            true,
        );
    }
    p.circle_filled(o, r * 0.554, t.panel);
    p.circle_stroke(o, r * 0.554, (1., t.line));
}
