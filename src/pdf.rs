use crate::{
    FONT, Products, Settings,
    catalog::{Engines, detect},
    external, picture,
};
use anyhow::{Context, Result, ensure};
use krilla::{
    geom::Point,
    page::PageSettings,
    text::{Font, TextDirection},
};
use lopdf::{Document, Object, ObjectId, Stream, dictionary};
use std::{
    fs,
    path::{Path, PathBuf},
};
use unicode_bidi::BidiInfo;

pub(crate) fn selection(expr: Option<&str>, count: usize) -> Result<Vec<usize>> {
    ensure!(count > 0, "No pages in document");
    let raw = expr.unwrap_or("").trim().to_ascii_lowercase();
    let mut reverse = false;
    let mut parity = None;
    let mut ranges = String::new();
    for token in raw.split_whitespace() {
        match token {
            "reverse" => reverse = true,
            "odd" | "even" => {
                ensure!(parity.is_none(), "Use either odd or even");
                parity = Some(if token == "odd" { 1 } else { 0 })
            }
            part => ranges.push_str(part),
        }
    }
    let mut selected = vec![];
    if ranges.is_empty() || ranges == "all" {
        selected.extend(1..=count)
    } else {
        for part in ranges.split(',') {
            let number = |s: &str| -> Result<usize> {
                let n = s.parse::<usize>().context("Use page numbers like 1-3,5")?;
                ensure!(
                    (1..=count).contains(&n),
                    "Page {n} out of range (1–{count})"
                );
                Ok(n)
            };
            if let Some((a, b)) = part.split_once('-') {
                let (a, b) = (
                    if a.is_empty() { 1 } else { number(a)? },
                    if b.is_empty() { count } else { number(b)? },
                );
                ensure!(a <= b, "Page range must be ascending");
                ensure!(
                    selected.len() + (b - a + 1) <= 100_000,
                    "Too many selected pages"
                );
                selected.extend(a..=b);
            } else {
                selected.push(number(part)?)
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    selected.retain(|p| parity.is_none_or(|k| p % 2 == k) && seen.insert(*p));
    ensure!(!selected.is_empty(), "Page selection is empty");
    if reverse {
        selected.reverse()
    }
    Ok(selected)
}

fn finish(mut doc: Document, root: ObjectId, kids: Vec<Object>, dst: &Path) -> Result<()> {
    let pages = dictionary! {"Type"=>"Pages","Count"=>kids.len() as i64,"Kids"=>kids};
    doc.objects.insert(root, pages.into());
    let cat = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>root});
    doc.trailer.set("Root", cat);
    doc.prune_objects();
    doc.compress();
    doc.save(dst)?;
    Ok(())
}
pub fn image(img: &image::DynamicImage, dst: &Path, s: &Settings) -> Result<()> {
    let (w, h) = (img.width(), img.height());
    let (pw, ph) = (w as f32 * 72. / s.dpi as f32, h as f32 * 72. / s.dpi as f32);
    let mut doc = Document::with_version("1.7");
    let root = doc.new_object_id();
    let rgb = picture::white(img);
    let mut data = Vec::new();
    let mut dict = dictionary! {"Type"=>"XObject","Subtype"=>"Image","Width"=>w,"Height"=>h,"ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8};
    if s.quality == 100 {
        data = rgb.into_raw()
    } else {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, s.quality)
            .encode_image(&rgb)?;
        dict.set("Filter", "DCTDecode");
    }
    let im = doc.add_object(Stream::new(dict, data));
    let content = doc.add_object(Stream::new(
        dictionary! {},
        format!("q {pw:.4} 0 0 {ph:.4} 0 0 cm /Im0 Do Q").into_bytes(),
    ));
    let page = doc.add_object(
        dictionary! {"Type"=>"Page","Parent"=>root,"Contents"=>content,
        "MediaBox"=>vec![0.into(),0.into(),pw.into(),ph.into()],
        "Resources"=>dictionary!{"XObject"=>dictionary!{"Im0"=>im}}},
    );
    finish(doc, root, vec![page.into()], dst)
}

const SIZE: f32 = 11.;
fn measure(face: &rustybuzz::Face<'_>, text: &str) -> f32 {
    let mut buf = rustybuzz::UnicodeBuffer::new();
    buf.push_str(text);
    buf.guess_segment_properties();
    let run = rustybuzz::shape(face, &[], buf);
    run.glyph_positions()
        .iter()
        .map(|p| p.x_advance as f32)
        .sum::<f32>()
        * SIZE
        / face.units_per_em() as f32
}
fn wrap(text: &str, face: &rustybuzz::Face<'_>) -> Vec<String> {
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        let mut width = 0.;
        for ch in line.chars() {
            let advance = face
                .glyph_index(ch)
                .and_then(|g| face.glyph_hor_advance(g))
                .unwrap_or(1400) as f32
                * SIZE
                / face.units_per_em() as f32;
            if width + advance > 488. || current.len() > 2048 {
                let cut = current
                    .rfind(' ')
                    .filter(|&n| n > 0)
                    .map_or(current.len(), |n| n + 1);
                let next = current.split_off(cut);
                lines.push(current);
                current = next;
                width = measure(face, &current);
            }
            current.push(ch);
            width += advance;
        }
        lines.push(current)
    }
    if lines.is_empty() {
        lines.push(String::new())
    }
    lines
}
pub fn text(value: &str, dst: &Path) -> Result<()> {
    let mut doc = krilla::Document::new();
    let font = Font::new(FONT.to_vec().into(), 0).context("Cannot load PDF font")?;
    let face = rustybuzz::Face::from_slice(FONT, 0).context("Cannot measure PDF font")?;
    for section in value.split('\u{c}') {
        let lines = wrap(&section.replace('\t', "    "), &face);
        for block in lines.chunks(45) {
            let mut page = doc.start_page_with(PageSettings::from_wh(595., 842.).unwrap());
            let mut canvas = page.surface();
            for (i, line) in block.iter().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                let bidi = BidiInfo::new(line, None);
                for para in &bidi.paragraphs {
                    let (levels, runs) = bidi.visual_runs(para, para.range.clone());
                    let mut x = if para.level.is_rtl() {
                        543. - runs
                            .iter()
                            .map(|r| measure(&face, &line[r.clone()]))
                            .sum::<f32>()
                    } else {
                        52.
                    };
                    for range in runs {
                        let dir = if levels[range.start].is_rtl() {
                            TextDirection::RightToLeft
                        } else {
                            TextDirection::LeftToRight
                        };
                        let span = &line[range];
                        canvas.draw_text(
                            Point::from_xy(x, 62. + i as f32 * 16.),
                            font.clone(),
                            SIZE,
                            span,
                            false,
                            dir,
                        );
                        x += measure(&face, span);
                    }
                }
            }
            canvas.finish();
            page.finish()
        }
    }
    fs::write(
        dst,
        doc.finish()
            .map_err(|err| anyhow::anyhow!("PDF writing failed: {err:?}"))?,
    )?;
    Ok(())
}

// Page attributes can be inherited from any ancestor. Materialise them before
// replacing Parent. Keep each page's original resource namespace intact.
fn reparent(doc: &mut Document, id: ObjectId, root: ObjectId) -> Result<()> {
    let mut page = doc.get_dictionary(id)?.clone();
    let mut node = id;
    for _ in 0..128 {
        let Some(p) = doc
            .get_dictionary(node)?
            .get(b"Parent")
            .and_then(Object::as_reference)
            .ok()
        else {
            break;
        };
        let parent = doc.get_dictionary(p)?;
        for attr in ["MediaBox", "Resources", "CropBox", "Rotate"] {
            if !page.has(attr.as_bytes())
                && let Ok(value) = parent.get(attr.as_bytes())
            {
                page.set(attr, value.clone())
            }
        }
        node = p;
    }
    page.set("Parent", root);
    doc.objects.insert(id, page.into());
    Ok(())
}
fn load(path: &Path) -> Result<Document> {
    let doc = Document::load(path).context("Cannot read PDF")?;
    ensure!(!doc.is_encrypted(), "Encrypted PDF is unsupported");
    Ok(doc)
}
pub fn assemble(inputs: &[PathBuf], work: &Path, s: &Settings, e: &Engines) -> Result<Products> {
    let mut doc = Document::with_version("1.7");
    let root = doc.new_object_id();
    let mut pages = Vec::new();
    for (n, p) in inputs.iter().enumerate() {
        s.active()?;
        let mut part = if detect(p) == "pdf" {
            load(p)?
        } else {
            let inner = work.join(format!("part-{n}"));
            fs::create_dir(&inner)?;
            let sub = Settings {
                merge: false,
                split_every: None,
                split_parts: None,
                pages: None,
                progress: Default::default(),
                ..s.clone()
            };
            let out = crate::convert(std::slice::from_ref(p), &inner, &sub, e)?;
            load(&out[0].1)?
        };
        part.renumber_objects_with(doc.max_id + 1);
        doc.max_id = part.max_id.max(doc.max_id);
        let all = part.get_pages();
        for i in selection(s.pages.as_deref(), all.len())? {
            let page = all[&(i as u32)];
            reparent(&mut part, page, root)?;
            pages.push(Object::Reference(page));
        }
        doc.objects.append(&mut part.objects);
        if inputs.len() > 1 && s.split_every.is_none() && s.split_parts.is_none() {
            s.progress.report(n as u64 + 1, inputs.len() as u64);
        }
    }
    let mut result = vec![];
    if s.split_every.is_some() || s.split_parts.is_some() {
        let count = s.split_parts.unwrap_or(1).min(pages.len()).max(1);
        let mut offset = 0;
        for n in 0..count {
            let len = pages.len() / count + usize::from(n < pages.len() % count);
            let block = &pages[offset..offset + len];
            for group in block.chunks(s.split_every.unwrap_or(len.max(1))) {
                s.active()?;
                let start = offset + 1;
                offset += group.len();
                let suffix = if group.len() == 1 {
                    format!("_p{start}")
                } else {
                    format!("_p{start}-{}", start + group.len() - 1)
                };
                let dst = work.join(format!("out{suffix}.pdf"));
                finish(doc.clone(), root, group.to_vec(), &dst)?;
                result.push((suffix, dst));
                s.progress.report(offset as u64, pages.len() as u64);
            }
        }
    } else {
        let dst = work.join("merged.pdf");
        finish(doc, root, pages, &dst)?;
        result.push((String::new(), dst))
    }
    Ok(result)
}
pub fn read_text(src: &Path, work: &Path, s: &Settings, e: &Engines) -> Result<String> {
    let doc = load(src)?;
    let pages = selection(s.pages.as_deref(), doc.get_pages().len())?;
    if e.has("pdftotext") && s.pages.is_none() {
        let dest = work.join("text.txt");
        let mut cmd = external::command("pdftotext", e)?;
        cmd.args(["-layout", "-enc", "UTF-8"]).arg(src).arg(&dest);
        if external::run(cmd, s).is_ok()
            && let Ok(t) = fs::read_to_string(&dest)
            && !t.trim().is_empty()
        {
            return Ok(t.trim_end_matches('\u{c}').to_string());
        }
    }
    let mut extracted = String::new();
    let total = pages.len() as u64;
    for (index, page) in pages.into_iter().enumerate() {
        s.active()?;
        s.progress.report(index as u64, total);
        match doc.extract_text(&[page as u32]) {
            Ok(part) => extracted.push_str(&part),
            Err(_) => return crate::pdf_text::read(src, s),
        }
        extracted.push('\n')
    }
    if extracted.trim().is_empty() {
        return crate::pdf_text::read(src, s);
    }
    Ok(extracted)
}
pub fn render(src: &Path, work: &Path, s: &Settings, _e: &Engines) -> Result<Products> {
    use hayro::{
        PixmapSettings, RenderCache, hayro_syntax::Pdf, vello_cpu::color::palette::css::WHITE,
    };
    let doc =
        Pdf::new(fs::read(src)?).map_err(|err| anyhow::anyhow!("Cannot load PDF: {err:?}"))?;
    let pages = doc.pages();
    let chosen = selection(s.pages.as_deref(), pages.len())?;
    let cache = RenderCache::new();
    let scale = s.dpi as f32 / 72.;
    let settings = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
    };
    let mut results = vec![];
    let total = chosen.len() as u64;
    for n in chosen {
        s.active()?;
        s.progress.report(results.len() as u64, total);
        let page = &pages[n - 1];
        let (w, h) = page.render_dimensions();
        ensure!(
            w * scale <= 32000. && h * scale <= 32000. && w * h * scale * scale <= 60_000_000.,
            "PDF page too large. Reduce DPI"
        );
        let raster = hayro::render(
            page,
            &cache,
            &Default::default(),
            &Default::default(),
            &settings,
        );
        let png = work.join("page.png");
        fs::write(
            &png,
            raster
                .into_png()
                .map_err(|_| anyhow::anyhow!("Unable to encode page"))?,
        )?;
        let suffix = if pages.len() == 1 {
            String::new()
        } else {
            format!("_p{n}")
        };
        let dst = work.join(format!("render{suffix}.{}", s.target));
        if s.target == "png"
            && s.width.is_none()
            && s.height.is_none()
            && !s.grayscale
            && s.rotate == 0
        {
            fs::rename(png, &dst)?
        } else {
            picture::convert(&png, &dst, s)?
        }
        results.push((suffix, dst));
        s.progress.report(results.len() as u64, total);
    }
    Ok(results)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_ranges() {
        assert_eq!(
            selection(Some("1-4,6,8 even reverse"), 8).unwrap(),
            [8, 6, 4, 2]
        );
        assert_eq!(selection(Some("odd"), 4).unwrap(), [1, 3]);
        assert!(selection(Some("5"), 4).is_err());
        assert!(selection(Some("4-2"), 5).is_err());
    }
}
