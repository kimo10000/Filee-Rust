use filee_rs::{
    Settings,
    catalog::Engines,
    watch::{self, Watch},
};
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
    sync::{atomic::Ordering, mpsc},
    time::Duration,
};
use tempfile::tempdir;

fn call(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_filee"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}
fn parse(out: &Output, code: i32) -> Value {
    assert_eq!(
        out.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
#[test]
fn cli_errors_have_one_json_document() {
    let tmp = tempdir().unwrap();
    let check = |args: &[&str], code| parse(&call(tmp.path(), args), code);
    assert_eq!(
        check(&["convert", "missing.png", "-t", "jpg", "--json"], 2)["errorKey"],
        "cli.not_found"
    );
    assert_eq!(
        check(&["convert", ".", "-t", "xyz", "--json"], 2)["errorKey"],
        "cli.unknown_format"
    );
    assert_eq!(
        check(&["convert", ".", "-t", "jpg", "--json"], 3)["errorKey"],
        "cli.no_files"
    );
    assert_eq!(
        check(&["convert", ".", "--json"], 2)["errorKey"],
        "cli.usage"
    );
    fs::write(tmp.path().join("bad.png"), "bad").unwrap();
    assert_eq!(
        check(&["convert", "bad.png", "-t", "jpg", "--json"], 1)["failed"],
        1
    );
}
#[test]
fn cli_aliases_preset_and_globs() {
    let tmp = tempdir().unwrap();
    let path = tmp.path();
    fs::write(path.join("a note.txt"), "alpha").unwrap();
    fs::write(path.join("second.txt"), "beta").unwrap();
    let data = call(
        path,
        &[
            "convert",
            "*.txt",
            "-p",
            "to-pdf",
            "-o",
            "converted",
            "--json",
        ],
    );
    let report = parse(&data, 0);
    assert_eq!(report["converted"], 2);
    assert!(path.join("converted/a note.pdf").exists());
    assert!(path.join("converted/second.pdf").exists());
    let lines = String::from_utf8(data.stderr).unwrap();
    assert_eq!(lines.lines().count(), 2);
    assert_eq!(
        parse(&call(path, &["formats", ".JPEG", "--json"]), 0)["id"],
        "jpg"
    );
    assert!(parse(&call(path, &["engines", "--json"]), 0)["engines"].is_array());
    assert!(parse(&call(path, &["presets", "--json"]), 0)["presets"].is_array());
}
#[test]
fn watch_new_files_and_ignore_output_tree() {
    let tmp = tempdir().unwrap();
    let folder = tmp.path().to_path_buf();
    fs::write(folder.join("initial.txt"), "earlier").unwrap();
    fs::create_dir(folder.join("sub")).unwrap();
    let w = Watch {
        folder: folder.clone(),
        existing: false,
        recursive: true,
        move_originals: false,
        settle: Duration::from_millis(150),
    };
    let s = Settings {
        target: "pdf".into(),
        ..Default::default()
    };
    let flag = s.cancel.clone();
    let (started_tx, started_rx) = mpsc::channel();
    let (tx, rx) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        watch::run(
            &w,
            &s,
            &Engines::default(),
            |_| started_tx.send(()).unwrap(),
            |o| tx.send(o.clone()).unwrap(),
        )
    });
    started_rx.recv_timeout(Duration::from_secs(8)).unwrap();
    fs::write(folder.join("sub/new.txt"), "new").unwrap();
    let out = rx.recv_timeout(Duration::from_secs(8)).unwrap();
    assert_eq!(out.state, "done");
    assert!(folder.join("converted/sub/new.pdf").exists());
    assert!(!folder.join("converted/initial.pdf").exists());
    assert!(rx.recv_timeout(Duration::from_secs(1)).is_err());
    flag.store(true, Ordering::Relaxed);
    thread.join().unwrap().unwrap();
}
#[test]
fn watch_refuses_loop() {
    let tmp = tempdir().unwrap();
    let folder = tmp.path().to_owned();
    let w = Watch {
        folder: folder.clone(),
        existing: true,
        recursive: true,
        move_originals: false,
        settle: Duration::ZERO,
    };
    let s = Settings {
        target: "jpg".into(),
        output: Some(folder),
        ..Default::default()
    };
    assert!(watch::run(&w, &s, &Engines::default(), |_| {}, |_| {}).is_err());
}
