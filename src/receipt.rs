//! History is a list of locations, not permission to delete whatever is there.
//! Only files we witnessed being created get a receipt. Match the filesystem
//! identity and bytes again immediately before invoking the system trash.
use crate::Settings;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path};
use walkdir::WalkDir;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Receipt {
    stamp: String,
    digest: String,
    pub files: u64,
    pub bytes: u64,
}
fn identity(path: &Path) -> Result<(String, fs::File)> {
    let metadata = path.symlink_metadata()?;
    ensure!(
        metadata.is_file() || metadata.is_dir(),
        "Links and special files cannot be recycled"
    );
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "Reparse points cannot be recycled"
        );
        opts.custom_flags(0x02000000 | 0x00200000); // BACKUP_SEMANTICS | OPEN_REPARSE_POINT
    }
    let file = opts.open(path)?;
    let meta = file.metadata()?;
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            meta.is_dir() || meta.nlink() == 1,
            "File has additional links"
        );
        (meta.dev(), meta.ino())
    };
    #[cfg(all(windows, feature = "desktop"))]
    let id = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut value = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns a live handle and value is writable for this call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut value) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        ensure!(
            value.dwFileAttributes & 0x400 == 0 && (meta.is_dir() || value.nNumberOfLinks == 1),
            "Output is linked"
        );
        (
            value.dwVolumeSerialNumber as u64,
            (value.nFileIndexHigh as u64) << 32 | value.nFileIndexLow as u64,
        )
    };
    #[cfg(not(any(unix, all(windows, feature = "desktop"))))]
    let id = (0_u64, 0_u64);
    ensure!(id.1 != 0, "No stable file identifier");
    let modified = meta
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    Ok((
        format!(
            "{:x}.{:x}.{:x}.{:x}.{}",
            id.0,
            id.1,
            modified,
            meta.len(),
            meta.is_dir()
        ),
        file,
    ))
}
impl Receipt {
    pub fn matches_root(&self, path: &Path) -> bool {
        identity(path).is_ok_and(|(stamp, _)| stamp == self.stamp)
    }

    pub fn record(root: &Path, settings: &Settings) -> Result<Self> {
        let mut hash = Sha256::new();
        let mut data = Self {
            stamp: identity(root)?.0,
            digest: String::new(),
            files: 0,
            bytes: 0,
        };
        let mut buf = vec![0u8; 128 * 1024];
        for entry in WalkDir::new(root)
            .follow_root_links(false)
            .sort_by_file_name()
        {
            settings.active()?;
            let entry = entry?;
            let path = entry.path();
            let (stamp, mut file) = identity(path)?;
            let name = path.strip_prefix(root)?.as_os_str().as_encoded_bytes();
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name);
            hash.update(stamp);
            if entry.file_type().is_file() {
                data.files += 1;
                loop {
                    settings.active()?;
                    let n = file.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    hash.update(&buf[..n]);
                    data.bytes += n as u64;
                }
            }
        }
        data.digest = format!("{:x}", hash.finalize());
        Ok(data)
    }

    pub fn verify(&self, path: &Path, sources: &[std::path::PathBuf]) -> Result<()> {
        ensure!(
            path.is_absolute() && dunce::canonicalize(path)? == path,
            "Output path changed"
        );
        for src in sources {
            let src = dunce::canonicalize(src).unwrap_or_else(|_| src.clone());
            ensure!(!src.starts_with(path), "Output is being used as a source");
        }
        ensure!(
            self.matches_root(path)
                && Self::record(path, &Settings::default())? == *self
                && self.matches_root(path),
            "Output changed since conversion. It was kept."
        );
        Ok(())
    }
}

#[cfg(all(test, any(unix, all(windows, feature = "desktop"))))]
mod tests {
    use super::*;
    #[test]
    fn receipts_follow_publication_but_reject_replacements_and_sources() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dunce::canonicalize(dir.path())?;
        let file = root.join("staged");
        let out = root.join("out");
        fs::write(&file, b"original")?;
        let id = Receipt::record(&file, &Settings::default())?;
        fs::rename(&file, &out)?;
        id.verify(&out, &[])?;
        assert!(id.verify(&out, std::slice::from_ref(&out)).is_err());
        fs::rename(&out, &file)?;
        fs::write(&out, b"original")?;
        assert!(id.verify(&out, &[]).is_err());
        fs::write(&file, b"modified")?;
        assert!(id.verify(&file, &[]).is_err());
        Ok(())
    }
    #[test]
    fn receipts_cover_the_entire_output_set() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dunce::canonicalize(dir.path())?.join("frames");
        fs::create_dir(&root)?;
        let image = root.join("a.png");
        fs::write(&image, b"image")?;
        let id = Receipt::record(&root, &Settings::default())?;
        id.verify(&root, &[])?;
        assert!(id.verify(&root, std::slice::from_ref(&image)).is_err());
        fs::write(root.join("user.txt"), b"keep")?;
        assert!(id.verify(&root, &[]).is_err());
        fs::hard_link(&image, dir.path().join("link"))?;
        assert!(Receipt::record(&image, &Settings::default()).is_err());
        Ok(())
    }
}
