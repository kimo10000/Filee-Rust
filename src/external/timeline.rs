//! FFmpeg supplies input duration on stderr and machine-readable timestamps
//! on stdout. Read both from the same process, without another probe or pipe
//! backpressure. The reader and child always have independent file offsets.
use super::*;
use crate::frames::{self, Mode, Options};
use std::{ffi::OsStr, sync::atomic::Ordering};

fn span(seconds: Option<f64>, frames: Option<&Options>) -> Option<u64> {
    let duration = if let Some(opts) = frames {
        if opts.mode == Mode::Single {
            return None;
        }
        let end = opts.end.or(seconds)?;
        seconds.unwrap_or(end).min(end) - opts.start
    } else {
        seconds?
    };
    (duration.is_finite() && duration > 0.).then_some((duration * 1_000_000.) as u64)
}

fn latest(text: &str, key: &str) -> Option<u64> {
    // Ignore a partial trailing record while the encoder is writing.
    let (complete, _) = text.rsplit_once('\n')?;
    complete
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix(key)?.trim().parse().ok())
}

fn duration(log: &mut fs::File) -> Option<f64> {
    log.rewind().ok()?;
    let mut header = Vec::new();
    log.take(128 * 1024).read_to_end(&mut header).ok()?;
    String::from_utf8_lossy(&header)
        .lines()
        .find_map(frames::duration)
}

pub(crate) fn encode(
    mut cmd: Command,
    destination: impl AsRef<OsStr>,
    s: &Settings,
    frames: Option<&Options>,
) -> Result<()> {
    let measure = s.progress.enabled() && frames.is_none_or(|o| o.mode != Mode::Single);
    if !measure && frames.is_none() {
        cmd.arg(destination);
        return run(cmd, s);
    }
    let info = tempfile::NamedTempFile::new()?;
    let report = tempfile::NamedTempFile::new()?;
    let mut reader = report.reopen()?;
    let mut header = info.reopen()?;
    if measure {
        cmd.args(["-loglevel", "info"]);
    }
    cmd.args(["-nostats", "-stats_period", "0.15", "-progress", "pipe:1"])
        .arg(destination)
        .stdout(report.reopen()?);
    let mut prior = 0;
    let mut length = 0;
    let mut total = None;
    monitor_log(cmd, s, info.reopen()?, || {
        let Ok(meta) = reader.metadata() else { return };
        if meta.len() == length {
            return;
        }
        if reader
            .seek(SeekFrom::Start(meta.len().saturating_sub(2048)))
            .is_err()
        {
            return;
        }
        let mut text = String::new();
        if (&mut reader).take(2048).read_to_string(&mut text).is_err() {
            return;
        }
        length = meta.len();
        if let Some(opts) = frames
            && let Some(n) = latest(&text, "frame=")
            && n > prior
        {
            opts.completed
                .fetch_add((n - prior) as usize, Ordering::Relaxed);
            prior = n;
        }
        if measure {
            if total.is_none() {
                total = span(duration(&mut header), frames);
            }
            if let (Some(end), Some(time)) = (total, latest(&text, "out_time_us=")) {
                s.progress.report(time, end);
            }
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_complete_timestamps_and_accounts_for_trim() {
        let data = "out_time_us=N/A\nout_time_us=-9\nout_time_us=2500000\r\nout_time_us=3";
        assert_eq!(latest(data, "out_time_us="), Some(2_500_000));
        assert_eq!(latest("out_time_us=N/A\n", "out_time_us="), None);
        let duration = frames::duration("  Duration: 00:01:05.25, start: 0.0");
        assert_eq!(span(duration, None), Some(65_250_000));
        let mut clip = Options {
            mode: Mode::Seconds,
            start: 60.25,
            ..Default::default()
        };
        assert_eq!(span(duration, Some(&clip)), Some(5_000_000));
        clip.end = Some(62.5);
        assert_eq!(span(duration, Some(&clip)), Some(2_250_000));
        assert_eq!(span(None, None), None);
    }
}
