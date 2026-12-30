use super::{ENTRIES, Files, LIMIT, Member, Settings, unpack_one, valid};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

const DICT_BYTES: u64 = 256 * 1024 * 1024;

pub(super) fn name(path: &Path) -> Result<String> {
    Ok(path
        .to_str()
        .context("Archive paths must be UTF-8")?
        .replace('\\', "/"))
}

pub(super) fn write_7z(out: File, files: &Files, s: &Settings) -> Result<()> {
    let mut writer = sevenz_rust2::ArchiveWriter::new(out)?;
    for (i, (path, relative)) in files.iter().enumerate() {
        s.active()?;
        let entry = sevenz_rust2::ArchiveEntry::from_path(path, name(relative)?);
        let input = if entry.is_directory {
            None
        } else {
            Some(Member::new(
                File::open(path)?,
                s,
                i,
                files.len(),
                entry.size,
            ))
        };
        writer.push_archive_entry(entry, input)?;
        s.progress.report(i as u64 + 1, files.len() as u64);
    }
    writer.finish()?;
    Ok(())
}

pub(super) fn write_rar(dst: &Path, files: &Files, s: &Settings) -> Result<()> {
    // Some libarchive readers reject RAR5 entries with a zero-length data block.
    // Use stored RAR4 for a set containing an empty file, preserving that file
    // and its siblings even on those readers. Empty directories work in RAR5.
    let mut options = rar_rs::WriterOptions::new().with_cancel(s.cancel.clone());
    let mut member = rar_rs::EntryWriteOptions::new();
    for (path, _) in files {
        s.active()?;
        let meta = path.metadata()?;
        if meta.is_file() && meta.len() == 0 {
            options = options.compression(rar_rs::ArchiveVersion::V29);
            member = member.compression_level(rar_rs::CompressionLevel::STORE);
            break;
        }
    }
    let mut writer = rar_rs::ArchiveWriter::create_with(dst, options)?;
    for (i, (path, relative)) in files.iter().enumerate() {
        s.active()?;
        let key = name(relative)?;
        if path.is_dir() {
            writer.add_directory_as(path, &key)?;
        } else {
            writer.add_path_as_with(path, &key, member)?;
        }
        s.progress.report(i as u64 + 1, files.len() as u64);
    }
    writer.finish()?;
    Ok(())
}

fn read_7z_member(
    root: &Path,
    entry: &sevenz_rust2::ArchiveEntry,
    reader: &mut dyn Read,
    left: &mut u64,
    s: &Settings,
) -> Result<()> {
    s.active()?;
    // Reject Windows reparse points, Unix links/special files and deletion markers.
    let attrs = entry.windows_attributes;
    ensure!(
        !entry.is_anti_item
            && attrs & 0x400 == 0
            && matches!((attrs >> 16) & 0o170000, 0 | 0o100000 | 0o040000),
        "Archive links and special files are unsupported"
    );
    ensure!(entry.size <= *left, "Unpacked data exceeds 4 GiB");
    unpack_one(
        root,
        Path::new(&entry.name.replace('\\', "/")),
        entry.is_directory,
        reader,
        left,
        s,
    )
}

pub(super) fn read_7z(file: File, root: &Path, s: &Settings) -> Result<()> {
    let mut archive = sevenz_rust2::ArchiveReader::new_with_memory_limit(
        file,
        sevenz_rust2::Password::empty(),
        (DICT_BYTES / 1024) as usize,
    )?;
    ensure!(
        archive.archive().files.len() <= ENTRIES,
        "Archive has too many entries"
    );
    let mut left = LIMIT;
    let count = archive.archive().files.len();
    let mut index = 0;
    archive.for_each_entries(|entry, reader| {
        let mut member = Member::new(reader, s, index, count, entry.size);
        read_7z_member(root, entry, &mut member, &mut left, s).map_err(std::io::Error::other)?;
        index += 1;
        s.progress.report(index as u64, count as u64);
        Ok(true)
    })?;
    Ok(())
}

pub(super) fn read_rar(src: &Path, root: &Path, s: &Settings) -> Result<()> {
    let mut archive = rar_rs::ArchiveReader::open(src)?;
    ensure!(
        archive.entries().len() <= ENTRIES,
        "Archive has too many entries"
    );
    let ids = archive.entries().map(|e| e.id()).collect::<Vec<_>>();
    let mut left = LIMIT;
    for (i, &id) in ids.iter().enumerate() {
        s.active()?;
        s.progress.report(i as u64, ids.len() as u64);
        let entry = archive.entry(id)?;
        let regular = if entry.host_os() == 1 {
            matches!(entry.attributes() & 0o170000, 0 | 0o040000 | 0o100000)
        } else {
            entry.attributes() & 0x400 == 0
        };
        ensure!(
            regular && !entry.is_redirect(),
            "Archive links and special files are unsupported"
        );
        ensure!(
            !entry.damaged() && !entry.is_encrypted(),
            "Damaged or encrypted RAR entry"
        );
        ensure!(entry.unpacked_size() <= left, "Unpacked data exceeds 4 GiB");
        let relative = entry.name().replace('\\', "/");
        valid(Path::new(&relative))?;
        let path = root.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(path)?;
            continue;
        }
        fs::create_dir_all(path.parent().context("Missing folder")?)?;
        let options = rar_rs::ReadOptions::new()
            .max_unpacked_bytes(Some(left))
            .max_total_unpacked_bytes(Some(LIMIT))
            .max_dict_size(Some(DICT_BYTES))
            .with_cancel(s.cancel.clone());
        let copied = archive.copy_entry_to_with(id, &mut File::create_new(path)?, options)?;
        left = left
            .checked_sub(copied)
            .context("Unpacked data exceeds 4 GiB")?;
    }
    Ok(())
}
