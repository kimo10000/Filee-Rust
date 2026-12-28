//! Text and paragraph-level conversions. Preserve document layout through the
//! optional local Office engine when available, otherwise reflow plain text.
use crate::{
    Settings,
    catalog::{ZIP_DOC, detect},
    pdf,
};
use anyhow::{Context, Result, ensure};
use quick_xml::{Reader, events::Event};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub fn escape(s: &str) -> String {
    let clean = s
        .chars()
        .filter(|c| *c >= '\u{20}' || matches!(c, '\n' | '\r' | '\t'))
        .collect::<String>();
    quick_xml::escape::escape(clean).into_owned()
}
pub fn read_utf8(src: &Path) -> Result<String> {
    ensure!(
        src.metadata()?.len() <= 64 * 1024 * 1024,
        "Text input exceeds 64 MiB"
    );
    let s = fs::read_to_string(src).context("Expected UTF-8 text")?;
    Ok(s.strip_prefix('\u{feff}')
        .map(ToOwned::to_owned)
        .unwrap_or(s))
}
pub fn entry(zip: &mut ZipWriter<File>, name: &str, data: &str) -> Result<()> {
    zip.start_file(name, SimpleFileOptions::default())?;
    zip.write_all(data.as_bytes())?;
    Ok(())
}
pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub fn office_start(path: &Path, kind: &str, file: &str) -> Result<ZipWriter<File>> {
    let mut zip = ZipWriter::new(File::create(path)?);
    let document_type = if kind == "spreadsheetml" {
        "sheet"
    } else {
        "document"
    };
    let sheet = if kind == "spreadsheetml" {
        r#"<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
    } else {
        ""
    };
    entry(
        &mut zip,
        "[Content_Types].xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/{file}" ContentType="application/vnd.openxmlformats-officedocument.{kind}.{document_type}.main+xml"/>{sheet}</Types>"#
        ),
    )?;
    entry(
        &mut zip,
        "_rels/.rels",
        &format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="{file}"/></Relationships>"#
        ),
    )?;
    Ok(zip)
}
fn docx(text: &str, path: &Path) -> Result<()> {
    let mut zip = office_start(path, "wordprocessingml", "word/document.xml")?;
    let mut doc = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for line in text.lines() {
        let rtl = if line
            .chars()
            .find(|c| c.is_alphabetic())
            .is_some_and(|ch| matches!(ch, '\u{590}'..='\u{8ff}'))
        {
            "<w:pPr><w:bidi/></w:pPr>"
        } else {
            ""
        };
        doc.push_str(&format!(
            r#"<w:p>{rtl}<w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            escape(line)
        ));
    }
    doc.push_str("<w:sectPr/></w:body></w:document>");
    entry(&mut zip, "word/document.xml", &doc)?;
    zip.finish()?;
    Ok(())
}
fn odt(text: &str, path: &Path) -> Result<()> {
    let mut zip = ZipWriter::new(File::create(path)?);
    zip.start_file(
        "mimetype",
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )?;
    zip.write_all(b"application/vnd.oasis.opendocument.text")?;
    entry(
        &mut zip,
        "META-INF/manifest.xml",
        r#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#,
    )?;
    let mut xml = String::from(
        r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2"><office:body><office:text>"#,
    );
    for line in text.lines() {
        xml.push_str(&format!("<text:p>{}</text:p>", escape(line)))
    }
    xml.push_str("</office:text></office:body></office:document-content>");
    entry(&mut zip, "content.xml", &xml)?;
    zip.finish()?;
    Ok(())
}
fn plain(markup: &str, is_html: bool) -> Result<String> {
    let mut reader = Reader::from_str(markup);
    reader.config_mut().check_end_names = !is_html;
    let mut text = String::new();
    let mut skip = false;
    let mut inside = 0usize;
    loop {
        match reader.read_event()? {
            Event::Eof => break,
            Event::Start(tag) | Event::Empty(tag) => {
                match tag.local_name().as_ref().to_ascii_lowercase().as_slice() {
                    b"head" | b"script" | b"style" if is_html => skip = true,
                    b"br" | b"cr" | b"line-break" if !skip => text.push('\n'),
                    b"tab" => text.push('\t'),
                    b"s" if !is_html => text.push(' '),
                    b"p" | b"h" | b"t" if !tag.is_empty() => inside += 1,
                    _ => {}
                }
            }
            Event::End(tag) => match tag.local_name().as_ref().to_ascii_lowercase().as_slice() {
                b"head" | b"script" | b"style" if is_html => skip = false,
                b"p" | b"h" | b"t" => {
                    inside = inside.saturating_sub(1);
                    if tag.local_name().as_ref() != b"t" && !skip {
                        text.push('\n')
                    }
                }
                b"h1" | b"h2" | b"h3" | b"h4" | b"h5" | b"h6" | b"li" | b"div" | b"tr" | b"pre"
                    if is_html =>
                {
                    text.push('\n')
                }
                b"td" | b"th" if is_html => text.push('\t'),
                _ => {}
            },
            Event::Text(t) if !skip && (is_html || inside > 0) => {
                let value = t.decode()?;
                if !is_html || !value.trim().is_empty() || !value.contains('\n') {
                    text.push_str(&value)
                }
            }
            Event::GeneralRef(x) if !skip && (is_html || inside > 0) => {
                let entity = format!("&{};", x.decode()?);
                if entity == "&nbsp;" {
                    text.push(' ')
                } else if let Ok(s) = quick_xml::escape::unescape(&entity) {
                    text.push_str(&s)
                } else {
                    text.push_str(&entity)
                }
            }
            Event::CData(t) if !skip && (is_html || inside > 0) => text.push_str(&t.decode()?),
            _ => {}
        }
    }
    Ok(text.trim_end().to_owned())
}
fn zipped(src: &Path, from: &str) -> Result<String> {
    let mut zip = ZipArchive::new(File::open(src)?)?;
    let mut entries = zip
        .file_names()
        .filter(|name| match from {
            "epub" => name.ends_with(".xhtml") || name.ends_with(".html") || name.ends_with(".htm"),
            "pptx" | "pptm" | "ppsx" | "potx" => {
                name.starts_with("ppt/slides/slide") && name.ends_with(".xml")
            }
            "docx" | "docm" | "dotx" => *name == "word/document.xml",
            "hwpx" => name.starts_with("Contents/section") && name.ends_with(".xml"),
            _ => *name == "content.xml",
        })
        .map(str::to_owned)
        .collect::<Vec<_>>();
    ensure!(!entries.is_empty(), "No document text parts found");
    if from != "epub" {
        entries.sort_by_key(|name| {
            name.chars()
                .filter(char::is_ascii_digit)
                .collect::<String>()
                .parse::<u32>()
                .unwrap_or(0)
        })
    }
    let mut result = String::new();
    let mut limit = 64 * 1024 * 1024;
    for name in entries {
        let mut part = String::new();
        zip.by_name(&name)?
            .take(limit + 1)
            .read_to_string(&mut part)?;
        ensure!(part.len() as u64 <= limit, "Document text exceeds 64 MiB");
        limit -= part.len() as u64;
        if !result.is_empty() {
            result.push_str("\n\n")
        }
        result.push_str(&plain(&part, from == "epub")?);
    }
    ensure!(!result.trim().is_empty(), "Document has no readable text");
    Ok(result)
}
pub fn html(title: &str, body: &str) -> String {
    format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{}</title><style>body{{max-width:76ch;margin:3em auto;padding:0 1em;font:17px/1.65 system-ui;color:#162433}}pre{{white-space:pre-wrap}}table{{border-collapse:collapse}}td,th{{border:1px solid #becad4;padding:.4em .7em;text-align:start}}th{{background:#ecf4f4}}</style></head><body dir="auto">{body}</body></html>"#,
        escape(title)
    )
}
pub fn write_text(text: &str, dst: &Path, s: &Settings) -> Result<()> {
    match s.target.as_str() {
        "pdf" => pdf::text(text, dst)?,
        "docx" => docx(text, dst)?,
        "odt" => odt(text, dst)?,
        "epub" => epub(text, dst)?,
        "rtf" => rtf(text, dst)?,
        "html" => fs::write(
            dst,
            html("Document", &format!("<pre>{}</pre>", escape(text))),
        )?,
        _ => fs::write(dst, text)?,
    }
    Ok(())
}
pub fn convert(src: &Path, dst: &Path, s: &Settings) -> Result<()> {
    let from = detect(src);
    let text = if ZIP_DOC.contains(&from.as_str()) {
        zipped(src, &from)?
    } else {
        read_utf8(src)?
    };
    if from == "md" && s.target != "md" {
        use pulldown_cmark::{Event, Options, Parser, html::push_html};
        let parser = Parser::new_ext(
            &text,
            Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH,
        )
        .map(|ev| match ev {
            Event::Html(s) | Event::InlineHtml(s) => Event::Text(s),
            e => e,
        });
        let mut body = String::new();
        push_html(&mut body, parser);
        if s.target == "html" {
            fs::write(dst, html("Document", &body))?;
            return Ok(());
        }
        return write_text(&plain(&body, true)?, dst, s);
    }
    if from == "html" {
        return write_text(&plain(&text, true)?, dst, s);
    }
    write_text(&text, dst, s)
}

/// Write a single reflowable chapter. The EPUB mimetype must be the first
/// member of the container and stored without compression.
fn epub(text: &str, path: &Path) -> Result<()> {
    let mut zip = ZipWriter::new(File::create(path)?);
    zip.start_file(
        "mimetype",
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )?;
    zip.write_all(b"application/epub+zip")?;
    entry(
        &mut zip,
        "META-INF/container.xml",
        r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
    )?;
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let title = escape(
        &text
            .lines()
            .find(|s| !s.trim().is_empty())
            .unwrap_or("Document")
            .chars()
            .take(120)
            .collect::<String>(),
    );
    entry(
        &mut zip,
        "book.opf",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="book">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:language>und</dc:language><dc:identifier id="book">filee-{id}</dc:identifier></metadata>
<manifest><item id="toc" href="toc.ncx" media-type="application/x-dtbncx+xml"/><item id="doc" href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest>
<spine toc="toc"><itemref idref="doc"/></spine></package>"#
        ),
    )?;
    entry(
        &mut zip,
        "toc.ncx",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
<head><meta name="dtb:uid" content="filee-{id}"/><meta name="dtb:depth" content="1"/><meta name="dtb:totalPageCount" content="0"/><meta name="dtb:maxPageNumber" content="0"/></head>
<docTitle><text>{title}</text></docTitle><navMap><navPoint id="chapter" playOrder="1"><navLabel><text>{title}</text></navLabel><content src="chapter.xhtml"/></navPoint></navMap></ncx>"#
        ),
    )?;
    zip.start_file("chapter.xhtml", SimpleFileOptions::default())?;
    write!(
        zip,
        r#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title></head><body>"#
    )?;
    for line in text.lines() {
        write!(zip, "<p>{}</p>", escape(line))?;
    }
    zip.write_all(b"</body></html>")?;
    zip.finish()?;
    Ok(())
}

fn rtf(text: &str, path: &Path) -> Result<()> {
    let mut file = std::io::BufWriter::new(File::create(path)?);
    file.write_all(br"{\rtf1\ansi\uc1 ")?;
    for unit in text.encode_utf16() {
        match unit {
            10 => file.write_all(br"\par ")?,
            13 => {}
            9 => file.write_all(br"\tab ")?,
            92 | 123 | 125 => file.write_all(&[b'\\', unit as u8])?,
            32..=126 => file.write_all(&[unit as u8])?,
            other => write!(file, r"\u{}?", other as i16)?,
        }
    }
    file.write_all(b"}")?;
    file.flush()?;
    Ok(())
}
