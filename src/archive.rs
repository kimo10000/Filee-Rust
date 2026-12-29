//! Rile never extracts directly into an existing directory. Links and
//! special files are rejected, and we count actual bytes while copying.
mod extended;
use crate::{
    Settings,
    catalog::{ARCHIVES, detect},
};
use anyhow::{Context, Result, ensure};
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};
use walkdir::WalkDir;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const LIMIT: u64 = 4 * 1024 * 1024 * 1024;
const ENTRIES: usize = 50_000;

fn valid(path: &Path) -> Result<()> {
    ensure!(
        !path.as_os_str().is_empty() && !path.is_absolute(),
        "Unsafe archive path"
    );
    for part in path.components() {
        if part == Component::CurDir {
            continue;
        }
        let Component::Normal(name) = part else {
            anyhow::bail!("Unsafe archive entry: {}", path.display())
        };
        let name = name.to_string_lossy();
        ensure!(
            !name.contains(['\\', ':', '\0']) && !name.ends_with([' ', '.']),
            "Unsafe archive entry: {}",
            path.display()
        );
        let reserved = name.split('.').next().unwrap_or("").to_ascii_uppercase();
        ensure!(
            !matches!(
                reserved.as_str(),
                "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
            ) && !(reserved.len() == 4
                && (reserved.starts_with("LPT") || reserved.starts_with("COM"))
                && reserved.as_bytes()[3].is_ascii_digit()),
            "Reserved name in archive"
        );
    }
    Ok(())
}
fn copy(
    mut input: impl Read,
    mut output: impl Write,
    budget: &mut u64,
    s: &Settings,
) -> Result<()> {
    let mut buffer = [0; 65536];
    loop {
        s.active()?;
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        *budget = budget
            .checked_sub(n as u64)
            .context("Unpacked data exceeds 4 GiB")?;
        output.write_all(&buffer[..n])?;
    }
    Ok(())
}
fn unpack_one(
    root: &Path,
    path: &Path,
    dir: bool,
    reader: impl Read,
    left: &mut u64,
    s: &Settings,
) -> Result<()> {
    valid(path)?;
    let dst = root.join(path);
    if dir {
        fs::create_dir_all(&dst)?
    } else {
        fs::create_dir_all(dst.parent().context("Missing folder")?)?;
        copy(reader, File::create_new(dst)?, left, s)?;
    }
    Ok(())
}
pub(crate) fn unpack(src: &Path, root: &Path, s: &Settings) -> Result<()> {
    fs::create_dir(root)?;
    let mut left = LIMIT;
    let file = File::open(src)?;
    let kind = detect(src);
    match kind.as_str() {
        "7z" => extended::read_7z(file, root, s)?,
        "rar" => extended::read_rar(src, root, s)?,
        "gz" => unpack_one(
            root,
            Path::new(src.file_stem().context("Missing stem")?),
            false,
            MultiGzDecoder::new(file),
            &mut left,
            s,
        )?,
        "tar" | "tar.gz" => {
            let stream: Box<dyn Read> = if kind == "tar" {
                Box::new(file)
            } else {
                Box::new(MultiGzDecoder::new(file))
            };
            let mut archive = tar::Archive::new(stream);
            for (n, item) in archive.entries()?.enumerate() {
                ensure!(n < ENTRIES, "Archive has too many entries");
                let item = item?;
                let entry = item.header().entry_type();
                ensure!(
                    entry.is_file() || entry.is_dir(),
                    "Archive links and special files are unsupported"
                );
                let name = item.path()?.into_owned();
                unpack_one(root, &name, entry.is_dir(), item, &mut left, s)?;
            }
        }
        _ => {
            let mut zip = ZipArchive::new(file)?;
            ensure!(zip.len() <= ENTRIES, "Archive has too many entries");
            for n in 0..zip.len() {
                let item = zip.by_index(n)?;
                ensure!(!item.is_symlink(), "Archive links are unsupported");
                let name = PathBuf::from(item.name());
                unpack_one(root, &name, item.is_dir(), item, &mut left, s)?;
            }
        }
    }
    Ok(())
}
type Files = Vec<(PathBuf, PathBuf)>;
fn scan(inputs: &[PathBuf], work: &Path, strip_top: bool, s: &Settings) -> Result<Files> {
    let mut list = vec![];
    let mut seen = HashSet::new();
    for path in inputs {
        let base = if strip_top {
            path.as_path()
        } else {
            path.parent().context("Cannot archive a filesystem root")?
        };
        for entry in WalkDir::new(path)
            .sort_by_file_name()
            .follow_links(false)
            .into_iter()
            .filter_entry(|f| {
                f.path() != work && !f.file_name().to_string_lossy().starts_with(".rile-")
            })
        {
            s.active()?;
            let entry = entry?;
            if entry.file_type().is_symlink() {
                continue;
            }
            ensure!(
                entry.file_type().is_file() || entry.file_type().is_dir(),
                "Cannot pack a special file"
            );
            let name = entry.path().strip_prefix(base)?.to_path_buf();
            if name.as_os_str().is_empty() {
                continue;
            }
            valid(&name)?;
            ensure!(
                seen.insert(name.clone()),
                "Duplicate archive name: {}",
                name.display()
            );
            ensure!(list.len() < ENTRIES, "Too many files to archive");
            list.push((entry.into_path(), name))
        }
    }
    Ok(list)
}
fn tar<W: Write>(out: W, files: &Files, s: &Settings) -> Result<W> {
    let mut builder = tar::Builder::new(out);
    builder.follow_symlinks(false);
    for (p, name) in files {
        s.active()?;
        builder.append_path_with_name(p, name)?
    }
    Ok(builder.into_inner()?)
}
pub fn convert(inputs: &[PathBuf], dst: &Path, work: &Path, s: &Settings) -> Result<()> {
    let first = &inputs[0];
    let from = detect(first);
    let to = s.target.as_str();
    if to == "extract" {
        return unpack(first, dst, s);
    }
    if to == "gz" {
        let mut gz = GzEncoder::new(File::create(dst)?, Compression::default());
        let mut left = u64::MAX;
        copy(File::open(first)?, &mut gz, &mut left, s)?;
        gz.finish()?;
        return Ok(());
    }
    let list = if inputs.len() == 1 && ARCHIVES.contains(&from.as_str()) && from != to {
        let unpacked = work.join("contents");
        unpack(first, &unpacked, s)?;
        scan(&[unpacked], work, true, s)?
    } else {
        scan(inputs, work, false, s)?
    };
    if to == "rar" {
        return extended::write_rar(dst, &list, s);
    }
    let out = File::create(dst)?;
    match to {
        "7z" => extended::write_7z(out, &list, s)?,
        "tar" => {
            tar(out, &list, s)?;
        }
        "tar.gz" => {
            tar(GzEncoder::new(out, Compression::default()), &list, s)?.finish()?;
        }
        _ => {
            let mut zip = ZipWriter::new(out);
            let opts = SimpleFileOptions::default();
            let mut total = u64::MAX;
            for (p, name) in list {
                s.active()?;
                let filename = extended::name(&name)?;
                if p.is_dir() {
                    zip.add_directory(filename, opts)?
                } else {
                    zip.start_file(
                        filename,
                        opts.large_file(p.metadata()?.len() >= u32::MAX as u64),
                    )?;
                    copy(File::open(p)?, &mut zip, &mut total, s)?
                }
            }
            zip.finish()?;
        }
    }
    Ok(())
}
pub fn wrap(path: &Path, stem: &str, files: &crate::Products, s: &Settings) -> Result<()> {
    let mut out = ZipWriter::new(File::create(path)?);
    for (suffix, file) in files {
        let name = format!("{stem}{suffix}.{}", s.target);
        valid(Path::new(&name))?;
        out.start_file(name, SimpleFileOptions::default())?;
        let mut budget = u64::MAX;
        copy(File::open(file)?, &mut out, &mut budget, s)?;
    }
    out.finish()?;
    Ok(())
}
