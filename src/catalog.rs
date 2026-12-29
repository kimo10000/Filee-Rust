//! The GUI, folder watcher and CLI all use this registry. Only offer a path
//! through an intermediate format when the resulting conversion is meaningful.
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
};

pub const PIXELS: &[&str] = &[
    "png", "jpg", "webp", "gif", "bmp", "tiff", "ico", "qoi", "tga", "ppm", "pgm", "pam", "ff",
    "hdr", "avif", "heic",
];
pub const IMAGE_READ: &[&str] = &["svg", "svgz", "dds", "pbm", "pnm"];
const MAGICK: &[&str] = &[
    "jxl", "jp2", "j2k", "psd", "psb", "dng", "cr2", "cr3", "nef", "arw", "orf", "raf", "rw2",
    "dcm", "exr", "pcx", "icns", "cur", "xcf", "mng", "jxr", "fits", "xpm", "xbm", "dpx", "pict",
    "pgx", "sgi", "sun", "viff", "xwd",
];
pub const TABLES: &[&str] = &["csv", "tsv", "xlsx", "json", "jsonl", "yaml", "toml"];
pub const SHEETS: &[&str] = &[
    "xls", "xlsb", "xlsm", "ods", "xla", "xlam", "xlt", "xltx", "xltm",
];
const TEXT: &[&str] = &[
    "txt", "md", "html", "log", "rst", "py", "rs", "js", "css", "java", "cpp", "c", "h", "go",
    "sh", "sql", "ini", "xml", "tex", "org", "adoc",
];
pub const ZIP_DOC: &[&str] = &[
    "docx", "docm", "dotx", "odt", "ott", "pptx", "pptm", "potx", "ppsx", "odp", "otp", "hwpx",
    "epub",
];
const OFFICE: &[&str] = &[
    "doc", "docx", "docm", "dotx", "odt", "ott", "rtf", "ppt", "pptx", "pptm", "potx", "ppsx",
    "odp", "otp", "odg", "wps", "wpd", "fodt", "fodp", "fods", "xls", "xlsx", "xlsm", "xlsb",
    "ods", "xlt", "xltx", "xltm",
];
const PANDOC_IN: &[&str] = &[
    "docx", "odt", "rtf", "epub", "html", "md", "rst", "tex", "org", "ipynb", "opml", "textile",
    "fb2",
];
const PANDOC_OUT: &[&str] = &[
    "docx", "odt", "rtf", "epub", "html", "md", "rst", "tex", "org", "ipynb", "opml", "textile",
    "fb2", "pptx", "adoc", "txt",
];
const BOOKS: &[&str] = &[
    "epub", "mobi", "azw3", "azw", "fb2", "lit", "lrf", "chm", "cbz", "cbr", "pdb", "tcr", "rb",
    "snb",
];
pub const AUDIO: &[&str] = &[
    "mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "aiff", "ac3", "eac3", "wv", "tta", "w64",
    "m4r", "wma",
];
const AUDIO_READ: &[&str] = &[
    "ape", "amr", "dsf", "dff", "dts", "mka", "au", "caf", "mp2", "mpa", "alac", "aifc", "gsm",
    "it", "s3m", "xm", "mod", "ra", "spx", "mpc", "oga", "weba", "tak", "wve",
];
pub const VIDEO: &[&str] = &[
    "mp4", "webm", "mkv", "mov", "avi", "m4v", "flv", "wmv", "mpg", "ogv", "3gp", "ts",
];
const VIDEO_READ: &[&str] = &[
    "vob", "m2ts", "mts", "mxf", "y4m", "ivf", "nut", "asf", "f4v", "3g2", "rm", "rmvb", "divx",
    "dv", "h264", "hevc", "m1v", "m2v", "mjpeg", "wtv", "vcd", "vro", "m2t", "mpe", "amv",
    "yuv4mpeg",
];
pub const PACK: &[&str] = &["zip", "7z", "rar", "tar", "tar.gz"];
pub const ARCHIVES: &[&str] = &[
    "zip", "7z", "rar", "tar", "tar.gz", "gz", "jar", "cbz", "nupkg", "apk", "aab", "xpi", "vsix",
    "appx", "msix", "war", "ear", "kmz",
];
const SUB: &[&str] = &["srt", "vtt", "ass", "ssa", "smi", "sub", "lrc"];
const ALIASES: &[(&str, &str)] = &[
    ("jpeg", "jpg"),
    ("heif", "heic"),
    ("jfif", "jpg"),
    ("jpe", "jpg"),
    ("tif", "tiff"),
    ("dib", "bmp"),
    ("htm", "html"),
    ("markdown", "md"),
    ("mdown", "md"),
    ("yml", "yaml"),
    ("ndjson", "jsonl"),
    ("tgz", "tar.gz"),
    ("gzip", "gz"),
    ("mpeg", "mpg"),
    ("aif", "aiff"),
    ("wave", "wav"),
    ("webvtt", "vtt"),
    ("farbfeld", "ff"),
    ("j2c", "j2k"),
    ("h265", "hevc"),
    ("avc", "h264"),
];
const GROUPS: &[(&str, &[&str])] = &[
    ("image", PIXELS),
    ("image", IMAGE_READ),
    ("image", MAGICK),
    ("pdf", &["pdf"]),
    ("data", TABLES),
    ("spreadsheet", SHEETS),
    ("text", TEXT),
    ("document", ZIP_DOC),
    ("document", OFFICE),
    ("document", PANDOC_IN),
    ("ebook", BOOKS),
    ("video", VIDEO),
    ("video", VIDEO_READ),
    ("audio", AUDIO),
    ("audio", AUDIO_READ),
    ("subtitle", SUB),
    ("archive", ARCHIVES),
    ("archive", &["extract"]),
];
pub const ENGINES: &[(&str, &[&str])] = &[
    ("ffmpeg", &["ffmpeg"]),
    ("magick", &["magick"]),
    ("libreoffice", &["soffice", "libreoffice"]),
    ("pandoc", &["pandoc"]),
    ("calibre", &["ebook-convert"]),
    ("pdftotext", &["pdftotext"]),
    ("tesseract", &["tesseract"]),
];
// Relative to the executable's engines/ directory. Each upstream program
// keeps its own DLLs, models and data files. Match packaging/engines.py.
pub(crate) const PORTABLE: &[(&str, &str)] = &[
    ("ffmpeg", "ffmpeg/bin/ffmpeg.exe"),
    ("magick", "magick/magick.exe"),
    ("libreoffice", "libreoffice/program/soffice.exe"),
    ("pandoc", "pandoc/pandoc.exe"),
    ("calibre", "calibre/ebook-convert.exe"),
    ("pdftotext", "poppler/Library/bin/pdftotext.exe"),
    ("tesseract", "tesseract/tesseract.exe"),
];

pub const TARGETS: &[&str] = &[
    "png", "jpg", "webp", "pdf", "gif", "bmp", "tiff", "ico", "avif", "heic", "qoi", "tga", "ppm",
    "pgm", "pam", "ff", "hdr", "svgz", "svg", "jp2", "jxl", "psd", "exr", "pcx", "txt", "docx",
    "md", "html", "odt", "rtf", "epub", "pptx", "ods", "csv", "tsv", "xlsx", "json", "jsonl",
    "yaml", "toml", "rst", "tex", "org", "ipynb", "opml", "textile", "fb2", "adoc", "azw3", "mobi",
    "mp4", "mp3", "wav", "flac", "webm", "mkv", "mov", "m4a", "aac", "ogg", "opus", "aiff", "avi",
    "m4v", "flv", "wmv", "mpg", "ogv", "3gp", "ts", "ac3", "eac3", "wv", "tta", "w64", "m4r",
    "wma", "srt", "vtt", "ass", "lrc", "extract", "zip", "7z", "rar", "tar", "tar.gz", "gz",
];
pub fn norm(s: &str) -> String {
    let key = s.trim().trim_start_matches('.').to_ascii_lowercase();
    ALIASES
        .iter()
        .find(|(a, _)| *a == key)
        .map_or(key, |(_, b)| b.to_string())
}
pub fn detect(path: &Path) -> String {
    if path.is_dir() {
        return "folder".into();
    }
    if path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
        .ends_with(".tar.gz")
    {
        return "tar.gz".into();
    }
    norm(&path.extension().unwrap_or_default().to_string_lossy())
}
pub fn category(s: &str) -> &'static str {
    GROUPS
        .iter()
        .find(|(_, g)| g.contains(&s))
        .map_or("other", |(name, _)| *name)
}
pub fn formats() -> Vec<&'static str> {
    let mut all = GROUPS
        .iter()
        .flat_map(|(_, g)| g.iter().copied())
        .collect::<Vec<_>>();
    all.sort_unstable();
    all.dedup();
    all
}
pub fn info(id: &str) -> Value {
    let mut ext = vec![id];
    ext.extend(ALIASES.iter().filter_map(|(a, b)| (*b == id).then_some(*a)));
    json!({"id":id,"name":id.to_ascii_uppercase(),"category":category(id),"extensions":ext,"writable":TARGETS.contains(&id)})
}
#[derive(Clone, Default)]
pub struct Engines(pub BTreeMap<&'static str, PathBuf>);
impl Engines {
    pub(crate) fn packaged(dir: &Path) -> Self {
        Self(
            PORTABLE
                .iter()
                .filter_map(|&(name, relative)| {
                    let path = dir.join(relative);
                    if name == "tesseract"
                        && !["eng", "ara"].iter().all(|lang| {
                            dir.join(format!("tesseract/tessdata/{lang}.traineddata"))
                                .is_file()
                        })
                    {
                        return None;
                    }
                    path.is_file().then_some((name, path))
                })
                .collect(),
        )
    }

    pub fn bundled(&self, name: &str) -> bool {
        self.0.get(name).is_some_and(|path| {
            PORTABLE.iter().any(|&(id, relative)| {
                id == name && path.ends_with(Path::new("engines").join(relative))
            })
        })
    }

    pub fn discover() -> Self {
        let mut result = Self::default();
        let mut dirs = env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .collect::<Vec<_>>();
        if let Ok(exe) = env::current_exe()
            && let Some(p) = exe.parent()
        {
            let dir = p.join("engines");
            // Do not silently mix a partial portable release with unrelated
            // versions on PATH. Source builds retain local discovery.
            if cfg!(windows) && dir.join("ENGINES.txt").is_file() {
                return Self::packaged(&dir);
            }
            dirs.insert(0, dir);
        }
        if cfg!(windows) {
            for base in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
                if let Some(base) = env::var_os(base) {
                    for suffix in [
                        "LibreOffice/program",
                        "Pandoc",
                        "Calibre2",
                        "Tesseract-OCR",
                        "ffmpeg/bin",
                    ] {
                        dirs.push(Path::new(&base).join(suffix))
                    }
                }
            }
        }
        if cfg!(target_os = "macos") {
            dirs.extend(
                [
                    "/opt/homebrew/bin",
                    "/usr/local/bin",
                    "/Applications/LibreOffice.app/Contents/MacOS",
                    "/Applications/calibre.app/Contents/MacOS",
                ]
                .map(PathBuf::from),
            );
        }
        for &(id, names) in ENGINES {
            for dir in &dirs {
                if let Some(path) = names
                    .iter()
                    .map(|name| dir.join(format!("{name}{}", env::consts::EXE_SUFFIX)))
                    .find(|p| is_tool(p))
                {
                    result.0.insert(id, path);
                    break;
                }
            }
        }
        result
    }
    pub fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }
    pub fn choices(&self, sources: &[String]) -> Vec<&'static str> {
        self.selectable(sources, false)
    }

    pub fn selectable(&self, sources: &[String], downloads: bool) -> Vec<&'static str> {
        let mut out = TARGETS
            .iter()
            .copied()
            .filter(|to| {
                sources.iter().all(|src| match route(src, to, self) {
                    Ok(_) => true,
                    Err(id) => downloads && PORTABLE.iter().any(|(key, _)| *key == id),
                }) && (!sources.iter().all(|src| src == to)
                    || *to == "pdf"
                    || matches!(
                        *to,
                        "mp3"
                            | "m4a"
                            | "aac"
                            | "m4r"
                            | "ogg"
                            | "opus"
                            | "mp4"
                            | "mkv"
                            | "webm"
                            | "mov"
                            | "m4v"
                    ))
            })
            .collect::<Vec<_>>();
        if let Some(s) = sources.first() {
            let kind = category(s);
            let popular: &[&str] = match kind {
                "video" => &[
                    "mp4", "webm", "mkv", "mp3", "gif", "png", "jpg", "webp", "wav", "mov", "srt",
                ],
                "audio" => &["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma"],
                "data" | "spreadsheet" => {
                    &["xlsx", "csv", "json", "tsv", "jsonl", "ods", "pdf", "html"]
                }
                "pdf" => &["docx", "txt", "png", "jpg", "pdf", "webp", "html", "md"],
                "text" | "document" => &[
                    "pdf", "docx", "txt", "md", "odt", "html", "rtf", "epub", "pptx",
                ],
                "ebook" => &["epub", "pdf", "mobi", "azw3", "txt", "docx", "fb2"],
                "archive" => &["extract", "zip", "7z", "rar", "tar.gz", "tar", "gz"],
                _ => &[],
            };
            out.sort_by_key(|t| {
                if *t == "extract" {
                    0
                } else if category(t) == kind
                    || (kind == "document" && matches!(*t, "pdf" | "txt" | "md" | "html"))
                {
                    1
                } else if PACK.contains(t) || *t == "gz" {
                    3
                } else {
                    2
                }
            });
            out.sort_by_key(|t| popular.iter().position(|k| k == t).unwrap_or(usize::MAX));
        }
        out
    }
}
fn is_tool(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Image,
    Svg,
    Pdf,
    Table,
    Document,
    Archive,
    Media,
    Frames,
    Magick,
    Office,
    Pandoc,
    Calibre,
    Ocr,
    // Normalise through PNG or PDF before applying the in-process converter.
    ViaPng,
    ViaOfficePdf,
    ViaTextPdf,
    RenderPdf,
    PdfText,
}
pub fn native_image(s: &str) -> bool {
    PIXELS.contains(&s) || IMAGE_READ.contains(&s)
}
pub fn table(s: &str) -> bool {
    TABLES.contains(&s) || SHEETS.contains(&s)
}
pub fn frame_target(t: &str) -> bool {
    matches!(t, "png" | "jpg" | "webp")
}

/// The label names the operation as well as the target extension.
pub fn action(s: &str, t: &str) -> &'static str {
    let kind = category(s);
    match t {
        "extract" => "Extract files",
        _ if PACK.contains(&t) && ARCHIVES.contains(&s) && s != t => "Repack",
        _ if PACK.contains(&t) || t == "gz" => "Compress",
        "txt" if kind == "image" => "OCR text",
        "txt" if kind == "pdf" => "Extract text",
        "gif" if kind == "video" => "Animate",
        _ if kind == "video" && frame_target(t) => "Extract frames",
        _ if kind == "video" && AUDIO.contains(&t) => "Extract audio",
        _ if kind == "video" && SUB.contains(&t) => "Subtitles",
        _ if !matches!(kind, "image" | "video") && PIXELS.contains(&t) => "Render pages",
        _ if s == t && kind == "pdf" => "Edit PDF",
        _ if s == t && matches!(kind, "audio" | "video") => "Compress",
        _ if s == t => "Re-encode",
        _ => "Convert",
    }
}

pub fn route(s: &str, t: &str, e: &Engines) -> Result<Route, String> {
    use Route::*;
    let engine = |name: &str, r: Route| if e.has(name) { Ok(r) } else { Err(name.into()) };
    if !TARGETS.contains(&t) {
        return Err(String::new());
    }
    if PACK.contains(&t)
        || (t == "extract" && ARCHIVES.contains(&s))
        || (t == "gz" && s != "folder")
    {
        return Ok(Archive);
    }
    if s == "pdf" {
        return match t {
            "pdf" => Ok(Pdf),
            "txt" | "docx" | "md" | "html" | "odt" | "epub" | "rtf" => Ok(PdfText),
            _ if PIXELS.contains(&t) => Ok(RenderPdf),
            _ => Err(String::new()),
        };
    }
    if (s == "svg" && t == "svgz") || (s == "svgz" && t == "svg") {
        return Ok(Svg);
    }
    if native_image(s) || MAGICK.contains(&s) {
        if PIXELS.contains(&t) || t == "pdf" {
            return if native_image(s) {
                Ok(Image)
            } else {
                engine("magick", ViaPng)
            };
        }
        if ["jp2", "jxl", "psd", "exr", "pcx"].contains(&t) {
            return engine("magick", Magick);
        }
        if t == "txt" && native_image(s) {
            return engine("tesseract", Ocr);
        }
    }
    if table(s) && (TABLES.contains(&t) || ["html", "txt", "md", "pdf"].contains(&t)) {
        return Ok(Table);
    }
    if OFFICE.contains(&s)
        && (t == "pdf"
            || (["odt", "docx", "rtf"].contains(&t)
                && [
                    "odt", "doc", "docx", "rtf", "wps", "wpd", "docm", "dotx", "ott", "fodt",
                ]
                .contains(&s))
            || (["ods", "xlsx", "csv"].contains(&t) && (table(s) || s == "fods"))
            || (t == "pptx" && ["ppt", "odp", "ppsx", "pptm", "potx", "otp", "fodp"].contains(&s)))
        && e.has("libreoffice")
    {
        return Ok(Office);
    }
    if PIXELS.contains(&t)
        && (OFFICE.contains(&s) || ZIP_DOC.contains(&s) || TEXT.contains(&s) || table(s))
    {
        if OFFICE.contains(&s) && e.has("libreoffice") {
            return Ok(ViaOfficePdf);
        }
        if ZIP_DOC.contains(&s) || TEXT.contains(&s) || table(s) {
            return Ok(ViaTextPdf);
        }
        return engine("libreoffice", ViaOfficePdf);
    }
    if PANDOC_IN.contains(&s)
        && PANDOC_OUT.contains(&t)
        && e.has("pandoc")
        && s != t
        && !(matches!(t, "docx" | "odt" | "html") && (TEXT.contains(&s) || ZIP_DOC.contains(&s)))
    {
        return Ok(Pandoc);
    }
    if (TEXT.contains(&s) || ZIP_DOC.contains(&s))
        && ["txt", "md", "html", "docx", "odt", "pdf", "epub", "rtf"].contains(&t)
    {
        return Ok(Document);
    }
    if (BOOKS.contains(&s) || ["txt", "docx", "html", "md", "rtf"].contains(&s))
        && ["epub", "txt", "pdf", "docx", "mobi", "azw3", "fb2"].contains(&t)
        && s != t
        && (e.has("calibre") || !PANDOC_IN.contains(&s) || !PANDOC_OUT.contains(&t))
    {
        return engine("calibre", Calibre);
    }
    if PANDOC_IN.contains(&s) && PANDOC_OUT.contains(&t) && s != t {
        return engine("pandoc", Pandoc);
    }
    if OFFICE.contains(&s)
        && (t == "pdf"
            || ["doc", "wps", "wpd", "rtf", "fodt"].contains(&s)
                && ["odt", "docx", "rtf", "txt"].contains(&t)
            || [
                "fods", "xlsx", "xls", "xlsm", "xlsb", "ods", "xlt", "xltx", "xltm",
            ]
            .contains(&s)
                && ["ods", "xlsx", "csv"].contains(&t)
            || ["ppt", "odp", "ppsx", "pptm", "potx", "otp", "fodp"].contains(&s) && t == "pptx")
    {
        return engine("libreoffice", Office);
    }
    let video = VIDEO.contains(&s) || VIDEO_READ.contains(&s);
    let audio = AUDIO.contains(&s) || AUDIO_READ.contains(&s);
    if video && frame_target(t) {
        return engine("ffmpeg", Frames);
    }
    if (video || s == "gif") && (VIDEO.contains(&t) || t == "gif")
        || (video || audio) && AUDIO.contains(&t)
        || (video || SUB.contains(&s)) && ["srt", "vtt", "ass", "lrc"].contains(&t)
    {
        return engine("ffmpeg", Media);
    }
    Err(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_engine_paths_and_ocr_data() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("Rile test تحويل/engines");
        for &(_, relative) in PORTABLE {
            let exe = dir.join(relative);
            std::fs::create_dir_all(exe.parent().unwrap())?;
            std::fs::write(exe, [])?;
        }
        assert!(!Engines::packaged(&dir).has("tesseract"));
        let data = dir.join("tesseract/tessdata");
        std::fs::create_dir_all(&data)?;
        for name in ["eng", "ara"] {
            std::fs::write(data.join(format!("{name}.traineddata")), [])?;
        }
        let e = Engines::packaged(&dir);
        assert_eq!(e.0.len(), ENGINES.len());
        for &(id, _) in ENGINES {
            assert!(e.bundled(id), "{id}");
        }
        for (from, to, expected) in [
            ("mp4", "mp3", Route::Media),
            ("psd", "png", Route::ViaPng),
            ("pptx", "pdf", Route::Office),
            ("md", "pptx", Route::Pandoc),
            ("epub", "azw3", Route::Calibre),
            ("pdf", "txt", Route::PdfText),
            ("png", "txt", Route::Ocr),
        ] {
            assert_eq!(route(from, to, &e), Ok(expected));
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn every_offered_target_has_a_route() {
    let empty = Engines::default();
    let ready = Engines(
        ENGINES
            .iter()
            .map(|(name, _)| (*name, PathBuf::from(name)))
            .collect(),
    );
    let mut covered = std::collections::HashSet::new();
    for kind in formats() {
        let one = [kind.to_owned()];
        let offered = empty.selectable(&one, true);
        for target in TARGETS {
            let route = route(kind, target, &ready);
            if offered.contains(target) {
                assert!(route.is_ok(), "{kind} -> {target}");
                covered.insert(*target);
            }
            if kind != *target && route.is_ok() {
                assert!(offered.contains(target), "{kind} -> {target}");
            }
            if category(kind) == "video" && PIXELS.contains(target) && *target != "gif" {
                assert_eq!(route.ok(), frame_target(target).then_some(Route::Frames));
            }
        }
    }
    for target in TARGETS {
        assert!(covered.contains(target), "{target}");
    }
    let mixed = ready.choices(&["mp4".into(), "mp3".into()]);
    assert!(mixed.contains(&"wav") && !mixed.contains(&"gif") && !mixed.contains(&"jpg"));
}
