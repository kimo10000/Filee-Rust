use crate::{FONT, Settings, catalog::detect, pdf};
use anyhow::{Context, Result, ensure};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, codecs::jpeg::JpegEncoder,
    imageops::FilterType,
};
use resvg::{tiny_skia, usvg};
use std::{
    fs::{self, File},
    io::{BufWriter, Read, Write},
    path::Path,
};

fn svg_data(path: &Path) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    let reader: Box<dyn Read> = if detect(path) == "svgz" {
        Box::new(GzDecoder::new(file))
    } else {
        Box::new(file)
    };
    let mut bytes = Vec::new();
    reader.take(32 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 32 * 1024 * 1024, "SVG exceeds 32 MiB");
    Ok(bytes)
}
pub fn svg_container(src: &Path, dst: &Path, to: &str) -> Result<()> {
    let bytes = svg_data(src)?;
    ensure!(
        std::str::from_utf8(&bytes)?.contains("<svg"),
        "Expected an SVG document"
    );
    if to == "svgz" {
        let mut gz = GzEncoder::new(File::create(dst)?, Compression::default());
        gz.write_all(&bytes)?;
        gz.finish()?;
    } else {
        fs::write(dst, &bytes)?
    }
    Ok(())
}
fn check_size(w: u32, h: u32) -> Result<()> {
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 80_000_000,
        "Image dimensions {w} × {h} exceed the 80 megapixel limit"
    );
    Ok(())
}
fn svg(path: &Path) -> Result<DynamicImage> {
    let mut opt = usvg::Options::default();
    opt.image_href_resolver.resolve_string = Box::new(|_, _| None);
    opt.fontdb_mut().load_font_data(FONT.to_vec());
    opt.fontdb_mut().set_sans_serif_family("DejaVu Sans");
    opt.font_family = "DejaVu Sans".into();
    let tree = usvg::Tree::from_data(&svg_data(path)?, &opt)?;
    let size = tree.size().to_int_size();
    let (w, h) = (size.width(), size.height());
    check_size(w, h)?;
    let mut buf = tiny_skia::Pixmap::new(w, h).context("Invalid SVG dimensions")?;
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut buf.as_mut());
    let mut pixels = buf.take();
    // tiny-skia supplies premultiplied alpha. Raster encoders expect straight RGB.
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = p[3] as u16;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = (((*c as u16) * 255 + a / 2) / a).min(255) as u8
            }
        }
    }
    Ok(DynamicImage::ImageRgba8(
        image::RgbaImage::from_raw(w, h, pixels).context("Invalid SVG raster")?,
    ))
}
pub fn load(src: &Path, s: &Settings) -> Result<DynamicImage> {
    let mut img = if matches!(detect(src).as_str(), "svg" | "svgz") {
        svg(src)?
    } else if matches!(detect(src).as_str(), "heic" | "avif") {
        ensure!(
            src.metadata()?.len() <= 256 * 1024 * 1024,
            "HEIF input exceeds 256 MiB"
        );
        let limits = heifer::Options::new()
            .with_max_pixels(80_000_000)
            .with_max_memory_bytes(512 * 1024 * 1024)
            .with_max_threads(2);
        let photo = heifer::decode_srgb_rgba8(&fs::read(src)?, &limits)?;
        check_size(photo.width, photo.height)?;
        DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(photo.width, photo.height, photo.data)
                .context("Invalid HEIF raster")?,
        )
    } else {
        let mut decoder = ImageReader::open(src)?
            .with_guessed_format()?
            .into_decoder()?;
        let (w, h) = decoder.dimensions();
        check_size(w, h)?;
        ensure!(
            decoder.total_bytes() <= 512 * 1024 * 1024,
            "Decoded image exceeds 512 MiB"
        );
        let orient = decoder
            .orientation()
            .unwrap_or(image::metadata::Orientation::NoTransforms);
        let mut img = DynamicImage::from_decoder(decoder)?;
        img.apply_orientation(orient);
        img
    };
    s.active()?;
    if let Some([x, y, u, v]) = s.crop {
        let (w, h) = (img.width() as f32, img.height() as f32);
        let left = (x * w).floor() as u32;
        let top = (y * h).floor() as u32;
        img = img.crop_imm(
            left,
            top,
            (u * w).ceil() as u32 - left,
            (v * h).ceil() as u32 - top,
        );
    }
    img = match s.rotate {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    };
    s.active()?;
    let max = if s.target == "ico" { 256 } else { u32::MAX };
    let (w, h) = (
        s.width.unwrap_or(max).min(max),
        s.height.unwrap_or(max).min(max),
    );
    if img.width() > w || img.height() > h {
        img = img.resize(
            w.min(img.width()),
            h.min(img.height()),
            FilterType::Lanczos3,
        )
    }
    if s.grayscale {
        img = img.grayscale()
    }
    s.active()?;
    Ok(img)
}
pub fn white(img: &DynamicImage) -> image::RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        image::Rgb([r, g, b].map(|v| 255 - (((255 - v) as u16 * a as u16 + 127) / 255) as u8))
    })
}
pub fn convert(src: &Path, dst: &Path, s: &Settings) -> Result<()> {
    let img = load(src, s)?;
    if s.target == "pdf" {
        return pdf::image(&img, dst, s);
    }
    let mut out = BufWriter::new(File::create(dst)?);
    match s.target.as_str() {
        "jpg" => JpegEncoder::new_with_quality(&mut out, s.quality).encode_image(&white(&img))?,
        "heic" => {
            let opts = heifer::EncodeOptions::new()
                .with_quality(s.quality)
                .with_max_threads(2);
            let bytes =
                heifer::encode_rgba8(img.width(), img.height(), img.to_rgba8().as_raw(), &opts)?;
            out.write_all(&bytes)?;
        }
        "avif" => image::ImageEncoder::write_image(
            image::codecs::avif::AvifEncoder::new_with_speed_quality(&mut out, 6, s.quality)
                .with_num_threads(Some(2)),
            img.to_rgba8().as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )?,
        "webp" => {
            let rgba = img.to_rgba8();
            ensure!(
                rgba.width() <= 16383 && rgba.height() <= 16383,
                "WebP dimensions exceed 16383 pixels"
            );
            let encoder = webp::Encoder::from_rgba(&rgba, img.width(), img.height());
            let mut cfg = webp::WebPConfig::new()
                .map_err(|_| anyhow::anyhow!("WebP configuration failed"))?;
            cfg.quality = s.quality as f32;
            cfg.lossless = i32::from(s.quality == 100);
            cfg.exact = 1;
            let buf = encoder
                .encode_advanced(&cfg)
                .map_err(|err| anyhow::anyhow!("WebP encoding failed: {err:?}"))?;
            out.write_all(&buf)?;
        }
        "ppm" | "pgm" => {
            let gray = s.target == "pgm";
            writeln!(
                out,
                "{}\n{} {}\n255",
                if gray { "P5" } else { "P6" },
                img.width(),
                img.height()
            )?;
            if gray {
                out.write_all(&img.to_luma8())?
            } else {
                out.write_all(&white(&img))?
            }
        }
        "pam" => DynamicImage::ImageRgba8(img.to_rgba8()).write_to(&mut out, ImageFormat::Pnm)?,
        "ff" => {
            DynamicImage::ImageRgba16(img.to_rgba16()).write_to(&mut out, ImageFormat::Farbfeld)?
        }
        "hdr" => DynamicImage::ImageRgb32F(img.to_rgb32f()).write_to(&mut out, ImageFormat::Hdr)?,
        "png" | "tiff"
            if matches!(
                img.color(),
                image::ColorType::Rgb32F | image::ColorType::Rgba32F
            ) =>
        {
            DynamicImage::ImageRgba16(img.to_rgba16())
                .write_to(&mut out, ImageFormat::from_path(dst)?)?
        }
        "png" | "tiff" => img.write_to(&mut out, ImageFormat::from_path(dst)?)?,
        _ => DynamicImage::ImageRgba8(img.to_rgba8())
            .write_to(&mut out, ImageFormat::from_path(dst)?)?,
    }
    out.flush()?;
    Ok(())
}
