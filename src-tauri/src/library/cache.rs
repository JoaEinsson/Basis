use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

#[derive(Clone, Copy)]
pub(crate) enum Cache {
    Artwork,
    Metadata,
    Waveform,
}

impl Cache {
    fn accepts(self, name: &str) -> bool {
        let Some(key) = name.get(..64) else {
            return false;
        };
        if !key.bytes().all(|c| c.is_ascii_hexdigit()) {
            return false;
        }
        match self {
            Self::Artwork => matches!(
                &name[64..],
                ".accent" | "-64.webp" | "-128.webp" | "-256.webp" | "-512.webp"
            ),
            Self::Metadata => &name[64..] == ".json",
            Self::Waveform => &name[64..] == ".peaks",
        }
    }

    pub(crate) fn maintain(self, dir: &Path) {
        static META: AtomicUsize = AtomicUsize::new(0);
        static META_BUSY: AtomicBool = AtomicBool::new(false);
        static ART: AtomicUsize = AtomicUsize::new(0);
        static WAVES: AtomicUsize = AtomicUsize::new(0);
        static ART_BUSY: AtomicBool = AtomicBool::new(false);
        static WAVES_BUSY: AtomicBool = AtomicBool::new(false);
        let (writes, busy, period, bytes, files) = match self {
            Self::Metadata => (&META, &META_BUSY, 16, 32 * 1024 * 1024, 4096),
            Self::Artwork => (&ART, &ART_BUSY, 512, 512 * 1024 * 1024, 50_000),
            Self::Waveform => (&WAVES, &WAVES_BUSY, 128, 8 * 1024 * 1024, 8192),
        };
        if writes.fetch_add(1, Ordering::Relaxed) % period != 0 || busy.swap(true, Ordering::AcqRel)
        {
            return;
        }
        let dir = dir.to_owned();
        if std::thread::Builder::new()
            .name("basis-cache".into())
            .spawn(move || {
                let _ = self.trim(&dir, bytes, files);
                busy.store(false, Ordering::Release);
            })
            .is_err()
        {
            busy.store(false, Ordering::Release)
        }
    }

    fn trim(self, dir: &Path, budget: u64, count: usize) -> std::io::Result<()> {
        if !fs::symlink_metadata(dir)?.is_dir() {
            return Ok(());
        }
        let mut entries = Vec::new();
        let mut total = 0u64;
        for file in fs::read_dir(dir)?.flatten() {
            let name = file.file_name();
            if !name.to_str().is_some_and(|s| self.accepts(s)) {
                continue;
            }
            let Ok(meta) = file.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let Ok(modified) = meta.modified() else {
                continue;
            };
            total = total.saturating_add(meta.len());
            entries.push((modified, name, meta.len()));
        }
        let mut remaining = entries.len();
        if total <= budget && remaining <= count {
            return Ok(());
        }
        entries.sort_unstable();
        for (modified, name, len) in entries {
            if total <= budget * 9 / 10 && remaining <= count * 9 / 10 {
                break;
            }
            let path = dir.join(name);
            if fs::symlink_metadata(&path)
                .is_ok_and(|m| m.is_file() && m.len() == len && m.modified().ok() == Some(modified))
                && fs::remove_file(path).is_ok()
            {
                total = total.saturating_sub(len);
                remaining -= 1;
            }
        }
        Ok(())
    }
}

#[test]
fn cache_cleanup_only_evicts_recognized_files() {
    let d = tempfile::tempdir().unwrap();
    let key = "a".repeat(64);
    for ext in [".accent", "-64.webp", "-100.webp", ".peaks", ".json"] {
        fs::write(d.path().join(format!("{key}{ext}")), b"test").unwrap();
    }
    Cache::Artwork.trim(d.path(), 1, 99).unwrap();
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 3);
    Cache::Waveform.trim(d.path(), 900, 0).unwrap();
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2);
}
