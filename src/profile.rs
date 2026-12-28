//! User settings shared by the GUI, quick drop and CLI. Keep job-specific and
//! potentially destructive options out of saved quick conversions.
use crate::{Conflict, PRESETS, Settings, batch::Outcome};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct WatchRule {
    pub folder: PathBuf,
    pub target: String,
    pub recursive: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub dark: bool,
    pub gesture: bool,
    pub tray: bool,
    pub collect: bool,
    pub remember: bool,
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
            gesture: true,
            tray: true,
            collect: false,
            remember: true,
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
        .map(|p| p.join("Filee-Rust/settings.json"))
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
    pub fn save(&self, file: &Path) -> Result<()> {
        let root = file.parent().context("Missing configuration directory")?;
        fs::create_dir_all(root)?;
        let mut tmp = tempfile::NamedTempFile::new_in(root)?;
        let mut data = self.clone();
        data.history.truncate(if self.remember { 60 } else { 0 });
        for item in &mut data.history {
            item.outputs.truncate(100);
        }
        data.defaults = reusable(&data.defaults);
        serde_json::to_writer_pretty(&mut tmp, &data)?;
        tmp.flush()?;
        tmp.persist(file)?;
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
        s.target = target.into();
        s
    }
}
pub fn current() -> Profile {
    path()
        .and_then(|p| Profile::load(&p).ok())
        .unwrap_or_default()
}
