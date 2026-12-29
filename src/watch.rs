use crate::{
    Settings,
    batch::{self, Outcome},
    catalog::{self, Engines, detect},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant, SystemTime},
};
use walkdir::WalkDir;

// A running watch should gain a newly installed converter without
// resetting its list of settled files or interrupting conversions.
pub(crate) static ENGINE_REVISION: AtomicUsize = AtomicUsize::new(0);

pub struct Watch {
    pub folder: PathBuf,
    pub recursive: bool,
    pub existing: bool,
    pub move_originals: bool,
    pub settle: Duration,
}
#[derive(PartialEq, Eq, Copy, Clone)]
struct Stamp {
    bytes: u64,
    modified: SystemTime,
}
fn stamp(path: &Path) -> Option<Stamp> {
    let m = path.metadata().ok()?;
    Some(Stamp {
        bytes: m.len(),
        modified: m.modified().ok()?,
    })
}
fn ready(path: &Path) -> bool {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(0);
    }
    opts.open(path).is_ok()
}
fn move_source(path: &Path, original_dir: &Path, dest: &Path, expected: Stamp) -> Result<()> {
    ensure!(
        stamp(path) == Some(expected),
        "Source changed while converting, kept in place"
    );
    let parent = dest.parent().context("Missing originals folder")?;
    fs::create_dir_all(parent)?;
    ensure!(
        !original_dir.is_symlink() && parent.canonicalize()?.starts_with(original_dir),
        "Originals directory points outside the archive. Source retained"
    );
    // A hard link is atomic and never clobbers an older original. If creating
    // it fails we leave the source in place, including on unsupported filesystems.
    fs::hard_link(path, dest).context("Could not move original safely. Source retained")?;
    fs::remove_file(path)?;
    Ok(())
}
pub fn run(
    w: &Watch,
    s: &Settings,
    engines: &Engines,
    started: impl Fn(&Path),
    event: impl Fn(&Outcome),
) -> Result<()> {
    run_with_prompt(w, s, engines, started, event, |_, _, _| None)
}

pub fn run_with_prompt(
    w: &Watch,
    s: &Settings,
    engines: &Engines,
    started: impl Fn(&Path),
    event: impl Fn(&Outcome),
    prompt: impl Fn(&Path, &Settings, &Engines) -> Option<Engines>,
) -> Result<()> {
    run_configured(w, s, engines, started, event, prompt, |_, s, _| {
        Some(s.clone())
    })
}
pub(crate) fn run_configured(
    w: &Watch,
    s: &Settings,
    engines: &Engines,
    started: impl Fn(&Path),
    event: impl Fn(&Outcome),
    prompt: impl Fn(&Path, &Settings, &Engines) -> Option<Engines>,
    configure: impl Fn(&Path, &Settings, &Engines) -> Option<Settings>,
) -> Result<()> {
    s.check()?;
    ensure!(!s.merge, "Watch converts one file at a time");
    let root = w.folder.canonicalize()?;
    ensure!(root.is_dir(), "Watch expects a folder");
    let output = s.output.clone().unwrap_or_else(|| root.join("converted"));
    fs::create_dir_all(&output)?;
    let output = output.canonicalize()?;
    let originals = root.join("originals");
    ensure!(
        !root.starts_with(&output),
        "Watch output must differ from the input and cannot contain it"
    );
    if w.move_originals {
        ensure!(
            !originals.is_symlink(),
            "Originals folder may not be a link"
        );
        ensure!(
            !output.starts_with(&originals),
            "Choose an output outside originals"
        );
    }
    let mut known: HashMap<PathBuf, (Stamp, Option<Instant>)> = HashMap::new();
    let mut initial = true;
    let mut revision = ENGINE_REVISION.load(Ordering::Relaxed);
    let mut active = engines.clone();
    while !s.cancel.load(Ordering::Relaxed) {
        let next = ENGINE_REVISION.load(Ordering::Relaxed);
        if revision != next {
            active = Engines::discover();
            revision = next;
        }
        let engines = &active;
        let mut current = HashMap::new();
        for entry in WalkDir::new(&root)
            .max_depth(if w.recursive { usize::MAX } else { 1 })
            .into_iter()
            .filter_entry(|f| {
                f.path() != output
                    && f.path() != originals
                    && !f.file_name().to_string_lossy().starts_with(".rile-")
            })
        {
            let item = entry?;
            if !item.file_type().is_file() {
                continue;
            }
            let p = item.path();
            let from = detect(p);
            if matches!(
                from.as_str(),
                "part" | "tmp" | "temp" | "partial" | "download" | "crdownload" | "filepart"
            ) || p
                .file_name()
                .is_some_and(|x| x.to_string_lossy().starts_with("~$"))
                || catalog::route(&from, &s.target, engines).is_err_and(|id| id.is_empty())
            {
                continue;
            }
            let Some(now) = stamp(p) else { continue };
            let mut since = match known.remove(p) {
                Some((old, at)) if old == now => at,
                _ if initial && !w.existing && !w.move_originals => None,
                _ => Some(Instant::now()),
            };
            if since.is_some_and(|t| t.elapsed() >= w.settle) && ready(p) {
                if s.cancel.load(Ordering::Relaxed) {
                    break;
                }
                let refreshed;
                let engines = if catalog::route(&from, &s.target, engines).is_err() {
                    let Some(tools) = prompt(p, s, engines) else {
                        current.insert(p.to_owned(), (now, None));
                        continue;
                    };
                    if stamp(p) != Some(now) || !ready(p) {
                        current.insert(p.to_owned(), (now, Some(Instant::now())));
                        continue;
                    }
                    refreshed = tools;
                    &refreshed
                } else {
                    engines
                };
                let rel = p.strip_prefix(&root)?;
                let out = output.join(rel.parent().context("Missing source parent")?);
                fs::create_dir_all(&out)?;
                ensure!(
                    out.canonicalize()?.starts_with(&output),
                    "Output link leaves destination"
                );
                let options = Settings {
                    output: Some(out),
                    ..s.clone()
                };
                let options =
                    if catalog::frame_target(&s.target) && catalog::category(&from) == "video" {
                        let Some(configured) = configure(p, &options, engines) else {
                            current.insert(p.to_owned(), (now, None));
                            continue;
                        };
                        if stamp(p) != Some(now) || !ready(p) {
                            current.insert(p.to_owned(), (now, Some(Instant::now())));
                            continue;
                        }
                        configured
                    } else {
                        options
                    };
                let mut result =
                    batch::run(&[p.to_owned()], &options, engines, |_, _| {})?.remove(0);
                if w.move_originals
                    && result.state == "done"
                    && let Err(err) = move_source(p, &originals, &originals.join(rel), now)
                {
                    result.error = Some(format!("{err:#}"));
                    result.state = "failed".into();
                }
                event(&result);
                since = None;
            }
            current.insert(p.to_owned(), (now, since));
        }
        known = current;
        if initial {
            started(&output);
            initial = false
        }
        thread::sleep(Duration::from_millis(300));
    }
    Ok(())
}
