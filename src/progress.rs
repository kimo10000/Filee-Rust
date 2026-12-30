//! A tray batch has one shared sum and one high-water mark per active job.
//! The UI can read the sum in constant time without waking on every write.
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
};

const UNIT: u32 = 10_000;

#[derive(Debug, Default)]
struct Sum {
    measured: AtomicBool,
    units: AtomicU64,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    sum: Option<Arc<Sum>>,
    current: Option<Arc<AtomicU32>>,
}

impl Progress {
    /// Use a fresh tracker for each new batch. Default settings skip reporting.
    pub fn tracked() -> Self {
        Self {
            sum: Some(Arc::default()),
            current: None,
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.sum.is_some()
    }

    pub(crate) fn task(&self) -> Self {
        Self {
            sum: self.sum.clone(),
            current: self.sum.as_ref().map(|_| Arc::default()),
        }
    }

    fn advance(&self, value: u32) {
        if let (Some(sum), Some(current)) = (&self.sum, &self.current) {
            if current.load(Relaxed) >= value && sum.measured.load(Relaxed) {
                return;
            }
            let last = current.fetch_max(value, Relaxed);
            if value > last {
                sum.units.fetch_add(u64::from(value - last), Relaxed);
            }
            sum.measured.store(true, Relaxed);
        }
    }

    pub(crate) fn report(&self, done: u64, total: u64) {
        if total > 0 && self.enabled() {
            let units = u128::from(done.min(total)) * u128::from(UNIT) / u128::from(total);
            // An encoder may reach the final timestamp before it closes the file.
            self.advance((units as u32).min(UNIT - 1));
        }
    }

    pub(crate) fn finish(&self) {
        self.advance(UNIT);
    }

    /// Equal weight per job, including work in progress on parallel threads.
    pub fn percent(&self, tasks: usize) -> Option<u32> {
        let sum = self.sum.as_ref()?;
        if tasks == 0 || !sum.measured.load(Relaxed) {
            return None;
        }
        let units = u128::from(sum.units.load(Relaxed));
        Some((100 * units / (tasks as u128 * u128::from(UNIT))).min(100) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_a_drop_keeps_finished_files_and_skips_the_queue() -> anyhow::Result<()> {
        use crate::{Settings, batch, catalog::Engines};
        let dir = tempfile::tempdir()?;
        let sources = ["one.png", "two.png"].map(|name| dir.path().join(name));
        for path in &sources {
            image::RgbImage::new(16, 16).save(path)?;
        }
        let settings = Settings {
            jobs: 1,
            target: "jpg".into(),
            progress: Progress::tracked(),
            ..Default::default()
        };
        let items = batch::run(&sources, &settings, &Engines::default(), |i, result| {
            assert_eq!(i, 0);
            assert_eq!(result.state, "done");
            assert_eq!(settings.progress.percent(2), Some(50));
            settings.cancel.store(true, Relaxed);
        })?;
        assert_eq!(items.len(), 1);
        assert!(sources.iter().all(|path| path.is_file()));
        assert!(sources[0].with_extension("jpg").is_file());
        assert!(!sources[1].with_extension("jpg").exists());
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 3);
        Ok(())
    }

    #[test]
    fn combines_parallel_tasks_and_never_counts_a_sample_twice() {
        let batch = Progress::tracked();
        let a = batch.task();
        let b = batch.task();
        a.report(7, 0);
        assert_eq!(batch.percent(2), None);
        a.report(3, 4);
        a.clone().report(1, 4);
        b.report(1, 4);
        assert_eq!(batch.percent(2), Some(50));
        a.finish();
        a.finish();
        assert_eq!(batch.percent(2), Some(62));
        b.report(u64::MAX, 1);
        assert_eq!(batch.percent(2), Some(99));
        b.finish();
        assert_eq!(batch.percent(2), Some(100));
    }
}
