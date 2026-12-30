//! Opt-in, disposable loudness analysis. No audio files or portable metadata are written.
use crate::{
    app_state::{ActiveLibrary, AppState},
    index::db::IndexDatabase,
    library::scanner::modified_ns,
    portable::paths::{normalize_from_absolute, resolve_inside_root},
};
use ebur128::{EbuR128, Mode};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use uuid::Uuid;
use voxio::{AnalysisDecoder, ReplayGainInfo};

pub fn lookup(root: PathBuf, database: IndexDatabase) -> voxio::GainLookup {
    let root = root.canonicalize().unwrap_or(root);
    Arc::new(move |filename| {
        let path = Path::new(filename);
        let key = normalize_from_absolute(&root, path).ok()?;
        let meta = path.metadata().ok()?;
        let db = Connection::open_with_flags(
            database.path(),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .ok()?;
        db.busy_timeout(std::time::Duration::ZERO).ok()?;
        db.query_row("SELECT track_gain,track_peak,album_gain,album_peak FROM replay_gain WHERE path=? AND size=? AND modified=?",
            params![key,meta.len() as i64,modified_ns(&meta)],|r| Ok(ReplayGainInfo{
                track_gain_db:r.get(0)?,track_peak:r.get(1)?,album_gain_db:r.get(2)?,album_peak:r.get(3)?
            })).ok()
    })
}

#[derive(serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum GainAction {
    Status,
    Start,
    Cancel,
}
#[derive(Default, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GainProgress {
    running: bool,
    cancelled: bool,
    processed: u32,
    total: u32,
    analyzed: u32,
    failed: u32,
    error: bool,
}

#[derive(Default)]
struct Job {
    library: Option<(Uuid, String)>,
    progress: GainProgress,
    cancel: Arc<AtomicBool>,
}
#[derive(Clone, Default)]
pub struct Jobs(Arc<Mutex<Job>>);
impl Jobs {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Job>, String> {
        self.0
            .lock()
            .map_err(|_| "Volume analysis unavailable".into())
    }
    pub fn request(
        &self,
        state: AppState,
        id: Uuid,
        hash: String,
        action: GainAction,
    ) -> Result<GainProgress, String> {
        let key = (id, hash);
        if !matches!(action, GainAction::Start) {
            let job = self.lock()?;
            if job.library.as_ref() != Some(&key) {
                return Ok(GainProgress::default());
            }
            if matches!(action, GainAction::Cancel) && job.progress.running {
                job.cancel.store(true, Ordering::Relaxed);
            }
            return Ok(job.progress.clone());
        }
        let generation = state.generation();
        let lib = state
            .active_library()?
            .filter(|l| {
                l.summary.library_id == id
                    && l.summary.root_instance_hash == key.1
                    && l.summary.status == crate::domain::track::LibraryStatus::Ready
            })
            .ok_or("Library unavailable")?;
        lib.check_drive()?;
        let mut job = self.lock()?;
        if job.progress.running {
            if job.library.as_ref() == Some(&key) {
                return Ok(job.progress.clone());
            }
            return Err("Volume analysis stopping".into());
        }
        let progress = GainProgress {
            running: true,
            total: lib.summary.track_count,
            ..Default::default()
        };
        *job = Job {
            library: Some(key),
            progress: progress.clone(),
            ..Default::default()
        };
        let worker = self.clone();
        let flag = job.cancel.clone();
        std::thread::Builder::new()
            .name("basis-loudness".into())
            .spawn(move || {
                let stopped =
                    || flag.load(Ordering::Relaxed) || !state.is_generation_current(generation);
                let report = |progress: &GainProgress| {
                    if let Ok(mut job) = worker.lock() {
                        job.progress = progress.clone();
                    }
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    analyze(&lib, &stopped, report)
                }));
                if let Ok(mut job) = worker.lock() {
                    job.progress.running = false;
                    job.progress.cancelled = stopped();
                    job.progress.error = !job.progress.cancelled && !matches!(result, Ok(Ok(())));
                }
            })
            .map_err(|e| {
                job.progress.running = false;
                e.to_string()
            })?;
        Ok(progress)
    }
}

#[derive(PartialEq)]
struct Track {
    path: String,
    size: i64,
    modified: i64,
    cached: bool,
}
fn tracks(db: &Connection, key: &str) -> rusqlite::Result<Vec<Track>> {
    let mut stmt=db.prepare_cached("SELECT t.rel_path,t.file_size,t.mtime_ns,g.path IS NOT NULL FROM tracks t
        LEFT JOIN replay_gain g ON t.rel_path=g.path AND g.size=t.file_size AND g.modified=t.mtime_ns AND g.album_key=t.album_key
        WHERE t.album_key=? ORDER BY t.rel_path")?;
    let rows = stmt.query_map([key], |r| {
        Ok(Track {
            path: r.get(0)?,
            size: r.get(1)?,
            modified: r.get(2)?,
            cached: r.get(3)?,
        })
    })?;
    rows.collect()
}

fn db_err(e: rusqlite::Error) -> String {
    e.to_string()
}
fn analyze(
    lib: &ActiveLibrary,
    stopped: &dyn Fn() -> bool,
    report: impl Fn(&GainProgress),
) -> Result<(), String> {
    let mut db = lib.database.connect()?;
    let mut progress = GainProgress {
        running: true,
        total: db
            .query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get(0))
            .map_err(db_err)?,
        ..Default::default()
    };
    report(&progress);
    let mut after = String::new();
    while !stopped() {
        let Some(key) = db
            .query_row(
                "SELECT album_key FROM tracks WHERE album_key>? ORDER BY album_key LIMIT 1",
                [&after],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(db_err)?
        else {
            break;
        };
        let group = tracks(&db, &key).map_err(db_err)?;
        after = key;
        if group.iter().all(|t| t.cached) {
            progress.processed += group.len() as u32;
            report(&progress);
            continue;
        }
        // Stop probing at the first missing scope. A mixed album needs all
        // tracks in its integrated loudness, including the already tagged ones.
        let fully_tagged = group.iter().all(|t| {
            !stopped()
                && std::panic::catch_unwind(|| {
                    let path = resolve_inside_root(&lib.root, &t.path).ok()?;
                    let tags = AnalysisDecoder::open(path.to_str()?).ok()?.replay_gain();
                    Some(tags.track_gain_db.is_some() && tags.album_gain_db.is_some())
                })
                .ok()
                .flatten()
                    == Some(true)
        });
        if fully_tagged {
            progress.processed += group.len() as u32;
            report(&progress);
            continue;
        }
        let mut album = None;
        let mut peak = 0.0_f32;
        let mut results = Vec::with_capacity(group.len());
        let mut complete = true;
        for track in &group {
            if stopped() {
                return Ok(());
            }
            let measured = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                measure(&lib.root, track, &mut album, stopped)
            }))
            .ok()
            .flatten();
            if stopped() {
                return Ok(());
            }
            if let Some((gain, maximum, missing)) = measured {
                peak = peak.max(maximum);
                if missing && gain.is_some() {
                    progress.analyzed += 1;
                }
                results.push(Some((gain, maximum)));
            } else {
                lib.check_drive()?;
                complete = false;
                progress.failed += 1;
                results.push(None);
                album = None;
            }
            progress.processed += 1;
            report(&progress);
        }
        if stopped() {
            break;
        }
        let album_gain = album.as_ref().filter(|_| complete).and_then(gain_db);
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_err)?;
        if tracks(&tx, &after).map_err(db_err)? != group {
            return Err("Library changed".into());
        }
        {
            let mut insert=tx.prepare_cached("INSERT OR REPLACE INTO replay_gain(path,size,modified,album_key,track_gain,track_peak,album_gain,album_peak) VALUES(?,?,?,?,?,?,?,?)").map_err(db_err)?;
            for (track, measurement) in group.iter().zip(results) {
                if let Some((gain, maximum)) = measurement {
                    insert
                        .execute(params![
                            track.path,
                            track.size,
                            track.modified,
                            after,
                            gain,
                            maximum,
                            album_gain,
                            complete.then_some(peak)
                        ])
                        .map_err(db_err)?;
                }
            }
        }
        tx.commit().map_err(db_err)?;
    }
    Ok(())
}

fn gain_db(meter: &EbuR128) -> Option<f32> {
    let gain = (-18.0 - meter.loudness_global().ok()?) as f32;
    (gain.is_finite() && gain.abs() <= 60.0).then_some(gain)
}
fn measure(
    root: &Path,
    track: &Track,
    album: &mut Option<EbuR128>,
    stopped: &dyn Fn() -> bool,
) -> Option<(Option<f32>, f32, bool)> {
    let path = resolve_inside_root(root, &track.path).ok()?;
    let matches = || {
        path.metadata().is_ok_and(|m| {
            m.is_file() && m.len() == track.size as u64 && modified_ns(&m) == track.modified
        })
    };
    if !matches() {
        return None;
    }
    let mut audio = AnalysisDecoder::open(path.to_str()?).ok()?;
    let tags = audio.replay_gain();
    let channels = audio.channels() as u32;
    let rate = audio.sample_rate();
    if !(1..=8).contains(&channels) || !(8000..=384000).contains(&rate) {
        return None;
    }
    let mode = Mode::I | Mode::HISTOGRAM;
    let mut meter = EbuR128::new(channels, rate, mode | Mode::SAMPLE_PEAK).ok()?;
    if let Some(acc) = album {
        acc.change_parameters(channels, rate).ok()?;
    } else {
        *album = Some(EbuR128::new(channels, rate, mode).ok()?);
    }
    let accumulator = album.as_mut()?;
    let mut frames = 0u64;
    while let Some(data) = audio.next_packet().ok()? {
        if stopped()
            || data.iter().any(|v| !v.is_finite())
            || !data.len().is_multiple_of(channels as usize)
        {
            return None;
        }
        frames += (data.len() / channels as usize) as u64;
        meter.add_frames_f32(data).ok()?;
        accumulator.add_frames_f32(data).ok()?;
    }
    if frames == 0 || !matches() {
        return None;
    }
    let mut peak = 0.0_f32;
    for i in 0..channels {
        peak = peak.max(meter.sample_peak(i).ok()? as f32);
    }
    Some((
        gain_db(&meter),
        peak,
        tags.track_gain_db.is_none() || tags.album_gain_db.is_none(),
    ))
}

#[cfg(test)]
mod tests;
