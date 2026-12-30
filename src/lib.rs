//! Local conversion API shared by Rile's command line and desktop views.
mod archive;
pub mod batch;
pub mod catalog;
#[cfg(feature = "desktop")]
pub mod desktop;
mod document;
mod external;
pub mod frames;
#[cfg(feature = "desktop")]
pub mod packs;
mod pdf;
mod pdf_text;
mod picture;
pub mod profile;
mod progress;
pub use progress::Progress;
pub mod receipt;
mod table;
pub mod watch;

use anyhow::{Result, ensure};
use catalog::{Engines, Route, detect};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Conflict {
    #[default]
    Number,
    Skip,
    Overwrite,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub target: String,
    pub output: Option<PathBuf>,
    pub quality: u8,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub grayscale: bool,
    pub rotate: u16,
    pub pages: Option<String>,
    pub split_every: Option<usize>,
    pub split_parts: Option<usize>,
    pub zip: bool,
    /// Normalized edges of the crop relative to the oriented image, before resizing.
    pub crop: Option<[f32; 4]>,
    pub merge: bool,
    pub dpi: u32,
    pub conflict: Conflict,
    pub jobs: usize,
    pub keep_dates: bool,
    #[serde(skip)]
    pub cancel: Arc<AtomicBool>,
    #[serde(skip)]
    pub frames: Option<frames::Options>,
    #[serde(skip)]
    pub track_outputs: bool,
    #[serde(skip)]
    pub progress: Progress,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            target: "png".into(),
            output: None,
            quality: 85,
            width: None,
            height: None,
            grayscale: false,
            rotate: 0,
            pages: None,
            split_every: None,
            split_parts: None,
            zip: false,
            crop: None,
            merge: false,
            dpi: 144,
            conflict: Conflict::Number,
            jobs: 2,
            keep_dates: false,
            cancel: Arc::new(AtomicBool::new(false)),
            frames: None,
            track_outputs: false,
            progress: Progress::default(),
        }
    }
}
impl Settings {
    pub fn check(&self) -> Result<()> {
        ensure!(
            catalog::TARGETS.contains(&self.target.as_str()),
            "Unknown target '{}'",
            self.target
        );
        ensure!((1..=100).contains(&self.quality), "Quality must be 1–100");
        ensure!(
            matches!(self.rotate, 0 | 90 | 180 | 270),
            "Rotation must be 0, 90, 180 or 270"
        );
        ensure!((36..=600).contains(&self.dpi), "DPI must be 36–600");
        ensure!(
            [self.width, self.height]
                .into_iter()
                .flatten()
                .all(|n| (1..=32768).contains(&n)),
            "Dimensions must be 1–32768 pixels"
        );
        ensure!(
            self.split_every != Some(0) && self.split_parts != Some(0),
            "Split size must be positive"
        );
        ensure!(
            self.split_every.is_none() || self.split_parts.is_none(),
            "Choose a single PDF split mode"
        );
        ensure!(
            !self.zip || self.target != "extract",
            "ZIP wrapping requires a file output"
        );
        if let Some([x, y, u, v]) = self.crop {
            ensure!(
                x >= 0. && y >= 0. && x < u && y < v && u <= 1. && v <= 1.,
                "Invalid crop region"
            );
        }
        ensure!(
            (self.split_every.is_none() && self.split_parts.is_none()) || self.target == "pdf",
            "Splitting requires a PDF target"
        );
        ensure!(
            !self.merge || self.target == "pdf",
            "Merging requires a PDF target"
        );
        if let Some(frames) = &self.frames {
            frames.validate(&self.target)?;
        }
        ensure!((1..=16).contains(&self.jobs), "Worker count must be 1–16");
        Ok(())
    }
    fn active(&self) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::Relaxed), "Cancelled");
        Ok(())
    }
}
#[derive(Serialize, Clone, Copy)]
pub struct Preset {
    pub id: &'static str,
    pub target: &'static str,
    pub quality: u8,
    pub width: Option<u32>,
    pub grayscale: bool,
}
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "to-pdf",
        target: "pdf",
        quality: 90,
        width: None,
        grayscale: false,
    },
    Preset {
        id: "to-jpg",
        target: "jpg",
        quality: 90,
        width: None,
        grayscale: false,
    },
    Preset {
        id: "to-png",
        target: "png",
        quality: 100,
        width: None,
        grayscale: false,
    },
    Preset {
        id: "to-webp",
        target: "webp",
        quality: 80,
        width: None,
        grayscale: false,
    },
    Preset {
        id: "web-small",
        target: "webp",
        quality: 78,
        width: Some(1280),
        grayscale: false,
    },
    Preset {
        id: "grayscale",
        target: "png",
        quality: 100,
        width: None,
        grayscale: true,
    },
    Preset {
        id: "to-mp3",
        target: "mp3",
        quality: 85,
        width: None,
        grayscale: false,
    },
    Preset {
        id: "to-mp4",
        target: "mp4",
        quality: 85,
        width: None,
        grayscale: false,
    },
    Preset {
        id: "to-gif",
        target: "gif",
        quality: 85,
        width: Some(480),
        grayscale: false,
    },
    Preset {
        id: "to-zip",
        target: "zip",
        quality: 85,
        width: None,
        grayscale: false,
    },
];
impl Preset {
    pub fn apply(&self, s: &mut Settings) {
        s.target = self.target.into();
        s.quality = self.quality;
        s.width = self.width;
        s.height = None;
        s.grayscale = self.grayscale;
    }
}

pub fn preview(source: &Path, max: u32) -> Result<image::RgbaImage> {
    ensure!(
        catalog::native_image(&detect(source)),
        "Select a supported image"
    );
    let s = Settings {
        width: Some(max),
        height: Some(max),
        ..Settings::default()
    };
    Ok(picture::load(source, &s)?.into_rgba8())
}
pub(crate) const FONT: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");
type Products = Vec<(String, PathBuf)>;
fn plan(source: &Path, to: &str, e: &Engines) -> Result<Route> {
    let from = detect(source);
    catalog::route(&from, to, e).map_err(|tool| {
        if tool.is_empty() {
            anyhow::anyhow!("No conversion from .{from} to .{to}")
        } else {
            if cfg!(windows) {
                anyhow::anyhow!("Missing {tool} for .{from} to .{to}. Open Engines in Rile to download this tool.")
            } else {
                anyhow::anyhow!("Missing {tool} for .{from} to .{to}. Check local engines.")
            }
        }
    })
}
fn convert(inputs: &[PathBuf], work: &Path, s: &Settings, e: &Engines) -> Result<Products> {
    s.active()?;
    let src = &inputs[0];
    let to = s.target.as_str();
    let dst = work.join(format!("output.{to}"));
    let route = plan(src, to, e)?;
    if s.crop.is_some() {
        ensure!(
            matches!(route, Route::Image | Route::ViaPng),
            "Cropping requires an image input and an image or PDF output"
        );
    }
    if s.pages.is_some() {
        ensure!(
            inputs.iter().all(|p| detect(p) == "pdf"),
            "Page selection needs PDF inputs"
        )
    }
    if to == "pdf"
        && (s.merge || s.split_every.is_some() || s.split_parts.is_some() || route == Route::Pdf)
    {
        return pdf::assemble(inputs, work, s, e);
    }
    match route {
        Route::Frames => return frames::extract(src, work, s, e),
        Route::Archive => archive::convert(inputs, &dst, work, s)?,
        Route::Image => picture::convert(src, &dst, s)?,
        Route::Svg => picture::svg_container(src, &dst, to)?,
        Route::Document => document::convert(src, &dst, s)?,
        Route::Table => table::convert(src, &dst, s)?,
        Route::PdfText => {
            let text = pdf::read_text(src, work, s, e)?;
            ensure!(
                !text.trim().is_empty(),
                "No readable PDF text. Render pages and use OCR for scanned documents."
            );
            document::write_text(&text, &dst, s)?
        }
        Route::ViaPng => {
            let png = work.join("normal.png");
            external::magick(src, &png, e, s, true)?;
            picture::convert(&png, &dst, s)?
        }
        Route::RenderPdf => return pdf::render(src, work, s, e),
        Route::ViaTextPdf => {
            let pdf = work.join("document.pdf");
            let temp = Settings {
                target: "pdf".into(),
                ..s.clone()
            };
            if catalog::table(&detect(src)) {
                table::convert(src, &pdf, &temp)?;
            } else {
                document::convert(src, &pdf, &temp)?;
            }
            return pdf::render(&pdf, work, s, e);
        }
        Route::ViaOfficePdf => {
            let out = work.join("office.pdf");
            external::office(src, &out, e, s)?;
            return pdf::render(&out, work, s, e);
        }
        Route::Pdf => unreachable!(),
        other => external::convert(other, src, &dst, e, s)?,
    }
    Ok(vec![(String::new(), dst)])
}
