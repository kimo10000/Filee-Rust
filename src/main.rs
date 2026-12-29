use anyhow::{Context, Result, ensure};
use clap::{Args, Parser, Subcommand};
use rile::{
    Conflict, PRESETS, Settings,
    batch::{self, Outcome},
    catalog::{self, Engines},
    watch,
};
use serde_json::{Value, json};
use std::{path::PathBuf, process::ExitCode, sync::atomic::Ordering, time::Duration};

#[cfg(feature = "desktop")]
use rile::desktop;

#[derive(Parser)]
#[command(
    name = "rile",
    version,
    about = "Convert local files offline. Run without arguments to start Rile (tray on Windows)."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Action>,
    /// Machine-readable format or job report
    #[arg(long, global = true)]
    json: bool,
    /// Hide progress messages
    #[arg(long, global = true)]
    quiet: bool,
}
#[derive(Subcommand)]
enum Action {
    /// Open the desktop window, optionally with files already queued
    Gui { inputs: Vec<PathBuf> },
    /// Convert files, wildcards or directories
    Convert {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[command(flatten)]
        options: Options,
        /// Combine the inputs into a single PDF in the order supplied
        #[arg(long)]
        merge: bool,
    },
    /// Convert new files once their size and modification time stop changing
    Watch {
        folder: PathBuf,
        #[command(flatten)]
        options: Options,
        /// Include files already present on startup
        #[arg(long)]
        existing: bool,
        /// Move successfully converted sources into originals (implies --existing)
        #[arg(long)]
        move_originals: bool,
        /// Seconds a file must stay unchanged
        #[arg(long,default_value_t=if cfg!(windows){2}else{5})]
        settle: u64,
    },
    /// List formats or available conversions from one format
    Formats { format: Option<String> },
    /// List built-in conversion profiles
    Presets,
    /// Show bundled and local programs and their paths
    Engines,
    /// Download an optional engine, or install its verified release pack offline
    #[cfg(all(windows, feature = "desktop"))]
    InstallEngine {
        id: String,
        #[arg(long)]
        from: Option<PathBuf>,
    },
    /// Print the installed version
    Version,
}
#[derive(Clone, Copy, clap::ValueEnum)]
enum Sort {
    Name,
    NameDesc,
    Modified,
    ModifiedDesc,
    Created,
    CreatedDesc,
}
impl Sort {
    fn apply(self, files: &mut [PathBuf]) {
        let desc = matches!(
            self,
            Self::NameDesc | Self::CreatedDesc | Self::ModifiedDesc
        );
        if matches!(self, Self::Name | Self::NameDesc) {
            files.sort_by_cached_key(|p| {
                (
                    p.parent().map(|v| v.to_path_buf()),
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase(),
                )
            });
        } else {
            files.sort_by_cached_key(|p| {
                p.metadata().ok().and_then(|m| {
                    if matches!(self, Self::Created | Self::CreatedDesc) {
                        m.created().or_else(|_| m.modified()).ok()
                    } else {
                        m.modified().ok()
                    }
                })
            });
        }
        if desc {
            files.reverse();
        }
    }
}
#[derive(Args)]
struct Options {
    /// Target file type, e.g. webp, pdf, mp3, zip, extract
    #[arg(
        short = 't',
        long,
        required_unless_present = "preset",
        conflicts_with = "preset"
    )]
    to: Option<String>,
    /// Saved preset name or built-in ID, e.g. web-small
    #[arg(short = 'p', long, required_unless_present = "to")]
    preset: Option<String>,
    /// Destination directory (default next to each input)
    #[arg(short = 'o', long)]
    output: Option<PathBuf>,
    /// Include subfolders
    #[arg(short = 'r', long)]
    recursive: bool,
    /// JPEG, WebP, image PDF or media quality (1–100)
    #[arg(short = 'q', long)]
    quality: Option<u8>,
    /// Maximum image or video width, preserving aspect ratio
    #[arg(long)]
    width: Option<u32>,
    /// Maximum image or video height
    #[arg(long)]
    height: Option<u32>,
    /// Convert to shades of gray
    #[arg(long)]
    grayscale: bool,
    /// Clockwise rotation in degrees (0, 90, 180, 270)
    #[arg(long)]
    rotate: Option<u16>,
    /// Save one video frame at this timestamp in seconds
    #[arg(long,group="frames",conflicts_with_all=["start","end"])]
    frame_at: Option<f64>,
    /// Extract every video frame
    #[arg(long, group = "frames")]
    all_frames: bool,
    /// Sample the video at a time interval in seconds
    #[arg(long, group = "frames")]
    every_seconds: Option<f64>,
    /// Save one frame in each group of N frames
    #[arg(long, group = "frames")]
    every_frames: Option<u32>,
    /// First second of the range to extract, inclusive
    #[arg(long, requires = "frames")]
    start: Option<f64>,
    /// End of the range in seconds, exclusive
    #[arg(long, requires = "frames")]
    end: Option<f64>,
    /// PDF selection, e.g. "1-3,8" or "1-8 odd reverse"
    #[arg(long)]
    pages: Option<String>,
    /// Create a separate PDF per group of N pages
    #[arg(long)]
    split_every: Option<usize>,
    /// Divide selected pages into approximately equal PDF parts
    #[arg(long, conflicts_with = "split_every")]
    split_parts: Option<usize>,
    /// Store each job's outputs together in a ZIP
    #[arg(long)]
    zip: bool,
    /// Order inputs before merging or archiving
    #[arg(long, value_enum)]
    sort: Option<Sort>,
    /// Resolution for PDF rasterization and physical image size on PDF pages
    #[arg(long)]
    dpi: Option<u32>,
    /// Replace existing outputs, never a batch input
    #[arg(long, conflicts_with = "skip")]
    overwrite: bool,
    /// Skip existing outputs instead of appending a number
    #[arg(long)]
    skip: bool,
    /// Copy source modification timestamps
    #[arg(long)]
    keep_dates: bool,
    /// Number of parallel conversions, 1–16
    #[arg(short = 'j', long, default_value_t = 2)]
    jobs: usize,
}
impl Options {
    fn settings(&self, merge: bool) -> Result<Settings> {
        let mut cfg = Settings::default();
        if let Some(p) = &self.preset {
            cfg = rile::profile::current()
                .preset(p)
                .with_context(|| format!("Unknown preset '{p}'"))?
        }
        if let Some(target) = &self.to {
            cfg.target = catalog::norm(target)
        }
        cfg.output = self.output.clone().or(cfg.output);
        cfg.quality = self.quality.unwrap_or(cfg.quality);
        cfg.width = self.width.or(cfg.width);
        cfg.height = self.height.or(cfg.height);
        cfg.rotate = self.rotate.unwrap_or(cfg.rotate);
        cfg.grayscale |= self.grayscale;
        cfg.pages = self.pages.clone();
        cfg.split_every = self.split_every;
        cfg.split_parts = self.split_parts;
        cfg.zip = self.zip;
        cfg.merge = merge;
        cfg.conflict = if self.skip {
            Conflict::Skip
        } else if self.overwrite {
            Conflict::Overwrite
        } else {
            cfg.conflict
        };
        cfg.keep_dates |= self.keep_dates;
        cfg.dpi = self.dpi.unwrap_or(cfg.dpi);
        cfg.jobs = self.jobs;
        use rile::frames::{Mode, Options};
        cfg.frames = if self.frame_at.is_some()
            || self.all_frames
            || self.every_seconds.is_some()
            || self.every_frames.is_some()
        {
            Some(Options {
                mode: if self.frame_at.is_some() {
                    Mode::Single
                } else if self.all_frames {
                    Mode::All
                } else if self.every_seconds.is_some() {
                    Mode::Seconds
                } else {
                    Mode::Stride
                },
                start: self.frame_at.or(self.start).unwrap_or_default(),
                end: self.end,
                seconds: self.every_seconds.unwrap_or(1.),
                stride: self.every_frames.unwrap_or(1),
                ..Default::default()
            })
        } else {
            None
        };
        cfg.check()?;
        let flag = cfg.cancel.clone();
        ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
        Ok(cfg)
    }
}
fn report(o: &Outcome, as_json: bool, quiet: bool, watch: bool) {
    if as_json {
        if quiet && !watch {
            return;
        }
        let mut value = json!(o);
        value["event"] = json!("file");
        if watch {
            println!("{value}")
        } else {
            eprintln!("{value}")
        }
    } else if let Some(err) = &o.error {
        eprintln!("{} — {err}", o.source.display())
    } else if !quiet {
        if o.outputs.is_empty() {
            println!("Skipped {}", o.source.display())
        }
        for p in &o.outputs {
            println!("{} -> {}", o.source.display(), p.display())
        }
    }
}
fn list_formats(format: Option<String>, engines: &Engines, as_json: bool) -> Result<()> {
    if let Some(format) = format {
        let from = catalog::norm(&format);
        ensure!(
            catalog::category(&from) != "other" || from == "folder",
            "Unknown format '{format}'"
        );
        let mut data = catalog::info(&from);
        let mut needs = serde_json::Map::new();
        let targets = engines.choices(std::slice::from_ref(&from));
        for &target in catalog::TARGETS {
            if target != from
                && let Err(packages) = catalog::route(&from, target, engines)
                && !packages.is_empty()
            {
                needs.insert(
                    target.into(),
                    json!(packages.split(',').collect::<Vec<_>>()),
                );
            }
        }
        if as_json {
            data["targets"] = json!(targets);
            data["withEngines"] = json!(needs.keys().collect::<Vec<_>>());
            data["needsEngines"] = Value::Object(needs);
            println!("{data}")
        } else {
            println!("{from} -> {}", targets.join(", "));
            if !needs.is_empty() {
                println!("Optional tools");
                for (to, tools) in needs {
                    println!("  {to:10} {tools}")
                }
            }
        }
    } else {
        let all = catalog::formats();
        if as_json {
            println!(
                "{}",
                json!({"formats":all.into_iter().map(catalog::info).collect::<Vec<_>>()})
            )
        } else {
            for id in all {
                println!(
                    "{id:12} {:15} {}",
                    catalog::category(id),
                    if catalog::TARGETS.contains(&id) {
                        "read/write"
                    } else {
                        "read"
                    }
                )
            }
        }
    }
    Ok(())
}
#[cfg(all(windows, feature = "desktop"))]
fn confirm_tools(files: &[PathBuf], cfg: &Settings, engines: Engines) -> Result<Engines> {
    use rile::packs;
    use std::io::{self, IsTerminal, Write};
    let needed = packs::missing(files, &cfg.target, &engines);
    if needed.is_empty() || !io::stdin().is_terminal() || !packs::enabled() {
        return Ok(engines);
    }
    let index = packs::index()?;
    let bytes: u64 = needed.iter().map(|id| index[*id].bytes).sum();
    eprint!(
        "Download {} ({:.1} MB) and continue conversion? [y/N] ",
        needed.join(", "),
        bytes as f64 / 1_000_000.
    );
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    ensure!(
        matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"),
        "Conversion canceled"
    );
    for id in needed {
        packs::install(id, None, cfg.cancel.clone(), |_| {})?;
    }
    Ok(Engines::discover())
}

fn execute(cli: Cli) -> Result<u8> {
    let (machine, quiet) = (cli.json, cli.quiet);
    let engines = Engines::discover();
    #[cfg(all(feature = "desktop", windows))]
    if cli.command.is_none() {
        desktop::launch(vec![], engines)?;
        return Ok(0);
    }
    match cli.command.unwrap_or(Action::Gui { inputs: vec![] }) {
        Action::Gui { inputs } => {
            #[cfg(feature = "desktop")]
            desktop::open(inputs, engines)?;
            #[cfg(not(feature = "desktop"))]
            {
                let _ = inputs;
                anyhow::bail!("This build includes the CLI only. Run rile help")
            }
        }
        Action::Version => println!("Rile {}", env!("CARGO_PKG_VERSION")),
        Action::Formats { format } => list_formats(format, &engines, machine)?,
        #[cfg(all(windows, feature = "desktop"))]
        Action::InstallEngine { id, from } => {
            if !engines.has(&id) {
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let flag = cancel.clone();
                ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
                rile::packs::install(&id, from.as_deref(), cancel, |_| {})?;
            }
            ensure!(Engines::discover().has(&id), "Engine is unavailable");
            if machine {
                println!("{}", json!({"installed":id}));
            } else if !quiet {
                println!("{id} is ready offline");
            }
        }
        Action::Engines => {
            let list = catalog::ENGINES
                .iter()
                .map(
                    |(id, _)| json!({"id":id,"installed":engines.has(id),"bundled":engines.bundled(id),"path":engines.0.get(id)}),
                )
                .collect::<Vec<_>>();
            if machine {
                println!("{}", json!({"engines":list}))
            } else {
                for &(id, _) in catalog::ENGINES {
                    println!(
                        "{id:14} {}",
                        engines
                            .0
                            .get(id)
                            .map(|v| v.display().to_string())
                            .unwrap_or_else(|| "not found".into())
                    )
                }
            }
        }
        Action::Presets => {
            let profile = rile::profile::current();
            if machine {
                let mut presets = PRESETS.iter().map(|p| json!(p)).collect::<Vec<_>>();
                for (name, setting) in &profile.presets {
                    let mut value = json!(setting);
                    value["id"] = json!(name);
                    presets.push(value);
                }
                println!("{}", json!({"presets":presets}))
            } else {
                for p in PRESETS {
                    println!("{:16} -> {}", p.id, p.target)
                }
                for (id, p) in profile.presets {
                    println!("{id:16} -> {}", p.target);
                }
            }
        }
        Action::Convert {
            inputs,
            options,
            merge,
        } => {
            let cfg = options.settings(merge)?;
            let mut files = batch::expand(&inputs, options.recursive, &cfg)?;
            if let Some(order) = options.sort {
                order.apply(&mut files);
            }
            if files.is_empty() {
                if machine {
                    println!(
                        "{}",
                        json!({"error":"No files to convert","errorKey":"cli.no_files"})
                    )
                } else {
                    eprintln!("No files to convert")
                }
                return Ok(3);
            }
            #[cfg(all(windows, feature = "desktop"))]
            let engines = if machine || quiet {
                engines
            } else {
                confirm_tools(&files, &cfg, engines)?
            };
            let results = batch::run(&files, &cfg, &engines, |_, o| {
                report(o, machine, quiet, false)
            })?;
            let failed = results.iter().filter(|o| o.failed()).count();
            let skipped = results.iter().filter(|o| o.state == "skipped").count();
            if machine {
                println!(
                    "{}",
                    json!({"target":cfg.target,"preset":options.preset.as_deref().unwrap_or(&cfg.target),"converted":results.len()-failed-skipped,"failed":failed,"skipped":skipped,"files":results})
                )
            }
            return Ok(u8::from(failed > 0));
        }
        Action::Watch {
            folder,
            options,
            existing,
            move_originals,
            settle,
        } => {
            let cfg = options.settings(false)?;
            let w = watch::Watch {
                folder,
                existing,
                recursive: options.recursive,
                move_originals,
                settle: Duration::from_secs(settle),
            };
            watch::run(
                &w,
                &cfg,
                &engines,
                |out| {
                    if machine {
                        println!(
                            "{}",
                            json!({"event":"started","folder":w.folder,"target":cfg.target,"output":out})
                        )
                    } else if !quiet {
                        println!(
                            "Watching {} -> {}. Ctrl+C to stop.",
                            w.folder.display(),
                            out.display()
                        )
                    }
                },
                |o| report(o, machine, quiet, true),
            )?;
            if machine {
                println!("{}", json!({"event":"stopped"}))
            }
        }
    }
    Ok(0)
}
fn main() -> ExitCode {
    let machine = std::env::args_os().any(|a| a == "--json");
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(err) => {
            if !machine || !err.use_stderr() {
                err.exit()
            }
            println!(
                "{}",
                json!({"error":err.to_string(),"errorKey":"cli.usage"})
            );
            return ExitCode::from(2);
        }
    };
    match execute(cli) {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            if machine {
                let message = format!("{err:#}");
                let key = if message.starts_with("Unknown target")
                    || message.starts_with("Unknown format")
                {
                    "cli.unknown_format"
                } else if message.starts_with("Missing input")
                    || message.starts_with("No files match")
                {
                    "cli.not_found"
                } else if message.starts_with("Unknown preset") {
                    "cli.unknown_preset"
                } else {
                    "cli.usage"
                };
                println!("{}", json!({"error":message,"errorKey":key}))
            } else {
                eprintln!("rile: {err:#}")
            }
            ExitCode::from(2)
        }
    }
}
