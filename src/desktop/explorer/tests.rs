use super::*;
use crate::{
    catalog::Engines,
    desktop::{Desktop, Notice},
};
use windows::Win32::{
    System::{
        Com::{CoCreateGuid, CoCreateInstance, CoTaskMemFree},
        Ole::DROPEFFECT_COPY,
    },
    UI::Shell::{BHID_DataObject, SHCreateShellItemArrayFromIDLists, SHParseDisplayName},
};
use windows_core::HSTRING;

fn selection(paths: &[PathBuf]) -> Result<IDataObject> {
    let mut ids = Vec::new();
    // SAFETY: These are existing local paths. The array copies the PIDLs
    // before we free them. The shell object stays on the calling STA.
    unsafe {
        for path in paths {
            let mut id = null_mut();
            SHParseDisplayName(&HSTRING::from(path.as_os_str()), None, &mut id, 0, None)?;
            ids.push(id.cast_const());
        }
        let items = SHCreateShellItemArrayFromIDLists(&ids);
        for id in ids {
            CoTaskMemFree(Some(id.cast()));
        }
        items?.BindToHandler(None, &BHID_DataObject)
    }
}

fn invoke(paths: &[PathBuf]) -> anyhow::Result<Vec<PathBuf>> {
    // A private class per invocation exercises actual cross-apartment COM
    // delivery without installing anything or using the user's registration.
    let (ready, wait) = mpsc::channel();
    // SAFETY: Each thread initializes and releases its own STA. Only the
    // class ID and owned paths cross threads outside the COM marshaler.
    unsafe {
        let class = CoCreateGuid()?;
        let server = std::thread::spawn(move || {
            OleInitialize(None)?;
            let files = receive(&class, || ready.send(()).unwrap());
            OleUninitialize();
            files
        });
        wait.recv_timeout(Duration::from_secs(10))?;
        OleInitialize(None)?;
        let start = Instant::now();
        let sent = (|| -> Result<()> {
            let target: IDropTarget = CoCreateInstance(&class, None, CLSCTX_LOCAL_SERVER)?;
            if paths.is_empty() {
                return target.DragLeave();
            }
            let data = selection(paths)?;
            let mut effect = DROPEFFECT_COPY;
            target.DragEnter(&data, Default::default(), POINTL::default(), &mut effect)?;
            target.Drop(&data, Default::default(), POINTL::default(), &mut effect)?;
            assert_eq!(effect, DROPEFFECT_COPY);
            Ok(())
        })();
        OleUninitialize();
        sent?;
        let files = server.join().unwrap()?;
        let elapsed = start.elapsed();
        assert!(elapsed < Duration::from_secs(10), "{elapsed:?}");
        Ok(files)
    }
}

#[test]
fn explorer_selects_one_batch_without_starting_conversion() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut paths = vec![];
    for name in ["two words.txt", "تحويل & 50%.png", "third.pdf"] {
        let file = dir.path().join(name);
        std::fs::write(&file, [])?;
        paths.push(dunce::canonicalize(file)?);
    }
    for files in [&paths[..1], &paths[..]] {
        let app = Desktop::new(invoke(files)?, Engines::default());
        assert!(!app.home && !app.busy());
        assert_eq!(app.queue, files);
    }
    assert!(invoke(&[])?.is_empty());
    Ok(())
}

#[test]
fn explorer_wakes_the_tray_and_preserves_busy_batches() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let first = dir.path().join("first.txt");
    let second = dir.path().join("second.pdf");
    std::fs::write(&first, [])?;
    std::fs::write(&second, [])?;
    let first = dunce::canonicalize(first)?;
    let second = dunce::canonicalize(second)?;
    let mut app = Desktop::new(vec![], Engines::default());
    let send = app.background.tx.clone();
    assert!(send.send(Notice::Explorer(vec![first.clone()])).is_ok());
    assert!(app.wait_for_home()?);
    assert!(!app.home);
    assert_eq!(app.queue, std::slice::from_ref(&first));

    let ctx = eframe::egui::Context::default();
    let (_worker, rx) = mpsc::channel();
    app.rx = Some(rx);
    app.home = true;
    let more = Notice::Explorer(vec![first.clone(), second.clone()]);
    assert!(send.send(more).is_ok());
    app.background_events(&ctx);
    assert!(app.busy());
    assert_eq!(app.queue, std::slice::from_ref(&first));
    app.rx = None;
    app.background_events(&ctx);
    assert_eq!(app.queue, [first, second]);
    assert!(!app.home && !app.busy());
    Ok(())
}
