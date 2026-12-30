//! User settings shared by the GUI, quick drop and CLI. Keep job-specific and
//! potentially destructive options out of saved quick conversions.
use crate::{Conflict, PRESETS, Settings, batch::Outcome};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct WatchRule {
    pub folder: PathBuf,
    pub target: String,
    pub recursive: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accent {
    #[default]
    Classic,
    Blue,
    Teal,
    Amber,
    Rose,
    Violet,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub dark: bool,
    pub accent: Accent,
    pub gesture: bool,
    pub tray: bool,
    pub collect: bool,
    pub remember: bool,
    pub check_updates: bool,
    pub presets: BTreeMap<String, Settings>,
    pub order: BTreeMap<String, Vec<String>>,
    pub shortcuts: BTreeMap<String, String>,
    pub watches: Vec<WatchRule>,
    pub history: Vec<Outcome>,
    pub defaults: Settings,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            dark: false,
            accent: Accent::default(),
            gesture: true,
            tray: true,
            collect: false,
            remember: true,
            check_updates: true,
            presets: Default::default(),
            order: Default::default(),
            shortcuts: Default::default(),
            watches: vec![],
            history: vec![],
            defaults: Default::default(),
        }
    }
}
pub fn path() -> Option<PathBuf> {
    let root = if cfg!(windows) {
        env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"))
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .filter(|p| Path::new(p).is_absolute())
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
    };
    root.filter(|p| p.is_absolute())
        .map(|p| p.join("Rile/settings.json"))
}
pub fn reusable(s: &Settings) -> Settings {
    Settings {
        cancel: Default::default(),
        conflict: if s.conflict == Conflict::Overwrite {
            Conflict::Number
        } else {
            s.conflict
        },
        merge: false,
        zip: false,
        pages: None,
        split_every: None,
        split_parts: None,
        crop: None,
        frames: None,
        track_outputs: false,
        progress: Default::default(),
        ..s.clone()
    }
}
impl Profile {
    pub fn load(file: &Path) -> Result<Self> {
        if !file.try_exists()? {
            return Ok(Self::default());
        }
        ensure!(
            file.metadata()?.len() <= 8 * 1024 * 1024,
            "Settings file too large"
        );
        let mut data: Self = serde_json::from_slice(&fs::read(file)?)?;
        data.defaults = reusable(&data.defaults);
        data.defaults.check()?;
        data.presets.retain(|_, s| {
            *s = reusable(s);
            s.check().is_ok()
        });
        data.history.truncate(if data.remember { 60 } else { 0 });
        Ok(data)
    }
    // Only the application profile has a predecessor. Loading arbitrary
    // settings files must never import another directory's preferences.
    pub(crate) fn load_current(file: &Path) -> Result<Self> {
        if file.try_exists()? {
            return Self::load(file);
        }
        let root = file
            .parent()
            .and_then(Path::parent)
            .context("Missing configuration root")?;
        let previous = root.join("Filee-Rust/settings.json");
        if !previous.try_exists()? {
            return Ok(Self::default());
        }
        let data = Self::load(&previous)?;
        // The CLI and tray may start together. Never replace an existing
        // Rile profile or modify the old installation's settings.
        match data.write_temp(file)?.persist_noclobber(file) {
            Ok(_) => Ok(data),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => Self::load(file),
            Err(e) => Err(e.into()),
        }
    }
    fn write_temp(&self, file: &Path) -> Result<tempfile::NamedTempFile> {
        let root = file.parent().context("Missing configuration directory")?;
        fs::create_dir_all(root)?;
        let mut tmp = tempfile::NamedTempFile::new_in(root)?;
        let mut data = self.clone();
        data.history.truncate(if self.remember { 60 } else { 0 });
        for item in &mut data.history {
            item.outputs.truncate(100);
            item.receipts.truncate(item.outputs.len());
        }
        data.defaults = reusable(&data.defaults);
        serde_json::to_writer_pretty(&mut tmp, &data)?;
        tmp.flush()?;
        Ok(tmp)
    }
    pub fn save(&self, file: &Path) -> Result<()> {
        self.write_temp(file)?.persist(file)?;
        Ok(())
    }
    pub fn add(&mut self, id: &str, settings: &Settings) -> Result<()> {
        let id = id.trim();
        ensure!(
            !id.is_empty() && id.chars().count() <= 36 && !id.chars().any(char::is_control),
            "Use a name of 1 to 36 characters"
        );
        ensure!(
            self.preset(id).is_none(),
            "That preset name is already in use"
        );
        let s = reusable(settings);
        s.check()?;
        self.presets.insert(id.into(), s);
        Ok(())
    }
    pub fn preset(&self, id: &str) -> Option<Settings> {
        if let Some(p) = PRESETS.iter().find(|p| p.id.eq_ignore_ascii_case(id)) {
            let mut s = Settings::default();
            p.apply(&mut s);
            return Some(s);
        }
        self.presets
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(id))
            .map(|(_, s)| reusable(s))
    }
    pub fn quick(&self, target: &str) -> Settings {
        let mut s = self
            .shortcuts
            .get(target)
            .and_then(|id| self.preset(id))
            .filter(|s| s.target == target)
            .unwrap_or_else(|| reusable(&self.defaults));
        if s.output.is_none() {
            s.output.clone_from(&self.defaults.output);
        }
        s.target = target.into();
        s
    }
}
pub fn current() -> Profile {
    path()
        .and_then(|p| Profile::load_current(&p).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_previous_profile_only_once() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old = root.path().join("Filee-Rust/settings.json");
        let new = root.path().join("Rile/settings.json");
        let mut prefs = Profile {
            dark: true,
            gesture: false,
            watches: vec![WatchRule {
                folder: root.path().join("Inbox"),
                target: "webp".into(),
                recursive: true,
            }],
            ..Profile::default()
        };
        prefs.add("My preset", &Settings::default())?;
        prefs.save(&old)?;
        let original = fs::read(&old)?;
        let imported = Profile::load_current(&new)?;
        assert!(imported.dark && !imported.gesture);
        let saved = Profile::load(&new)?;
        assert_eq!(saved.watches, prefs.watches);
        assert!(saved.preset("My preset").is_some());
        Profile::default().save(&new)?;
        assert!(Profile::load_current(&new)?.gesture);
        assert_eq!(fs::read(&old)?, original);
        Ok(())
    }

    #[test]
    fn missing_or_invalid_previous_profile_does_not_create_a_new_file() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old = root.path().join("Filee-Rust/settings.json");
        let new = root.path().join("Rile/settings.json");
        assert!(Profile::load_current(&new)?.gesture);
        assert!(!new.exists());
        fs::create_dir_all(old.parent().unwrap())?;
        fs::write(&old, "broken")?;
        assert!(Profile::load_current(&new).is_err());
        assert!(!new.exists());
        assert_eq!(fs::read_to_string(old)?, "broken");
        Ok(())
    }
}
