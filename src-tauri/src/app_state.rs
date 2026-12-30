use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

use crate::{
    domain::track::{LibraryStatus, LibrarySummary, ScanProgress},
    index::db::IndexDatabase,
};

#[derive(Clone, Default)]
pub struct AppState {
    inner: Arc<Mutex<Option<ActiveLibrary>>>,
    scan_generation: Arc<AtomicU64>,
    switching: Arc<Mutex<()>>,
    searches: [Arc<AtomicU64>; 2],
}

#[derive(Clone)]
pub struct ActiveLibrary {
    pub root: PathBuf,
    pub database: IndexDatabase,
    pub artwork_cache_dir: PathBuf,
    pub summary: LibrarySummary,
    pub progress: ScanProgress,
}

impl ActiveLibrary {
    pub fn check_drive(&self) -> Result<(), String> {
        crate::portable::manifest::existing_manifest(&self.root, Some(self.summary.library_id))?;
        Ok(())
    }
}

impl AppState {
    pub(crate) fn lock_switch(&self) -> Result<std::sync::MutexGuard<'_, ()>, String> {
        self.switching
            .try_lock()
            .map_err(|_| "A library change is already in progress.".into())
    }

    pub fn begin_search(&self, palette: bool) -> impl Fn() -> bool + Send + 'static {
        let counter = self.searches[usize::from(palette)].clone();
        let generation = counter.fetch_add(1, Ordering::SeqCst) + 1;
        move || counter.load(Ordering::SeqCst) == generation
    }

    pub fn set_active_library(&self, library: ActiveLibrary) -> Result<(), String> {
        for search in &self.searches {
            search.fetch_add(1, Ordering::SeqCst);
        }
        let mut guard = self.lock()?;
        self.scan_generation.fetch_add(1, Ordering::SeqCst);
        *guard = Some(library);
        Ok(())
    }

    pub fn active_library(&self) -> Result<Option<ActiveLibrary>, String> {
        Ok(self.lock()?.clone())
    }

    pub fn begin_scan(&self) -> Result<u64, String> {
        let mut guard = self.lock()?;
        let library = guard
            .as_mut()
            .ok_or_else(|| "No library is selected".to_owned())?;
        if library.summary.status == LibraryStatus::Scanning {
            return Err("Library scan already in progress".into());
        }
        let generation = self.scan_generation.fetch_add(1, Ordering::SeqCst) + 1;
        library.summary.status = LibraryStatus::Scanning;
        library.progress = ScanProgress::default();
        Ok(generation)
    }

    pub fn update_progress(
        &self,
        generation: u64,
        progress: ScanProgress,
    ) -> Result<Option<LibrarySummary>, String> {
        let mut guard = self.lock()?;
        if !self.is_generation_current(generation) {
            return Ok(None);
        }
        let Some(library) = guard.as_mut() else {
            return Ok(None);
        };
        let complete = progress.complete;
        library.summary.status = if complete {
            LibraryStatus::Ready
        } else {
            LibraryStatus::Scanning
        };
        library.progress = progress;
        if complete {
            library.summary.track_count = ui_count(library.database.track_count()?);
        }
        Ok(Some(library.summary.clone()))
    }

    pub fn mark_failed(&self, generation: u64) -> Result<Option<LibrarySummary>, String> {
        let mut guard = self.lock()?;
        if !self.is_generation_current(generation) {
            return Ok(None);
        }
        let Some(library) = guard.as_mut() else {
            return Ok(None);
        };
        library.summary.status = LibraryStatus::Failed;
        Ok(Some(library.summary.clone()))
    }

    pub fn generation(&self) -> u64 {
        self.scan_generation.load(Ordering::SeqCst)
    }

    pub fn is_generation_current(&self, generation: u64) -> bool {
        self.scan_generation.load(Ordering::SeqCst) == generation
    }

    pub fn refresh_summary(&self, generation: u64) -> Result<Option<LibrarySummary>, String> {
        let mut guard = self.lock()?;
        if !self.is_generation_current(generation) {
            return Ok(None);
        }
        let Some(library) = guard.as_mut() else {
            return Ok(None);
        };
        library.summary.track_count = ui_count(library.database.track_count()?);
        library.summary.status = LibraryStatus::Ready;
        Ok(Some(library.summary.clone()))
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Option<ActiveLibrary>>, String> {
        self.inner
            .lock()
            .map_err(|_| "Basis library state is unavailable after an internal failure".to_owned())
    }
}

#[test]
fn searches_supersede_only_their_own_surface() {
    let state = AppState::default();
    let first = state.begin_search(false);
    let palette = state.begin_search(true);
    let last = state.begin_search(false);
    assert!(!first());
    assert!(palette());
    assert!(last());
}

fn ui_count(count: u64) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}
