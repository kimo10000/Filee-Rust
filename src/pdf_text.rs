//! Fallback for embedded ToUnicode maps that lopdf cannot decode.
use crate::Settings;
use anyhow::{Result, ensure};
use hayro::{
    hayro_interpret::{
        self as pdf, BlendMode, ClipPath, Device, DrawMode, DrawProps, Image, ImageDrawProps,
        SoftMask, font::GlyphRun, hayro_cmap::BfString,
    },
    hayro_syntax::Pdf,
    kurbo::{Affine, BezPath, Point, Rect},
};
use std::{fs, path::Path};

#[derive(Default)]
struct Lines {
    last: Option<Point>,
    text: String,
}
impl Device<'_> for Lines {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, '_>, props: DrawProps<'_>, _: &DrawMode) {
        for g in run.glyphs() {
            let position = props.transform * g.transform() * Point::ZERO;
            if let Some(prev) = self.last
                && (prev.y - position.y).abs() > 4.
            {
                self.text.push('\n')
            }
            self.last = Some(position);
            match g.as_unicode() {
                Some(BfString::Char(c)) => self.text.push(c),
                Some(BfString::String(s)) => self.text.push_str(&s),
                None => self.text.push('\u{fffd}'),
            }
        }
    }
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'_>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'_>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
    fn draw_image(&mut self, _: Image<'_, '_>, _: ImageDrawProps<'_>) {}
}
pub fn read(path: &Path, s: &Settings) -> Result<String> {
    let doc = Pdf::new(fs::read(path)?).map_err(|e| anyhow::anyhow!("Cannot decode PDF: {e:?}"))?;
    let cache = pdf::InterpreterCache::new();
    let mut out = String::new();
    let selection = crate::pdf::selection(s.pages.as_deref(), doc.pages().len())?;
    for (index, &n) in selection.iter().enumerate() {
        s.active()?;
        s.progress.report(index as u64, selection.len() as u64);
        let page = &doc.pages()[n - 1];
        let (w, h) = page.render_dimensions();
        let mut ctx = pdf::Context::new(
            Affine::IDENTITY,
            Rect::new(0., 0., w.into(), h.into()),
            &cache,
            doc.xref(),
            Default::default(),
        );
        let mut lines = Lines::default();
        pdf::interpret_page(page, &mut ctx, &mut lines);
        for line in lines.text.lines() {
            let bidi = unicode_bidi::BidiInfo::new(line, None);
            for para in &bidi.paragraphs {
                out.push_str(&bidi.reorder_line(para, para.range.clone()));
            }
            out.push('\n')
        }
    }
    ensure!(
        !out.trim().is_empty(),
        "No text layer in the selected pages"
    );
    Ok(out)
}
