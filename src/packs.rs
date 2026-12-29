//! Optional first-party release packs. The offline setup contains the trusted
//! sizes and hashes. No network request is made during discovery or startup.
#[cfg(windows)]
pub(crate) mod http;

use crate::{Settings, archive, catalog};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

#[derive(Clone, Deserialize)]
pub struct Pack {
    pub bytes: u64,
    pub sha256: String,
}

pub type Index = BTreeMap<String, Pack>;

#[derive(Clone, Copy)]
pub enum Progress {
    Receiving(u64),
    Unpacking,
}

fn root() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe
        .parent()
        .context("Missing app directory")?
        .join("engines"))
}

fn entry(id: &str) -> Result<&'static str> {
    catalog::PORTABLE
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, path)| *path)
        .context("Unknown Rile engine")
}

pub fn index() -> Result<Index> {
    let json = fs::read(root()?.join("packs.json"))
        .context("Run Rile Setup to restore the engine list")?;
    let packs: Index = serde_json::from_slice(&json)?;
    ensure!(
        packs.len() == catalog::PORTABLE.len()
            && packs.iter().all(|(id, p)| {
                entry(id).is_ok()
                    && (1..=1_073_741_824).contains(&p.bytes)
                    && p.sha256.len() == 64
                    && p.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            }),
        "Invalid engine list. Run Rile Setup again."
    );
    Ok(packs)
}

// The seven engine builds are unchanged since 0.4.1. Keep the same
// immutable assets across app updates, including offline imports.
pub const PACK_VERSION: &str = "0.4.1";

pub fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    cfg!(windows) && *ENABLED.get_or_init(|| index().is_ok())
}

pub fn missing(paths: &[PathBuf], to: &str, engines: &catalog::Engines) -> Vec<&'static str> {
    let mut needed = Vec::new();
    for file in paths {
        if let Err(name) = catalog::route(&catalog::detect(file), to, engines)
            && let Some(&(id, _)) = catalog::PORTABLE.iter().find(|(key, _)| *key == name)
            && !needed.contains(&id)
        {
            needed.push(id);
        }
    }
    needed
}

pub fn filename(id: &str) -> String {
    format!("Rile-{PACK_VERSION}-{id}-x64.7z")
}

fn asset(id: &str) -> String {
    format!(
        "/kimo10000/Rile/releases/download/v{}/{}",
        PACK_VERSION,
        filename(id)
    )
}

pub fn url(id: &str) -> String {
    format!("https://github.com{}", asset(id))
}

pub fn install(
    id: &str,
    source: Option<&Path>,
    cancel: Arc<AtomicBool>,
    report: impl FnMut(Progress),
) -> Result<()> {
    let packages = index()?;
    let pack = packages.get(id).context("Unknown Rile engine")?;
    let settings = Settings {
        cancel,
        ..Default::default()
    };
    settings.active()?;
    let reader: Box<dyn Read> = match source {
        Some(path) => Box::new(File::open(path).context("Cannot open engine pack")?),
        #[cfg(windows)]
        None => Box::new(http::open(&asset(id)).context("Cannot download from GitHub")?),
        #[cfg(not(windows))]
        None => anyhow::bail!("Engine downloads are available in the Windows installer"),
    };
    stage(&root()?, id, pack, reader, &settings, report)
}

fn stage(
    dir: &Path,
    id: &str,
    pack: &Pack,
    mut reader: impl Read,
    settings: &Settings,
    mut report: impl FnMut(Progress),
) -> Result<()> {
    let relative = entry(id)?;
    let name = relative.split('/').next().context("Missing engine name")?;
    let dest = dir.join(name);
    ensure!(
        !dest.exists(),
        "This engine folder already exists. Scan again."
    );
    let tmp = tempfile::Builder::new()
        .prefix(".rile-")
        .tempdir_in(dir)
        .context("Cannot write to the Rile engines folder")?;
    let archive = tmp.path().join("pack.7z");
    let mut output = File::create_new(&archive)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 131072];
    let mut received = 0u64;
    loop {
        settings.active()?;
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        received += n as u64;
        ensure!(received <= pack.bytes, "Unexpected engine pack size");
        hash.update(&buffer[..n]);
        output.write_all(&buffer[..n])?;
        report(Progress::Receiving(received));
    }
    drop(output);
    ensure!(
        received == pack.bytes
            && format!("{:x}", hash.finalize()).eq_ignore_ascii_case(&pack.sha256),
        "Verification failed. Download the pack for this version of Rile."
    );
    settings.active()?;
    report(Progress::Unpacking);
    let staging = tmp.path().join("new");
    archive::unpack(&archive, &staging, settings)?;
    ensure!(
        catalog::Engines::packaged(&staging).has(id),
        "The pack is missing a required file"
    );
    // Same-volume rename publishes an entire engine in one operation.
    // Errors or cancellation leave the installed tools untouched.
    settings.active()?;
    fs::rename(staging.join(name), dest).context("Cannot finish installing this engine")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_names_only_and_no_partial_files() -> Result<()> {
        assert!(entry("../ffmpeg").is_err());
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let input = b"data";
        let pack = Pack {
            bytes: 4,
            sha256: "0".repeat(64),
        };
        let s = Settings::default();
        let run = || stage(dir, "ffmpeg", &pack, &input[..], &s, |_| {});
        assert!(run().unwrap_err().to_string().contains("Verification"));
        s.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(run().unwrap_err().to_string().contains("Cancelled"));
        assert_eq!(fs::read_dir(dir)?.count(), 0);
        Ok(())
    }
}
