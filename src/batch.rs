use crate::{
    Conflict, Settings,
    catalog::{self, Engines, PACK, detect},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome {
    pub source: PathBuf,
    pub state: String,
    pub outputs: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub receipts: Vec<Option<crate::receipt::Receipt>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
impl Outcome {
    fn failure(src: &Path, err: anyhow::Error, cancelled: bool) -> Self {
        Self {
            source: src.to_owned(),
            state: if cancelled { "cancelled" } else { "failed" }.into(),
            outputs: vec![],
            receipts: vec![],
            error: Some(format!("{err:#}")),
        }
    }
    pub fn failed(&self) -> bool {
        self.error.is_some()
    }
}

pub fn expand(args: &[PathBuf], recursive: bool, s: &Settings) -> Result<Vec<PathBuf>> {
    let mut out = vec![];
    let mut seen = HashSet::new();
    let mut add = |p: PathBuf| -> Result<()> {
        let p = dunce::canonicalize(&p).with_context(|| format!("Cannot find {}", p.display()))?;
        if seen.insert(p.clone()) {
            out.push(p)
        }
        Ok(())
    };
    for arg in args {
        let mut list = vec![];
        let pattern = arg.to_string_lossy();
        if !arg.exists() && pattern.contains(['*', '?', '[']) {
            for entry in glob::glob(&pattern)? {
                list.push(entry?)
            }
            ensure!(!list.is_empty(), "No files match {pattern}");
        } else {
            list.push(arg.clone())
        }
        for p in list {
            ensure!(p.exists(), "Missing input {}", p.display());
            if p.is_dir() && !PACK.contains(&s.target.as_str()) {
                let root = p.canonicalize()?;
                let exclude = s
                    .output
                    .as_ref()
                    .and_then(|p| p.canonicalize().ok())
                    .filter(|p| p.starts_with(&root) && p != &root);
                for entry in WalkDir::new(root)
                    .sort_by_file_name()
                    .max_depth(if recursive { usize::MAX } else { 1 })
                    .into_iter()
                    .filter_entry(|d| Some(d.path()) != exclude.as_deref())
                {
                    let f = entry?;
                    if f.file_type().is_file() && catalog::category(&detect(f.path())) != "other" {
                        add(f.into_path())?
                    }
                }
            } else {
                ensure!(p.is_file() || p.is_dir(), "Not a regular file or directory");
                add(p)?;
            }
        }
    }
    Ok(out)
}
pub(crate) fn job_count(paths: &[PathBuf], s: &Settings) -> usize {
    if s.merge || PACK.contains(&s.target.as_str()) {
        paths.len().min(1)
    } else {
        paths.len()
    }
}
fn groups(paths: &[PathBuf], s: &Settings) -> Vec<Vec<PathBuf>> {
    if job_count(paths, s) == 1 {
        return vec![paths.to_vec()];
    }
    paths.iter().map(|p| vec![p.to_owned()]).collect()
}
fn stem(p: &Path) -> String {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    if p.is_dir() {
        name.into_owned()
    } else if name.to_ascii_lowercase().ends_with(".tar.gz") {
        name[..name.len() - 7].to_string()
    } else {
        p.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}
fn key(p: &Path) -> PathBuf {
    let path = p.canonicalize().unwrap_or_else(|_| p.to_owned());
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path
    }
}
struct Names {
    protected: HashSet<PathBuf>,
}
impl Names {
    fn choose(
        &self,
        folder: &Path,
        base: &str,
        to: &str,
        conflict: Conflict,
    ) -> Result<Option<PathBuf>> {
        let ext = if to == "extract" {
            String::new()
        } else {
            format!(".{to}")
        };
        ensure!(
            !base.is_empty() && base != "." && base != "..",
            "Invalid output name"
        );
        for i in 1..=1_000_000 {
            let name = if i == 1 {
                format!("{base}{ext}")
            } else {
                format!("{base} ({i}){ext}")
            };
            let dst = folder.join(name);
            if self.protected.contains(&key(&dst)) {
                continue;
            }
            match fs::symlink_metadata(&dst) {
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Some(dst)),
                Err(err) => return Err(err.into()),
                Ok(meta) if i == 1 => {
                    if conflict == Conflict::Skip {
                        return Ok(None);
                    }
                    if conflict == Conflict::Overwrite && meta.is_file() && to != "extract" {
                        return Ok(Some(dst));
                    }
                }
                _ => {}
            }
        }
        bail!("Too many copies of {base}")
    }
}

fn execute(inputs: &[PathBuf], s: &Settings, e: &Engines, names: &Mutex<Names>) -> Result<Outcome> {
    let src = &inputs[0];
    s.active()?;
    let folder = s
        .output
        .as_deref()
        .or_else(|| src.parent())
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(folder).with_context(|| format!("Cannot create {}", folder.display()))?;
    let folder = dunce::canonicalize(folder)?;
    let mut base = stem(src);
    if inputs.len() > 1 {
        base.push_str(if s.merge { "_merged" } else { "_archive" })
    }
    let mut result = Outcome {
        source: src.to_owned(),
        state: "skipped".into(),
        outputs: vec![],
        receipts: vec![],
        error: None,
    };
    let sequence = s
        .frames
        .as_ref()
        .is_some_and(|o| o.mode != crate::frames::Mode::Single)
        && catalog::category(&detect(src)) == "video";
    let extension = if s.zip {
        "zip"
    } else if sequence {
        "extract"
    } else {
        &s.target
    };
    if s.conflict == Conflict::Skip
        && !sequence
        && s.split_every.is_none()
        && s.split_parts.is_none()
        && !matches!(
            crate::plan(src, &s.target, e)?,
            catalog::Route::RenderPdf | catalog::Route::ViaOfficePdf | catalog::Route::ViaTextPdf
        )
        && names
            .lock()
            .unwrap()
            .choose(&folder, &base, extension, s.conflict)?
            .is_none()
    {
        return Ok(result);
    }
    let scratch = tempfile::Builder::new()
        .prefix(".rile-")
        .tempdir_in(&folder)?;
    let mut products = crate::convert(inputs, scratch.path(), s, e)?;
    for (_, path) in &products {
        let meta = path.symlink_metadata()?;
        ensure!(
            (meta.is_file() && meta.len() > 0)
                || (meta.is_dir() && path.read_dir()?.next().transpose()?.is_some()),
            "Converter produced an empty output"
        );
    }
    if s.zip && !products.is_empty() {
        let package = scratch.path().join("results.zip");
        if sequence {
            crate::archive::convert(
                &[products[0].1.clone()],
                &package,
                scratch.path(),
                &Settings {
                    target: "zip".into(),
                    ..s.clone()
                },
            )?;
        } else {
            crate::archive::wrap(&package, &base, &products, s)?;
        }
        products = vec![(String::new(), package)];
    }
    ensure!(!products.is_empty(), "Converter produced no files");
    s.active()?;
    // Record identity in the private staging folder. A replacement at the
    // destination after publication can never acquire the original receipt.
    for (_, path) in &products {
        if s.keep_dates && path.is_file() {
            fs::OpenOptions::new()
                .write(true)
                .open(path)?
                .set_modified(src.metadata()?.modified()?)?;
        }
    }
    let mut receipts = products
        .iter()
        .map(|(_, p)| {
            if s.track_outputs {
                crate::receipt::Receipt::record(p, s).ok()
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .into_iter();
    // Complete conversion before exposing any output. Reserving under this lock
    // also prevents two different sources with the same stem replacing each other.
    let mut names = names.lock().unwrap();
    for (suffix, temp) in products {
        s.active()?;
        let receipt = receipts.next().flatten();
        let Some(dst) = names.choose(&folder, &format!("{base}{suffix}"), extension, s.conflict)?
        else {
            continue;
        };
        ensure!(
            temp.is_file() || temp.is_dir(),
            "Converter did not write the expected output"
        );
        s.active()?;
        if temp.is_file() {
            let staged = tempfile::TempPath::try_from_path(temp)?;
            if s.conflict == Conflict::Overwrite {
                staged.persist(&dst).map_err(|e| e.error)?;
            } else {
                staged.persist_noclobber(&dst).map_err(|e| e.error)?;
            }
        } else {
            fs::rename(&temp, &dst)?;
        }
        names.protected.insert(key(&dst));
        if s.track_outputs {
            result.receipts.push(receipt);
        }
        result.outputs.push(dst);
    }
    if !result.outputs.is_empty() {
        result.state = "done".into()
    }
    Ok(result)
}

// Hold the read guard for the lifetime of every foreground, tray and
// watch conversion. An upgrade can take ownership only between batches.
#[cfg(all(feature = "desktop", windows))]
pub(crate) static INSTALLING: std::sync::RwLock<bool> = std::sync::RwLock::new(false);

/// Run conversions concurrently, emitting progress on worker threads. Results
/// returned to the caller retain source order regardless of completion order.
pub fn run(
    paths: &[PathBuf],
    s: &Settings,
    e: &Engines,
    event: impl Fn(usize, &Outcome) + Sync,
) -> Result<Vec<Outcome>> {
    s.check()?;
    #[cfg(all(feature = "desktop", windows))]
    let installing = INSTALLING
        .read()
        .map_err(|_| anyhow::anyhow!("Cannot check update state"))?;
    #[cfg(all(feature = "desktop", windows))]
    ensure!(!*installing, "Rile is restarting for an update");
    if s.frames.is_some() {
        ensure!(
            paths
                .iter()
                .any(|p| catalog::category(&detect(p)) == "video"),
            "Frame options require a video input"
        );
    }
    let tasks = groups(paths, s);
    let names = Mutex::new(Names {
        protected: paths.iter().map(|p| key(p)).collect(),
    });
    let next = AtomicUsize::new(0);
    let results = Mutex::new(vec![None; tasks.len()]);
    std::thread::scope(|scope| {
        for _ in 0..tasks.len().min(s.jobs) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = tasks.get(index) else { break };
                    let tracked = s.progress.enabled().then(|| Settings {
                        progress: s.progress.task(),
                        ..s.clone()
                    });
                    let settings = tracked.as_ref().unwrap_or(s);
                    let outcome = std::panic::catch_unwind(|| execute(job, settings, e, &names))
                        .unwrap_or_else(|_| {
                            Err(anyhow::anyhow!("Converter could not read this input"))
                        })
                        .unwrap_or_else(|err| {
                            Outcome::failure(&job[0], err, s.cancel.load(Ordering::Relaxed))
                        });
                    if !s.cancel.load(Ordering::Relaxed) {
                        settings.progress.finish();
                    }
                    event(index, &outcome);
                    results.lock().unwrap()[index] = Some(outcome);
                    // The tray cancels the whole drop. Do not create history
                    // entries for queued inputs that never began conversion.
                    if tracked.is_some() && s.cancel.load(Ordering::Relaxed) {
                        break;
                    }
                }
            });
        }
    });
    Ok(results
        .into_inner()
        .unwrap()
        .into_iter()
        .flatten()
        .collect())
}
