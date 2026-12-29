use rile::{
    Conflict, Settings,
    batch::{self, Outcome},
    catalog::{self, Engines, detect},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
use tempfile::tempdir;
fn config(t: &str) -> Settings {
    Settings {
        target: t.to_owned(),
        ..Settings::default()
    }
}
fn results(s: Settings, paths: &[PathBuf]) -> Vec<Outcome> {
    batch::run(paths, &s, &Engines::default(), |_, _| {}).unwrap()
}
fn one(s: Settings, p: &Path) -> PathBuf {
    let out = results(s, &[p.to_owned()]);
    assert_eq!(out[0].state, "done", "{out:#?}");
    out[0].outputs[0].clone()
}
fn make_image(path: &Path) {
    image::RgbaImage::from_fn(64, 32, |x, _| {
        image::Rgba([12, 160, 40, if x < 25 { 0 } else { 255 }])
    })
    .save(path)
    .unwrap();
}
#[test]
fn png_webp_jpeg_transform() {
    let tmp = tempdir().unwrap();
    let p = tmp.path().join("photo.PNG");
    make_image(&p);
    let out = one(
        Settings {
            quality: 100,
            ..config("webp")
        },
        &p,
    );
    assert!(
        image::open(out).unwrap().to_rgba8() == image::open(&p).unwrap().to_rgba8(),
        "Lossless WebP changed pixels"
    );
    let jpg = one(
        Settings {
            width: Some(16),
            rotate: 90,
            grayscale: true,
            ..config("jpg")
        },
        &p,
    );
    let img = image::open(jpg).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (16, 32));
    assert!(img.get_pixel(0, 0)[0] > 245);
    let [r, g, b] = img.get_pixel(10, 29).0;
    assert!(r.abs_diff(g) < 4 && b.abs_diff(g) < 4);
}
#[test]
fn every_native_raster_roundtrips() {
    let tmp = tempdir().unwrap();
    let p = tmp.path().join("art.png");
    make_image(&p);
    for ext in catalog::PIXELS {
        let dest = one(config(ext), &p);
        let back = one(config("png"), &dest);
        assert_eq!(image::image_dimensions(back).unwrap(), (64, 32), "{ext}");
    }
}
#[test]
fn svg_gzip_and_render() {
    let tmp = tempdir().unwrap();
    let p = tmp.path().join("shape.svg");
    fs::write(&p,r#"<svg xmlns="http://www.w3.org/2000/svg" width="21" height="13"><circle cx="6" cy="6" r="4"/></svg>"#).unwrap();
    let packed = one(config("svgz"), &p);
    let unpacked = one(config("svg"), &packed);
    assert_eq!(fs::read(&p).unwrap(), fs::read(unpacked).unwrap());
    assert_eq!(
        image::image_dimensions(one(config("png"), &packed)).unwrap(),
        (21, 13)
    );
}
#[test]
fn output_policy_preserves_sources() {
    let tmp = tempdir().unwrap();
    let p = tmp.path().join("file.png");
    make_image(&p);
    let orig = fs::read(&p).unwrap();
    let dst = one(
        Settings {
            conflict: Conflict::Overwrite,
            width: Some(4),
            ..config("png")
        },
        &p,
    );
    assert_eq!(dst.file_name().unwrap(), "file (2).png");
    assert_eq!(fs::read(&p).unwrap(), orig);
    let jpg = one(config("jpg"), &p);
    assert_eq!(one(config("jpg"), &p).file_name().unwrap(), "file (2).jpg");
    let mut s = config("jpg");
    s.conflict = Conflict::Skip;
    assert_eq!(
        results(s.clone(), std::slice::from_ref(&p))[0].state,
        "skipped"
    );
    s.conflict = Conflict::Overwrite;
    s.width = Some(5);
    assert_eq!(one(s, &p), jpg);
    assert_eq!(image::image_dimensions(jpg).unwrap().0, 5);
}
#[test]
fn batch_siblings_and_failures_are_isolated() {
    let tmp = tempdir().unwrap();
    let folder = tmp.path();
    let p = folder.join("good.png");
    make_image(&p);
    let jpg = one(config("jpg"), &p);
    let bad = folder.join("bad.png");
    fs::write(&bad, "this is not a PNG").unwrap();
    fs::write(folder.join("bad.webp"), "keep me").unwrap();
    let mut s = config("webp");
    s.conflict = Conflict::Overwrite;
    let out = results(s, &[p, jpg, bad]);
    assert!(out[0].outputs[0] != out[1].outputs[0]);
    assert!(out[2].failed());
    assert_eq!(
        fs::read_to_string(folder.join("bad.webp")).unwrap(),
        "keep me"
    );
    assert!(!fs::read_dir(folder).unwrap().any(|p| {
        p.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".rile-")
    }))
}
#[test]
fn text_pdf_office_roundtrip() {
    let tmp = tempdir().unwrap();
    let p = tmp.path().join("my notes.txt");
    let text = "Hello & <world>.\nمرحبا بالعالم";
    fs::write(&p, text).unwrap();
    for ext in ["docx", "odt", "pdf"] {
        let dst = one(config(ext), &p);
        let back = one(config("txt"), &dst);
        let read = fs::read_to_string(back).unwrap();
        assert!(read.contains("Hello & <world>."), "{ext} {read:?}");
        assert!(read.contains("مرحبا بالعالم"), "{ext} {read:?}");
    }
    let html = fs::read_to_string(one(config("html"), &p)).unwrap();
    assert!(html.contains("&lt;world&gt;"))
}
#[test]
fn pdf_merge_order_split_and_raster() {
    let tmp = tempdir().unwrap();
    let inputs = ["Mercury", "Venus", "Earth"].map(|name| {
        let path = tmp.path().join(format!("{name}.txt"));
        fs::write(&path, name).unwrap();
        path
    });
    let mut s = config("pdf");
    s.merge = true;
    let pdf = results(s, &inputs)[0].outputs[0].clone();
    assert_eq!(lopdf::Document::load(&pdf).unwrap().get_pages().len(), 3);
    let mut s = config("txt");
    s.pages = Some("1,3 reverse".into());
    let text = fs::read_to_string(one(s, &pdf)).unwrap();
    assert!(text.find("Earth").unwrap() < text.find("Mercury").unwrap());
    assert!(!text.contains("Venus"));
    let s = Settings {
        split_every: Some(2),
        ..config("pdf")
    };
    let out = results(s, std::slice::from_ref(&pdf));
    assert_eq!(out[0].outputs.len(), 2);
    assert_eq!(
        lopdf::Document::load(&out[0].outputs[0])
            .unwrap()
            .get_pages()
            .len(),
        2
    );
    let s = Settings {
        pages: Some("2".into()),
        width: Some(75),
        dpi: 72,
        ..config("png")
    };
    let raster = one(s, &pdf);
    assert_eq!(image::image_dimensions(raster).unwrap().0, 75);
    let s = Settings {
        pages: Some("99".into()),
        ..config("pdf")
    };
    assert!(results(s, &[pdf])[0].failed())
}
#[test]
fn tabular_utf8_delimiters_and_zeroes() {
    let tmp = tempdir().unwrap();
    let csv = tmp.path().join("data.csv");
    fs::write(&csv, "id,name,expr\n001,\"A, B\",=4+5\n002,مصر,ok\n").unwrap();
    let xlsx = one(config("xlsx"), &csv);
    let json = one(config("json"), &xlsx);
    let rows: Value = serde_json::from_slice(&fs::read(&json).unwrap()).unwrap();
    assert_eq!(
        rows,
        json!([{"id":"001","name":"A, B","expr":"=4+5"},{"id":"002","name":"مصر","expr":"ok"}])
    );
    for ext in ["jsonl", "tsv", "yaml"] {
        let out = one(config(ext), &json);
        let back = one(config("json"), &out);
        assert_eq!(
            rows,
            serde_json::from_slice::<Value>(&fs::read(back).unwrap()).unwrap()
        );
    }
}
#[test]
fn reject_duplicate_columns() {
    let tmp = tempdir().unwrap();
    let p = tmp.path().join("bad.csv");
    fs::write(&p, "name,name\nA,B\n").unwrap();
    assert!(results(config("json"), &[p])[0].failed());
}
#[test]
fn repack_folder_and_extract() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("bundle");
    fs::create_dir_all(dir.join("nested")).unwrap();
    fs::write(dir.join("nested/test.txt"), "contents").unwrap();
    let zip = one(config("zip"), &dir);
    let tgz = one(config("tar.gz"), &zip);
    assert_eq!(detect(&tgz), "tar.gz");
    let dest = one(config("extract"), &tgz);
    assert_eq!(
        fs::read_to_string(dest.join("bundle/nested/test.txt")).unwrap(),
        "contents"
    );
}
#[test]
fn portable_archives_preserve_directories_unicode_and_empty_files() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("Rile photos");
    fs::create_dir_all(dir.join("empty")).unwrap();
    fs::create_dir_all(dir.join("nested")).unwrap();
    let bytes = "تجربة Rile ".repeat(16000);
    fs::write(dir.join("nested/مصر.txt"), &bytes).unwrap();
    fs::write(dir.join("zero.txt"), []).unwrap();
    for (ext, other, magic) in [
        ("7z", "rar", &b"7z\xbc\xaf\x27\x1c"[..]),
        ("rar", "7z", &b"Rar!\x1a\x07"[..]),
    ] {
        let archive = one(config(ext), &dir);
        assert!(fs::read(&archive).unwrap().starts_with(magic));
        let repacked = one(config(other), &archive);
        for source in [archive, repacked] {
            let output = one(config("extract"), &source).join("Rile photos");
            assert!(output.join("empty").is_dir());
            assert_eq!(fs::metadata(output.join("zero.txt")).unwrap().len(), 0);
            assert_eq!(
                fs::read_to_string(output.join("nested/مصر.txt")).unwrap(),
                bytes
            );
        }
    }
}

#[test]
fn compress_and_repack_regular_rar5_files() {
    let tmp = tempdir().unwrap();
    let source = tmp.path().join("sample.bin");
    let data = vec![0x5a; 64000];
    fs::write(&source, &data).unwrap();
    let rar = one(config("rar"), &source);
    let bytes = fs::read(&rar).unwrap();
    assert!(bytes.starts_with(b"Rar!\x1a\x07\x01\x00"));
    assert!(bytes.len() < data.len());
    let zip = one(config("zip"), &rar);
    let extracted = one(config("extract"), &zip);
    assert_eq!(fs::read(extracted.join("sample.bin")).unwrap(), data);
}

#[test]
fn unsafe_7z_entries_are_rejected_even_with_windows_separators() {
    let tmp = tempdir().unwrap();
    let source = tmp.path().join("source");
    fs::write(&source, b"Contents").unwrap();
    let archive = tmp.path().join("unsafe.7z");
    for path in ["../escape", r"..\escape", "C:/escape", "aux.txt"] {
        let mut writer = sevenz_rust2::ArchiveWriter::new(File::create(&archive).unwrap()).unwrap();
        let entry = sevenz_rust2::ArchiveEntry::from_path(&source, path.to_owned());
        writer
            .push_archive_entry(entry, Some(File::open(&source).unwrap()))
            .unwrap();
        writer.finish().unwrap();
        let result = &results(config("extract"), std::slice::from_ref(&archive))[0];
        assert!(result.failed(), "{path} was accepted");
        assert!(!tmp.path().join("escape").exists());
    }
}

#[test]
fn broken_archives_do_not_publish_partial_results() {
    let tmp = tempdir().unwrap();
    for ext in ["RAR", "7Z"] {
        let path = tmp.path().join(format!("broken.{ext}"));
        fs::write(&path, b"not an archive").unwrap();
        let result = &results(config("extract"), &[path])[0];
        assert!(result.failed() && result.outputs.is_empty());
        assert!(!tmp.path().join("broken").exists());
    }
}
#[test]
fn malicious_archives_cannot_escape() {
    let tmp = tempdir().unwrap();
    let src = tmp.path().join("danger.zip");
    for path in [
        "../outside",
        "/outside",
        "C:\\outside",
        "NUL",
        "normal/../../outside",
    ] {
        let mut zip = zip::ZipWriter::new(File::create(&src).unwrap());
        zip.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"bad").unwrap();
        zip.finish().unwrap();
        assert!(
            results(config("extract"), std::slice::from_ref(&src))[0].failed(),
            "{path}"
        );
        assert!(!tmp.path().join("outside").exists());
        assert!(!tmp.path().join("danger").exists());
    }
}
#[test]
fn cancelled_and_invalid_configs() {
    let tmp = tempdir().unwrap();
    let p = tmp.path().join("test.png");
    make_image(&p);
    let mut s = config("jpg");
    s.quality = 0;
    assert!(s.check().is_err());
    s.quality = 90;
    s.cancel.store(true, Ordering::Relaxed);
    assert_eq!(results(s, &[p])[0].state, "cancelled");
    assert!(!tmp.path().join("test.jpg").exists());
}
#[test]
fn aliases_and_dependency_gating() {
    assert_eq!(catalog::norm(".JPEG"), "jpg");
    assert_eq!(catalog::norm("YML"), "yaml");
    let e = Engines::default();
    assert_eq!(catalog::route("mp4", "mp3", &e).unwrap_err(), "ffmpeg");
    assert!(catalog::route("pdf", "png", &e).is_ok());
    assert!(e.choices(&["csv".into(), "txt".into()]).contains(&"jpg"));
    assert!(!e.choices(&["png".into(), "wav".into()]).contains(&"jpg"));
    assert!(e.choices(&["csv".into(), "txt".into()]).contains(&"pdf"));
}

#[test]
fn crop_is_relative_and_precedes_rotation() {
    let tmp = tempdir().unwrap();
    let src = tmp.path().join("image.png");
    make_image(&src);
    let mut s = config("png");
    s.crop = Some([0.25, 0., 0.75, 0.5]);
    s.rotate = 90;
    let dest = one(s.clone(), &src);
    assert_eq!(image::image_dimensions(dest).unwrap(), (16, 32));
    assert_eq!(image::image_dimensions(&src).unwrap(), (64, 32));
    s.crop = Some([0., 0.5, 1., 0.1]);
    assert!(s.check().is_err());
}
#[test]
fn split_evenly_and_package_pdf_pages() {
    let tmp = tempdir().unwrap();
    let files = (1..=5)
        .map(|n| {
            let path = tmp.path().join(format!("book-{n}.txt"));
            fs::write(&path, n.to_string()).unwrap();
            path
        })
        .collect::<Vec<_>>();
    let mut s = config("pdf");
    s.merge = true;
    let pdf = results(s, &files)[0].outputs[0].clone();
    let mut s = config("pdf");
    s.split_parts = Some(2);
    let split = results(s.clone(), std::slice::from_ref(&pdf));
    let sizes = split[0]
        .outputs
        .iter()
        .map(|p| lopdf::Document::load(p).unwrap().get_pages().len())
        .collect::<Vec<_>>();
    assert_eq!(sizes, [3, 2]);
    s.zip = true;
    let dest = one(s, &pdf);
    let mut zip = zip::ZipArchive::new(File::open(dest).unwrap()).unwrap();
    assert_eq!(zip.len(), 2);
    assert_eq!(zip.by_index(0).unwrap().name(), "book-1_merged_p1-3.pdf");
    assert_eq!(zip.by_index(1).unwrap().name(), "book-1_merged_p4-5.pdf");
}
#[test]
fn native_book_rtf_and_document_images() {
    let tmp = tempdir().unwrap();
    let src = tmp.path().join("notes.txt");
    fs::write(&src, "One {book}\nصباح الخير\nTwo & three").unwrap();
    let epub = one(config("epub"), &src);
    let mut zip = zip::ZipArchive::new(File::open(&epub).unwrap()).unwrap();
    let first = zip.by_index(0).unwrap();
    assert_eq!(first.name(), "mimetype");
    assert_eq!(first.compression(), zip::CompressionMethod::Stored);
    let read = fs::read_to_string(one(config("txt"), &epub)).unwrap();
    assert!(read.contains("صباح الخير") && read.contains("Two & three"));
    let rtf = fs::read_to_string(one(config("rtf"), &src)).unwrap();
    assert!(rtf.starts_with(r"{\rtf1") && rtf.contains(r"\{book\}") && rtf.contains(r"\u"));
    let docx = one(config("docx"), &src);
    let png = one(config("png"), &docx);
    assert!(image::image_dimensions(png).unwrap().0 > 500);
}
#[test]
fn profiles_are_reusable_and_do_not_restore_destructive_options() {
    use rile::profile::Profile;
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("profile.json");
    let mut profile = Profile::default();
    let mut s = config("webp");
    s.quality = 59;
    s.width = Some(1180);
    s.conflict = Conflict::Overwrite;
    s.cancel.store(true, Ordering::Relaxed);
    s.crop = Some([0., 0., 0.5, 0.5]);
    profile.add("Portfolio", &s).unwrap();
    assert!(profile.add("portfolio", &s).is_err());
    profile.shortcuts.insert("webp".into(), "Portfolio".into());
    profile.history.push(Outcome {
        receipts: vec![],
        source: "sample.jpg".into(),
        outputs: vec!["sample.webp".into()],
        state: "done".into(),
        error: None,
    });
    profile.save(&path).unwrap();
    let p = Profile::load(&path).unwrap();
    let quick = p.quick("webp");
    assert_eq!(quick.width, Some(1180));
    assert_eq!(quick.quality, 59);
    assert_eq!(quick.conflict, Conflict::Number);
    assert!(quick.crop.is_none() && !quick.cancel.load(Ordering::Relaxed));
    assert_eq!(p.history.len(), 1);
    profile.remember = false;
    profile.save(&path).unwrap();
    assert!(Profile::load(&path).unwrap().history.is_empty());
}

#[test]
fn video_requires_a_selection_and_cannot_create_a_silent_still() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("scene.mp4");
    std::fs::write(&source, b"input").unwrap();
    let engines = catalog::Engines([("ffmpeg", temp.path().join("must-not-run"))].into());
    let result = rile::batch::run(
        std::slice::from_ref(&source),
        &config("png"),
        &engines,
        |_, _| {},
    )
    .unwrap();
    assert!(result[0].error.as_ref().unwrap().contains("--frame-at"));
    assert_eq!(std::fs::read(source).unwrap(), b"input");
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn cancelled_extraction_reaps_the_encoder_and_cleans_up() {
    use std::{
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };
    let temp = tempdir().unwrap();
    let source = temp.path().join("scene.mp4");
    std::fs::write(&source, b"input").unwrap();
    let dest = temp.path().join("converted");
    let program = temp.path().join("encoder");
    std::fs::write(
        &program,
        "#!/bin/sh\nprintf image > frame_000001.png\nexec sleep 8\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let engines = catalog::Engines([("ffmpeg", program)].into());
    let options = Settings {
        frames: Some(rile::frames::Options {
            mode: rile::frames::Mode::All,
            ..Default::default()
        }),
        output: Some(dest.clone()),
        ..config("png")
    };
    let flag = options.cancel.clone();
    let folder = dest.clone();
    let cancel = std::thread::spawn(move || {
        let start = Instant::now();
        while !walkdir::WalkDir::new(&folder)
            .into_iter()
            .flatten()
            .any(|entry| entry.file_name() == "frame_000001.png")
        {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let result =
        rile::batch::run(std::slice::from_ref(&source), &options, &engines, |_, _| {}).unwrap();
    cancel.join().unwrap();
    assert_eq!(result[0].state, "cancelled");
    assert_eq!(std::fs::read_dir(dest).unwrap().count(), 0);
    assert_eq!(std::fs::read(source).unwrap(), b"input");
}
