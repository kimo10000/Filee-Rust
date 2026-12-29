//! Only check the official Windows release. The user must initiate the download.
//! Setup upgrades the same per-user installation without writing engine trees.
use super::*;
use crate::packs::{self, http};
use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    process::Command,
    sync::atomic::AtomicBool,
    time::Instant,
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PERIOD: Duration = Duration::from_secs(6 * 3600);
const MAX_SETUP: u64 = 64_000_000;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct Upgrade {
    pub(super) version: String,
    package: Package,
    // Present only when the selected package is an incremental update.
    full: Option<Package>,
}

#[derive(Clone, Debug)]
struct Package {
    path: String,
    bytes: u64,
    sha256: String,
}

fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut out = [0; 3];
    for n in &mut out {
        let part = parts.next()?;
        *n = part.parse().ok()?;
        if n.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(out)
}

fn select(release: Release, current: &str) -> Result<Option<Upgrade>> {
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let tag = release
        .tag_name
        .strip_prefix('v')
        .context("Unexpected release name")?;
    if version(tag).context("Unexpected release version")?
        <= version(current).context("Unknown local version")?
    {
        return Ok(None);
    }
    // The 0.4.2 updater knows only Setup.exe. For this release only,
    // that exact name carries the patch and Full.exe is the complete app.
    let bridge = tag == "0.4.3";
    let full_name = if bridge { "Full" } else { "Setup" };
    let full = package(&release.assets, tag, full_name)?
        .context("The Windows installer is not available yet")?;
    let delta = if bridge && current == "0.4.2" {
        "Setup".to_owned()
    } else {
        format!("From-{current}")
    };
    // A missing, unsuitable or malformed patch never authorizes a different
    // download in the background. Show the size of the verified full option.
    let patch = package(&release.assets, tag, &delta)
        .ok()
        .flatten()
        .filter(|p| p.bytes < full.bytes);
    let (package, full) = match patch {
        Some(patch) => (patch, Some(full)),
        None => (full, None),
    };
    Ok(Some(Upgrade {
        version: tag.into(),
        package,
        full,
    }))
}

fn package(assets: &[Asset], tag: &str, kind: &str) -> Result<Option<Package>> {
    let name = format!("Rile-{tag}-Windows-x64-{kind}.exe");
    let path = format!("/kimo10000/Rile/releases/download/v{tag}/{name}");
    let mut matches = assets.iter().filter(|asset| asset.name == name);
    let Some(asset) = matches.next() else {
        return Ok(None);
    };
    ensure!(matches.next().is_none(), "Ambiguous Windows package");
    ensure!(
        asset.browser_download_url == format!("https://github.com{path}")
            && (1..=MAX_SETUP).contains(&asset.size),
        "Unexpected Windows package"
    );
    let hash = asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .context("Missing release checksum")?;
    Ok(Some(Package {
        path,
        bytes: asset.size,
        sha256: hash.to_ascii_lowercase(),
    }))
}

fn latest() -> Result<Release> {
    let info = http::latest()?.take(2 * 1024 * 1024);
    Ok(serde_json::from_reader(std::io::BufReader::new(info))?)
}

fn cache() -> Result<PathBuf> {
    let root = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .context("No local app data folder")?;
    Ok(root.join("Rile").join("updates"))
}

fn check_release() -> Result<Option<Upgrade>> {
    if let Ok(folder) = cache() {
        let _ = fs::remove_file(folder.join(format!("Rile-{CURRENT}.exe")));
    }
    select(latest()?, CURRENT)
}

// The tray can run for days before the first Home window exists.
#[derive(Default)]
pub(super) struct Notifier {
    checked: Option<Instant>,
    events: Option<Receiver<Option<Upgrade>>>,
    announced: String,
}

impl Notifier {
    pub(super) fn poll(&mut self, enabled: bool) -> Option<Upgrade> {
        if !enabled || !packs::enabled() {
            self.events = None;
            self.checked = None;
            return None;
        }
        if self.checked.is_none_or(|at| at.elapsed() >= PERIOD) {
            self.checked = Some(Instant::now());
            let (tx, rx) = mpsc::channel();
            self.events = Some(rx);
            thread::spawn(move || {
                let _ = tx.send(check_release().ok().flatten());
            });
        }
        let result = self.events.as_ref()?.try_recv().ok()?;
        self.events = None;
        let build = result?;
        if self.announced == build.version {
            return None;
        }
        self.announced.clone_from(&build.version);
        Some(build)
    }
}

fn receive(
    mut source: impl Read,
    mut output: impl Write,
    build: &Upgrade,
    stop: &AtomicBool,
    report: impl Fn(u64),
) -> Result<()> {
    let mut buffer = vec![0; 131072];
    let mut hash = Sha256::new();
    let mut total = 0;
    loop {
        ensure!(!stop.load(Ordering::Relaxed), "Update canceled");
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(total <= build.package.bytes, "Unexpected installer size");
        output.write_all(&buffer[..n])?;
        hash.update(&buffer[..n]);
        report(total);
    }
    ensure!(
        total == build.package.bytes && format!("{:x}", hash.finalize()) == build.package.sha256,
        "Installer verification failed"
    );
    Ok(())
}

fn download(
    build: &Upgrade,
    stop: &AtomicBool,
    report: impl Fn(u64),
) -> Result<tempfile::TempPath> {
    let dir = cache()?;
    fs::create_dir_all(&dir)?;
    let mut temp = tempfile::Builder::new()
        .prefix("Rile-")
        .suffix(".exe")
        .tempfile_in(dir)?;
    receive(
        http::open(&build.package.path)?,
        &mut temp,
        build,
        stop,
        report,
    )?;
    temp.as_file().sync_all()?;
    Ok(temp.into_temp_path())
}

fn install(temp: tempfile::TempPath, build: &Upgrade) -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::current_exe()?
        .parent()
        .context("Missing installation")?
        .to_owned();
    ensure!(
        dir.join("engines/packs.json").is_file() && dir.join("rile-desktop.exe").is_file(),
        "Install Rile using Setup before updating"
    );
    let mut gate = batch::INSTALLING
        .try_write()
        .map_err(|_| anyhow::anyhow!("A conversion is running. Try again when it finishes."))?;
    let setup = cache()?.join(format!("Rile-{}.exe", build.version));
    temp.persist(&setup)?;
    // Deny writes and deletion while checking the final file and handing it to Windows.
    let file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&setup)?;
    receive(
        &file,
        std::io::sink(),
        build,
        &AtomicBool::new(false),
        |_| {},
    )?;
    let mut dest = std::ffi::OsString::from("/DIR=");
    dest.push(dunce::simplified(&dir));
    let mut command = Command::new(&setup);
    command
        .current_dir(&dir)
        .args([
            "/SP-",
            "/SILENT",
            "/NORESTART",
            "/NOCLOSEAPPLICATIONS",
            "/RILEUPDATE=1",
        ])
        .arg(dest);
    // The disposable upgrade test has no interactive desktop to reopen.
    #[cfg(test)]
    command.arg("/NOLAUNCH=1");
    let _child = command.spawn().context("Could not start Rile Setup")?;
    #[cfg(test)]
    {
        let mut child = _child;
        ensure!(child.wait()?.success(), "Windows Setup returned an error");
    }
    *gate = true;
    Ok(())
}

enum Message {
    Checked(Result<Option<Upgrade>>),
    Bytes(u64),
    Downloaded(Result<tempfile::TempPath>),
}

#[derive(Default)]
pub(super) struct Updates {
    last: Option<Instant>,
    events: Option<Receiver<Message>>,
    next: Option<Upgrade>,
    stop: Option<Arc<AtomicBool>>,
    bytes: u64,
    status: String,
}

impl Updates {
    pub(super) fn available(&self) -> bool {
        self.next.is_some()
    }

    pub(super) fn announce(&mut self, build: Upgrade) {
        if self.events.is_none() {
            self.status.clear();
            self.next = Some(build);
        }
    }

    fn check(&mut self, ctx: &Context) {
        if self.events.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.events = Some(rx);
        self.last = Some(Instant::now());
        self.status = "Checking GitHub…".into();
        let wake = ctx.clone();
        thread::spawn(move || {
            let result = check_release();
            let _ = tx.send(Message::Checked(result));
            wake.request_repaint();
        });
    }

    fn start(&mut self, ctx: &Context, build: Upgrade) {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        self.events = Some(rx);
        self.bytes = 0;
        self.status.clear();
        let wake = ctx.clone();
        thread::spawn(move || {
            let result = download(&build, &stop, |n| {
                let _ = tx.send(Message::Bytes(n));
                wake.request_repaint();
            });
            let _ = tx.send(Message::Downloaded(result));
            wake.request_repaint();
        });
    }
}

impl Drop for Updates {
    fn drop(&mut self) {
        if let Some(flag) = &self.stop {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

impl Desktop {
    fn update_idle(&self) -> bool {
        !self.busy()
            && !self.downloading()
            && self.frames.is_empty()
            && !self.files.busy()
            && self.queue.is_empty()
            && self.picker.is_none()
    }

    pub(super) fn poll_updates(&mut self, ctx: &Context) {
        if !packs::enabled() {
            return;
        }
        if self.tray.is_none() && self.prefs.check_updates {
            let left = self
                .updates
                .last
                .map_or(Duration::ZERO, |at| PERIOD.saturating_sub(at.elapsed()));
            if left.is_zero() {
                self.updates.check(ctx);
            } else {
                ctx.request_repaint_after(left);
            }
        }
        while let Some(rx) = &self.updates.events {
            match rx.try_recv() {
                Ok(Message::Checked(result)) => {
                    self.updates.events = None;
                    match result {
                        Ok(new) => {
                            self.updates.status = if new.is_none() {
                                "You have the latest version.".into()
                            } else {
                                String::new()
                            };
                            self.updates.next = new;
                        }
                        Err(e) => {
                            self.updates.status = format!("Could not check for updates. {e:#}")
                        }
                    }
                }
                Ok(Message::Bytes(n)) => self.updates.bytes = n,
                Ok(Message::Downloaded(result)) => {
                    self.updates.events = None;
                    let canceled = self
                        .updates
                        .stop
                        .take()
                        .is_none_or(|flag| flag.load(Ordering::Relaxed));
                    if canceled || !self.update_idle() {
                        self.updates.status =
                            "Update canceled. Finish any pending work before updating.".into();
                        continue;
                    }
                    let result = result.and_then(|temp| {
                        install(temp, self.updates.next.as_ref().context("Missing update")?)
                    });
                    match result {
                        Ok(()) => {
                            self.save_profile();
                            self.quit = true;
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        Err(e) => self.updates.status = format!("Update failed. {e:#}"),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.updates.events = None;
                    self.updates.stop = None;
                    self.updates.status = "Update interrupted. Try again.".into();
                }
            }
        }
    }

    pub(super) fn update_link(&mut self, ui: &Ui, rect: Rect, t: Palette) {
        let new = self.updates.available();
        let title = if new {
            "Update available"
        } else {
            "Check for updates"
        };
        if button(
            ui,
            "updates",
            rect,
            title,
            "",
            if new { t.accent } else { t.field },
            if new { t.on_accent() } else { t.fg },
        )
        .clicked()
        {
            self.modal = Some(Dialog::Updates);
            if !new {
                self.updates.check(ui.ctx());
            }
        }
    }

    pub(super) fn update_panel(&mut self, ui: &mut Ui, t: Palette) {
        ui.colored_label(t.sub, format!("Installed  ·  Rile {CURRENT}"));
        if let Some(build) = self.updates.next.clone() {
            ui.label(RichText::new(format!("Rile {} is available", build.version)).font(bold(17.)));
            if let Some(full) = &build.full {
                let saved = (full.bytes - build.package.bytes) as f64 / 1_000_000.;
                ui.label(format!("Changed files only  ·  Saves {saved:.1} MB"));
            } else {
                ui.label("Full app update  ·  No smaller update for this version");
            }
            ui.label("Rile will close, update and reopen. Installed engines, settings and history stay in place.");
            ui.hyperlink_to(
                "Release notes",
                format!(
                    "https://github.com/kimo10000/Rile/releases/tag/v{}",
                    build.version
                ),
            );
            if let Some(stop) = &self.updates.stop {
                ui.add(
                    ProgressBar::new(self.updates.bytes as f32 / build.package.bytes as f32)
                        .show_percentage(),
                );
                if ui.button("Cancel").clicked() {
                    stop.store(true, Ordering::Relaxed);
                }
            } else {
                let ready = self.update_idle();
                if !ready {
                    ui.label("Finish conversions and clear the batch list before updating.");
                }
                let text = format!(
                    "Update & restart  ·  {:.1} MB",
                    build.package.bytes as f64 / 1_000_000.
                );
                let primary = Button::new(RichText::new(text).color(t.on_accent()))
                    .fill(t.accent)
                    .min_size(vec2(226., 36.))
                    .corner_radius(8.);
                if ui
                    .add_enabled(ready && self.updates.events.is_none(), primary)
                    .clicked()
                {
                    self.updates.start(ui.ctx(), build);
                } else if let Some(full) = &build.full {
                    let size = full.bytes as f64 / 1_000_000.;
                    ui.hyperlink_to(
                        format!("Full installer for repairs  ·  {size:.1} MB"),
                        format!("https://github.com{}", full.path),
                    );
                }
            }
        }
        if !self.updates.status.is_empty() {
            ui.label(&self.updates.status);
        }
        ui.separator();
        if ui
            .checkbox(
                &mut self.prefs.check_updates,
                "Check GitHub automatically every six hours",
            )
            .changed()
        {
            self.save_profile();
        }
        if ui
            .add_enabled(self.updates.events.is_none(), Button::new("Check now"))
            .clicked()
        {
            self.updates.check(ui.ctx());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        let name = format!("Rile-{tag}-Windows-x64-Setup.exe");
        let url = format!("https://github.com/kimo10000/Rile/releases/download/v{tag}/{name}");
        Release {
            tag_name: format!("v{tag}"),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name,
                browser_download_url: url,
                size: 3,
                digest: Some(format!("sha256:{:x}", Sha256::digest(b"abc"))),
            }],
        }
    }

    #[test]
    fn update_is_stable_newer_and_bound_to_the_official_installer() -> Result<()> {
        let current = "0.4.2";
        for same in ["0.4.1", "0.4.2"] {
            assert!(select(release(same), current)?.is_none());
        }
        let mut draft = release("1.0.0");
        draft.draft = true;
        assert!(select(draft, current)?.is_none());
        let mut beta = release("0.5.0");
        beta.prerelease = true;
        assert!(select(beta, current)?.is_none());
        let mut wrong = release("0.4.4");
        wrong.assets[0].browser_download_url.push_str(".other");
        assert!(select(wrong, current).is_err());
        let mut missing = release("0.4.4");
        missing.assets[0].digest = None;
        assert!(select(missing, current).is_err());
        let build = select(release("0.4.10"), current)?.unwrap();
        let stop = AtomicBool::new(false);
        for bytes in ["ab", "abcd", "bad"] {
            assert!(receive(bytes.as_bytes(), std::io::sink(), &build, &stop, |_| {}).is_err());
        }
        receive(&b"abc"[..], std::io::sink(), &build, &stop, |_| {})?;
        stop.store(true, Ordering::Relaxed);
        assert!(receive(&b"abc"[..], std::io::sink(), &build, &stop, |_| {}).is_err());
        Ok(())
    }

    fn asset(tag: &str, kind: &str, bytes: u64) -> Asset {
        let mut item = release(tag).assets.remove(0);
        item.name = item.name.replace("Setup", kind);
        item.browser_download_url = item.browser_download_url.replace("Setup", kind);
        item.size = bytes;
        item
    }

    #[test]
    fn picks_only_a_smaller_verified_delta_for_the_exact_upgrade_pair() -> Result<()> {
        let candidate = || {
            let mut next = release("0.4.5");
            next.assets.push(asset("0.4.5", "From-0.4.4", 1));
            next.assets.push(asset("0.4.5", "From-0.4.3", 2));
            next
        };
        let build = select(candidate(), "0.4.3")?.unwrap();
        assert!(build.package.path.ends_with("-From-0.4.3.exe"));
        assert_eq!(build.package.bytes, 2);
        assert_eq!(build.full.unwrap().bytes, 3);
        assert!(select(candidate(), "0.4.1")?.unwrap().full.is_none());
        for index in 0..5 {
            let mut next = candidate();
            let patch = &mut next.assets[2];
            match index {
                0 => patch.digest = None,
                1 => patch.size = 3,
                2 => patch.size = 0,
                3 => patch.browser_download_url.push_str(".other"),
                _ => next.assets.push(asset("0.4.5", "From-0.4.3", 1)),
            }
            let build = select(next, "0.4.3")?.unwrap();
            assert!(build.package.path.ends_with("-Setup.exe") && build.full.is_none());
        }
        Ok(())
    }

    #[test]
    fn legacy_setup_name_is_a_patch_only_for_the_042_to_043_transition() -> Result<()> {
        for current in ["0.4.1", "0.4.2"] {
            let mut next = release("0.4.3");
            next.assets.push(asset("0.4.3", "Full", 10));
            let build = select(next, current)?.unwrap();
            if current == "0.4.2" {
                assert!(build.package.path.ends_with("-Setup.exe"));
                assert_eq!(build.full.unwrap().bytes, 10);
            } else {
                assert!(build.package.path.ends_with("-Full.exe"));
                assert!(build.full.is_none());
            }
        }
        Ok(())
    }

    #[test]
    fn hosted_install_public_update() -> Result<()> {
        if std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
            || std::env::var("RILE_TEST_UPGRADE").as_deref() != Ok("yes")
        {
            return Ok(());
        }
        let previous = std::env::var("RILE_TEST_BASE")?;
        let build = select(latest()?, &previous)?.context("Missing public update")?;
        ensure!(build.version == CURRENT, "Latest release changed");
        let full = build
            .full
            .as_ref()
            .context("Expected a smaller incremental update")?;
        println!(
            "Selected {} ({} bytes, full size {} bytes)",
            build.package.path, build.package.bytes, full.bytes
        );
        let expected = std::env::var("RILE_TEST_PATCH_SHA256")?;
        ensure!(build.package.sha256 == expected, "Wrong public patch");
        let ctx = Context::default();
        configure(&ctx);
        let mut app = Desktop::new(vec![], Engines::discover());
        app.prefs.check_updates = false;
        app.updates.announce(build);
        ensure!(app.updates.available(), "Did not announce update");
        app.modal = Some(Dialog::Updates);
        let draw = |app: &mut Desktop, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(box_at(0., 0., 895., 640.)),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| app.draw(ctx),
            )
        };
        for _ in 0..4 {
            draw(&mut app, vec![]);
        }
        let frame = draw(&mut app, vec![]);
        let pos = frame
            .shapes
            .iter()
            .find_map(|item| {
                if let Shape::Text(text) = &item.shape
                    && text.galley.text().starts_with("Update & restart")
                {
                    return Some(text.pos + text.galley.size() * 0.5);
                }
                None
            })
            .context("Missing Update & restart button")?;
        draw(&mut app, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            draw(
                &mut app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::default(),
                    },
                ],
            );
        }
        let started = Instant::now();
        while app.updates.events.is_some() {
            ensure!(
                started.elapsed() < Duration::from_secs(240),
                "Update timed out"
            );
            draw(&mut app, vec![]);
            thread::sleep(Duration::from_millis(40));
        }
        ensure!(app.quit, "Update did not install: {}", app.updates.status);
        Ok(())
    }

    #[test]
    fn hosted_release_lookup_and_verified_app_only_download() -> Result<()> {
        if std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted") {
            let release = latest()?;
            let build = select(release, "0.4.0")?.context("Expected a public setup release")?;
            let setup = download(&build, &AtomicBool::new(false), |_| {})?;
            assert_eq!(fs::metadata(&setup)?.len(), build.package.bytes);
            assert_eq!(&fs::read(&setup)?[..2], b"MZ");
        }
        Ok(())
    }
}
