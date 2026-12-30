use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    thread,
    time::{Duration, Instant},
};

use lofty::{file::TaggedFileExt, tag::ItemKey};
use reqwest::{blocking::Client, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    domain::{
        lyrics::{
            LyricSources, LyricsCandidate, LyricsDocument, LyricsMatchConfidence,
            LyricsPreferenceState, LyricsResolution, LyricsSearchQuery, LyricsSelection,
            LyricsSource,
        },
        query::TrackDto,
    },
    portable::{paths::resolve_inside_root, workspace::write_atomic_bytes},
};

use super::{
    lrc::parse_lrc,
    matcher::{
        evaluate_candidate, has_plain_lyrics, has_synced_lyrics, select_remote_match,
        EvaluatedCandidate, LrclibTrack, RemoteMatch,
    },
};

const LRCLIB_BASE_URL: &str = "https://lrclib.net";
const NO_LOCAL_LYRICS: &str = "No lyrics stored locally.";
const MAX_LYRICS_BYTES: usize = 1024 * 1024;
const REQUEST_INTERVAL: Duration = Duration::from_millis(250);
const PREFERENCE_SCHEMA_VERSION: u32 = 1;
const PROVIDER_CACHE_SCHEMA_VERSION: u32 = 1;
const MAX_PREFERENCE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_PROVIDER_CACHE_BYTES: usize = 8 * 1024 * 1024;
const MAX_PROVIDER_CACHE_ENTRIES: usize = 64;
const MAX_REMOTE_RESULTS: usize = 50;
pub const MAX_OFFSET_MS: i32 = 15_000;

#[derive(Debug, Clone, Deserialize, Serialize)]
struct LyricsPreferenceFile {
    schema_version: u32,
    track_id: Uuid,
    rel_path: String,
    recording: RecordingIdentity,
    offset_ms: i32,
    selected: Option<SelectedLyrics>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
struct RecordingIdentity {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    duration_ms: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct SelectedLyrics {
    source: LyricsSource,
    provider_id: u32,
    track_name: String,
    artist_name: String,
    album_name: String,
    duration_seconds: f64,
    document: LyricsDocument,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct ProviderCache {
    schema_version: u32,
    entries: Vec<ProviderCacheEntry>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct ProviderCacheEntry {
    key: String,
    stored_at: i64,
    primary: Option<LrclibTrack>,
    results: Vec<LrclibTrack>,
}

type FileStamp = (u64, std::time::SystemTime);
fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

#[derive(Default)]
struct CachedProvider {
    data: Option<ProviderCache>,
    stamp: Option<FileStamp>,
}
struct Embedded {
    path: PathBuf,
    stamp: FileStamp,
    document: Option<LyricsDocument>,
}

#[derive(Default)]
struct Lookup {
    gate: Mutex<()>,
    foreground: [AtomicU64; 4],
}

pub struct LyricsService {
    sources: Mutex<LyricSources>,
    client: Client,
    base_url: String,
    network_gate: Mutex<Option<Instant>>,
    provider_cache_path: PathBuf,
    provider_cache_gate: Mutex<CachedProvider>,
    embedded: Mutex<VecDeque<Embedded>>,
    lookups: Mutex<HashMap<String, Weak<Lookup>>>,
    prefetch_generation: AtomicU64,
    visible_request: [AtomicU64; 3],
    request_serial: AtomicU64,
}

impl LyricsService {
    pub fn new(app_data_dir: &Path) -> Result<Self, String> {
        let service = Self::with_paths(
            LRCLIB_BASE_URL,
            app_data_dir.join("basis/lyrics/provider-cache.json"),
        )?;
        let policy = crate::local_settings::lyrics_prefetch_policy(app_data_dir)
            .ok()
            .and_then(|p| p.sources)
            .unwrap_or_else(|| LyricSources {
                online: false,
                ..Default::default()
            });
        service.set_sources(policy)?;
        Ok(service)
    }

    #[cfg(test)]
    fn with_base_url(base_url: &str) -> Result<Self, String> {
        Self::with_paths(
            base_url,
            std::env::temp_dir().join(format!("basis-lyrics-cache-{}.json", Uuid::new_v4())),
        )
    }

    fn with_paths(base_url: &str, provider_cache_path: PathBuf) -> Result<Self, String> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .user_agent(format!(
                "Basis/{} (https://github.com/JoaEinsson/Basis)",
                env!("CARGO_PKG_VERSION")
            ))
            .build()
            .map_err(|error| format!("Could not initialize the lyrics provider: {error}"))?;
        Ok(Self {
            sources: Default::default(),
            client,
            base_url: base_url.trim_end_matches('/').to_owned(),
            network_gate: Mutex::new(None),
            provider_cache_path,
            provider_cache_gate: Default::default(),
            embedded: Default::default(),
            lookups: Default::default(),
            prefetch_generation: AtomicU64::new(0),
            visible_request: Default::default(),
            request_serial: AtomicU64::new(0),
        })
    }

    // Each WebView starts its own JS counter. Include a generation so a reopened
    // display cannot accidentally reactivate an old request for a different song.
    fn slot(label: &str) -> usize {
        match label {
            "floating" => 1,
            "presentation" => 2,
            _ => 0,
        }
    }
    pub fn begin_visible(&self, label: &str, id: u32) -> u64 {
        let slot = Self::slot(label);
        let generation = self.request_serial.fetch_add(1, Ordering::SeqCst) & 0x3fff_ffff;
        let request = (generation << 34) | ((slot as u64) << 32) | u64::from(id);
        self.visible_request[slot].store(request, Ordering::SeqCst);
        request
    }
    pub fn cancel_visible(&self, label: &str, id: u32) {
        let slot = &self.visible_request[Self::slot(label)];
        let active = slot.load(Ordering::SeqCst);
        if active as u32 == id {
            // Only clear the observed generation, even if a reopened view reuses the ID.
            let _ = slot.compare_exchange(active, 0, Ordering::SeqCst, Ordering::SeqCst);
        }
    }
    pub fn close_display(&self, label: &str) {
        self.visible_request[Self::slot(label)].store(0, Ordering::SeqCst);
    }
    fn is_visible(&self, request: u64) -> bool {
        request == u64::MAX
            || (request != 0
                && self
                    .visible_request
                    .get(((request >> 32) & 3) as usize)
                    .is_some_and(|active| active.load(Ordering::SeqCst) == request))
    }
    fn has_consumer(&self, lookup: &Lookup) -> bool {
        lookup
            .foreground
            .iter()
            .any(|request| self.is_visible(request.load(Ordering::SeqCst)))
    }

    // Explicit selection resets are independent of the current page request.
    fn resolve(
        &self,
        root: &Path,
        track: &TrackDto,
        allow_network: bool,
    ) -> Result<LyricsResolution, String> {
        self.resolve_visible(root, track, allow_network, u64::MAX)
    }

    pub fn resolve_visible(
        &self,
        root: &Path,
        track: &TrackDto,
        allow_network: bool,
        request: u64,
    ) -> Result<LyricsResolution, String> {
        let current = || {
            if self.is_visible(request) {
                Ok(())
            } else {
                Err("Lyrics request was superseded".to_owned())
            }
        };
        current()?;
        let audio_path = resolve_inside_root(root, &track.rel_path)?;
        let (preference, preference_warning) = match read_preference(root, track) {
            Ok(preference) => (preference, None),
            Err(error) => (
                None,
                Some(format!(
                    "The saved lyric preference was ignored without changing it: {error}"
                )),
            ),
        };
        if let Ok(sheet) = super::notes::notes_at(root, track, None) {
            if !sheet.lines.is_empty() {
                return Ok(decorate_resolution(
                    LyricsResolution::found(LyricsDocument {
                        source: LyricsSource::Portable,
                        synced: true,
                        instrumental: false,
                        lines: sheet.lines,
                        plain_text: None,
                    }),
                    preference.as_ref(),
                    preference_warning.as_deref(),
                ));
            }
        }
        if let Some(selected) = preference
            .as_ref()
            .and_then(|value| value.selected.as_ref())
        {
            return Ok(decorate_resolution(
                LyricsResolution::found(selected.document.clone()),
                preference.as_ref(),
                preference_warning.as_deref(),
            ));
        }
        if let Some(document) = resolve_local(self, root, &audio_path, &track.rel_path)? {
            return Ok(decorate_resolution(
                LyricsResolution::found(document),
                preference.as_ref(),
                preference_warning.as_deref(),
            ));
        }
        // Cached matches remain available offline, even with lookup disabled.
        let online = allow_network && self.sources()?.online;
        let cache_key = match automatic_cache_key(track) {
            Ok(key) => key,
            Err(message) => {
                return Ok(decorate_resolution(
                    LyricsResolution::unavailable(if online { &message } else { NO_LOCAL_LYRICS }),
                    preference.as_ref(),
                    preference_warning.as_deref(),
                ))
            }
        };
        current()?;
        if let Some(entry) = self.cached_entry(&cache_key)? {
            return self
                .resolve_provider_entry(root, &audio_path, track, entry, true)
                .map(|resolution| {
                    decorate_resolution(
                        resolution,
                        preference.as_ref(),
                        preference_warning.as_deref(),
                    )
                });
        }
        if !online {
            return Ok(decorate_resolution(
                LyricsResolution::unavailable(NO_LOCAL_LYRICS),
                preference.as_ref(),
                preference_warning.as_deref(),
            ));
        }
        let lookup = self.lookup(&cache_key)?;
        lookup.foreground[((request >> 32) & 3) as usize].store(request, Ordering::SeqCst);
        let _gate = lookup
            .gate
            .lock()
            .map_err(|_| "Lyrics lookup failed".to_owned())?;
        current()?;
        let entry = match self.cached_entry(&cache_key)? {
            Some(entry) => entry,
            None => {
                let entry = self.fetch_automatic(track, None, &lookup)?;
                if self.has_consumer(&lookup) {
                    let _ = self.store_cache_entry(entry.clone());
                }
                entry
            }
        };
        drop(_gate);
        current()?;
        self.resolve_provider_entry(root, &audio_path, track, entry, true)
            .map(|resolution| {
                decorate_resolution(
                    resolution,
                    preference.as_ref(),
                    preference_warning.as_deref(),
                )
            })
    }

    pub fn choose_candidate(
        &self,
        root: &Path,
        track: &TrackDto,
        candidate_id: u32,
    ) -> Result<LyricsResolution, String> {
        let _audio_path = resolve_inside_root(root, &track.rel_path)?;
        let result = match self.cached_candidate(candidate_id)? {
            Some(result) => result,
            None => {
                let endpoint = format!("{}/api/get/{candidate_id}", self.base_url);
                let Some(result) = self.request_json::<LrclibTrack>(&endpoint, &[])? else {
                    return Ok(LyricsResolution::unavailable(
                        "That LRCLIB result is no longer available.",
                    ));
                };
                result
            }
        };
        let Some(document) = document_from_result(&result)? else {
            return Ok(LyricsResolution::unavailable(
                "The selected LRCLIB result does not contain usable lyrics.",
            ));
        };
        let current = read_preference(root, track)?;
        let offset_ms = current.as_ref().map_or(0, |value| value.offset_ms);
        let selected = SelectedLyrics::new(&result, document.clone());
        let preference = preference_file(track, offset_ms, Some(selected));
        write_preference(root, track, &preference)?;
        Ok(LyricsResolution::found(document).with_preference(preference_state(Some(&preference))))
    }

    pub fn search(
        &self,
        root: &Path,
        track: &TrackDto,
        query: LyricsSearchQuery,
    ) -> Result<LyricsResolution, String> {
        let query = validate_manual_query(query)?;
        let key = manual_cache_key(&query)?;
        let results = if let Some(entry) = self.cached_entry(&key)? {
            entry.results
        } else {
            let request = manual_query_parameters(&query);
            let search_endpoint = format!("{}/api/search", self.base_url);
            let mut results = self
                .request_json::<Vec<LrclibTrack>>(&search_endpoint, &request)?
                .unwrap_or_default();
            results.truncate(MAX_REMOTE_RESULTS);
            let _ = self.store_cache_entry(ProviderCacheEntry {
                key,
                stored_at: now_timestamp(),
                primary: None,
                results: results.clone(),
            });
            results
        };
        let mut candidates = results
            .into_iter()
            .filter(|candidate| {
                candidate.instrumental
                    || has_synced_lyrics(candidate)
                    || has_plain_lyrics(candidate)
            })
            .map(|candidate| {
                manual_candidate_from(
                    track,
                    query.duration_seconds.map(|seconds| seconds * 1000.0),
                    candidate,
                )
            })
            .collect::<Vec<_>>();
        candidates.sort_by(|left, right| {
            left.duration_delta_ms
                .cmp(&right.duration_delta_ms)
                .then_with(|| right.has_synced_lyrics.cmp(&left.has_synced_lyrics))
                .then_with(|| left.id.cmp(&right.id))
        });
        let preference = read_preference(root, track)?;
        if candidates.is_empty() {
            return Ok(LyricsResolution::unavailable(
                "No LRCLIB results matched that manual search.",
            )
            .with_preference(preference_state(preference.as_ref())));
        }
        Ok(LyricsResolution {
            document: None,
            candidates,
            message: None,
            offset_ms: preference.as_ref().map_or(0, |value| value.offset_ms),
            selection: preference.as_ref().and_then(selection_from_preference),
        })
    }

    pub fn set_offset(
        &self,
        root: &Path,
        track: &TrackDto,
        offset_ms: i32,
    ) -> Result<LyricsPreferenceState, String> {
        if !(-MAX_OFFSET_MS..=MAX_OFFSET_MS).contains(&offset_ms) {
            return Err(format!(
                "Lyrics offset must stay between -{} and +{} milliseconds",
                MAX_OFFSET_MS, MAX_OFFSET_MS
            ));
        }
        let existing = read_preference(root, track)?;
        let selected = existing.and_then(|value| value.selected);
        let preference = preference_file(track, offset_ms, selected);
        write_preference(root, track, &preference)?;
        Ok(preference_state(Some(&preference)))
    }

    pub fn clear_selection(
        &self,
        root: &Path,
        track: &TrackDto,
    ) -> Result<LyricsResolution, String> {
        let existing = read_preference(root, track)?;
        let offset_ms = existing.as_ref().map_or(0, |value| value.offset_ms);
        write_preference(root, track, &preference_file(track, offset_ms, None))?;
        self.resolve(root, track, true)
    }

    fn lookup(&self, key: &str) -> Result<Arc<Lookup>, String> {
        let mut requests = self
            .lookups
            .lock()
            .map_err(|_| "Lyrics lookup failed".to_owned())?;
        requests.retain(|_, weak| weak.strong_count() > 0);
        if let Some(existing) = requests.get(key).and_then(Weak::upgrade) {
            return Ok(existing);
        }
        let lookup = Arc::new(Lookup::default());
        requests.insert(key.to_owned(), Arc::downgrade(&lookup));
        Ok(lookup)
    }

    fn embedded_lyrics(&self, path: &Path) -> Option<LyricsDocument> {
        let stamp = file_stamp(path)?;
        let mut recent = self.embedded.lock().ok()?;
        if let Some(hit) = recent.iter().find(|e| e.path == path && e.stamp == stamp) {
            return hit.document.clone();
        }
        // The three displays can open on the same track at once. Only the first
        // cache miss reads its tags. Network requests never hold this lock.
        let document = read_embedded(path);
        recent.retain(|e| e.path != path);
        recent.push_front(Embedded {
            path: path.to_owned(),
            stamp,
            document: document.clone(),
        });
        recent.truncate(3);
        document
    }

    pub fn set_sources(&self, sources: LyricSources) -> Result<(), String> {
        sources.validate()?;
        *self
            .sources
            .lock()
            .map_err(|_| "Lyrics settings unavailable")? = sources;
        self.cancel_prefetch();
        Ok(())
    }
    fn sources(&self) -> Result<LyricSources, String> {
        self.sources
            .lock()
            .map(|s| s.clone())
            .map_err(|_| "Lyrics settings unavailable".into())
    }
    pub fn find_local(
        &self,
        root: &Path,
        track: &TrackDto,
        term: &str,
        embedded: bool,
    ) -> Option<String> {
        let audio = resolve_inside_root(root, &track.rel_path).ok()?;
        let excerpt = |line: &str| {
            let normalized = crate::domain::metadata::comparison_key(line);
            let i = normalized.find(term)?;
            let start = normalized[..i].chars().count().saturating_sub(40);
            Some(line.chars().skip(start).take(150).collect::<String>())
        };
        let find = |doc: LyricsDocument| {
            doc.lines
                .iter()
                .find_map(|l| excerpt(&l.text))
                .or_else(|| doc.plain_text?.lines().find_map(excerpt))
        };
        if let Ok(sheet) = super::notes::notes_at(root, track, None) {
            if let Some(hit) = sheet
                .lines
                .iter()
                .chain(sheet.translations.iter())
                .find_map(|l| excerpt(&l.text))
            {
                return Some(hit);
            }
        }
        if let Ok(Some(pref)) = read_preference(root, track) {
            if let Some(hit) = pref.selected.and_then(|s| find(s.document)) {
                return Some(hit);
            }
        }
        read_local(root, &audio.with_extension("lrc"), LyricsSource::Sidecar)
            .and_then(find)
            .or_else(|| read_subtitles(root, &audio).and_then(find))
            .or_else(|| {
                read_local(
                    root,
                    &readable_mirror(root, &track.rel_path).ok()?,
                    LyricsSource::Portable,
                )
                .and_then(find)
            })
            .or_else(|| {
                if embedded {
                    self.embedded_lyrics(&audio).and_then(find)
                } else {
                    None
                }
            })
    }
    pub fn preview(&self, id: u32) -> Result<LyricsDocument, String> {
        let result = self.cached_candidate(id)?.ok_or("Run the search again")?;
        document_from_result(&result)?.ok_or_else(|| "No lyrics in this result".into())
    }
    pub fn begin_prefetch(&self) -> u64 {
        self.prefetch_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn cancel_prefetch(&self) {
        self.prefetch_generation.fetch_add(1, Ordering::SeqCst);
    }

    pub fn prefetch(&self, root: &Path, track: &TrackDto, generation: u64) -> Result<bool, String> {
        self.ensure_prefetch_current(Some(generation))?;
        let audio_path = resolve_inside_root(root, &track.rel_path)?;
        if !self.sources()?.online
            || !super::notes::notes_at(root, track, None)?.lines.is_empty()
            || read_preference(root, track)?
                .and_then(|value| value.selected)
                .is_some()
            || resolve_local(self, root, &audio_path, &track.rel_path)?.is_some()
        {
            return Ok(false);
        }
        let key = automatic_cache_key(track)?;
        let lookup = self.lookup(&key)?;
        let _gate = lookup
            .gate
            .lock()
            .map_err(|_| "Lyrics lookup failed".to_owned())?;
        self.ensure_prefetch_current(Some(generation))?;
        if self.cached_entry(&key)?.is_some() {
            return Ok(false);
        }
        let entry = self.fetch_automatic(track, Some(generation), &lookup)?;
        if !self.prefetch_is_current(generation) && !self.has_consumer(&lookup) {
            return Ok(false);
        }
        self.store_cache_entry(entry)?;
        Ok(true)
    }

    fn fetch_automatic(
        &self,
        track: &TrackDto,
        generation: Option<u64>,
        lookup: &Lookup,
    ) -> Result<ProviderCacheEntry, String> {
        let current = || {
            if self.has_consumer(lookup) {
                Ok(())
            } else if generation.is_none() {
                Err("Lyrics request was superseded".to_owned())
            } else {
                self.ensure_prefetch_current(generation)
            }
        };
        current()?;
        let (title, artist) = automatic_identity(track)?;
        let key = automatic_cache_key(track)?;
        let exact_query = automatic_query_parameters(track, title, artist);
        let get_endpoint = format!("{}/api/get", self.base_url);
        let primary = self.request_while::<LrclibTrack>(&get_endpoint, &exact_query, &current)?;
        current()?;
        if matches!(
            select_remote_match(track, primary.clone(), Vec::new()),
            RemoteMatch::Selected(_)
        ) {
            return Ok(ProviderCacheEntry {
                key,
                stored_at: now_timestamp(),
                primary,
                results: Vec::new(),
            });
        }
        let search_endpoint = format!("{}/api/search", self.base_url);
        let search_query = vec![
            ("track_name", title.to_owned()),
            ("artist_name", artist.to_owned()),
        ];
        let mut results =
            match self.request_while::<Vec<LrclibTrack>>(&search_endpoint, &search_query, &current)
            {
                Ok(results) => results.unwrap_or_default(),
                Err(error) => {
                    if let Some(fallback) = primary.as_ref().filter(|item| {
                        (has_plain_lyrics(item) || item.instrumental)
                            && evaluate_candidate(track, (*item).clone()).is_some()
                    }) {
                        let _ = fallback;
                        return Ok(ProviderCacheEntry {
                            key,
                            stored_at: now_timestamp(),
                            primary,
                            results: Vec::new(),
                        });
                    }
                    return Err(error);
                }
            };
        current()?;
        results.truncate(MAX_REMOTE_RESULTS);
        Ok(ProviderCacheEntry {
            key,
            stored_at: now_timestamp(),
            primary,
            results,
        })
    }

    fn resolve_provider_entry(
        &self,
        root: &Path,
        audio_path: &Path,
        track: &TrackDto,
        entry: ProviderCacheEntry,
        persist: bool,
    ) -> Result<LyricsResolution, String> {
        match select_remote_match(track, entry.primary, entry.results) {
            RemoteMatch::Selected(candidate) => {
                self.finish_remote(root, audio_path, track, candidate.record, persist)
            }
            RemoteMatch::Candidates(matching) => Ok(LyricsResolution {
                document: None,
                candidates: matching.into_iter().map(candidate_from).collect(),
                message: Some(
                    "More than one LRCLIB result is plausible. Review the match evidence."
                        .to_owned(),
                ),
                offset_ms: 0,
                selection: None,
            }),
            RemoteMatch::Fallback {
                fallback,
                alternatives,
            } => {
                let mut resolution =
                    self.finish_remote(root, audio_path, track, fallback, persist)?;
                resolution.candidates = alternatives.into_iter().map(candidate_from).collect();
                resolution.message = Some(
                    "Plain lyrics are shown. Synchronized alternatives need confirmation."
                        .to_owned(),
                );
                Ok(resolution)
            }
            RemoteMatch::Unavailable => Ok(LyricsResolution::unavailable(
                "No matching lyrics were found on LRCLIB.",
            )),
        }
    }

    fn finish_remote(
        &self,
        root: &Path,
        audio_path: &Path,
        track: &TrackDto,
        result: LrclibTrack,
        persist: bool,
    ) -> Result<LyricsResolution, String> {
        let Some(document) = document_from_result(&result)? else {
            return Ok(LyricsResolution::unavailable(
                "The matching LRCLIB entry does not contain lyrics.",
            ));
        };
        let mut resolution = LyricsResolution::found(document.clone());
        if persist && document.synced {
            if let Some(contents) = result.synced_lyrics.as_deref() {
                if let Err(error) = persist_synced(root, audio_path, track, contents) {
                    resolution.message = Some(format!(
                        "Lyrics are available, but could not be saved for offline use: {error}"
                    ));
                }
            }
        }
        Ok(resolution)
    }

    fn ensure_prefetch_current(&self, generation: Option<u64>) -> Result<(), String> {
        if generation.is_some_and(|value| !self.prefetch_is_current(value)) {
            return Err("Lyrics prefetch was superseded".to_owned());
        }
        Ok(())
    }

    fn prefetch_is_current(&self, generation: u64) -> bool {
        self.prefetch_generation.load(Ordering::SeqCst) == generation
    }

    fn provider_cache(&self) -> Result<std::sync::MutexGuard<'_, CachedProvider>, String> {
        let mut guard = self
            .provider_cache_gate
            .lock()
            .map_err(|_| "Lyrics cache unavailable".to_owned())?;
        let stamp = file_stamp(&self.provider_cache_path);
        if guard.data.is_none() || guard.stamp != stamp {
            guard.data = Some(read_provider_cache(&self.provider_cache_path)?);
            guard.stamp = stamp;
        }
        Ok(guard)
    }

    fn cached_entry(&self, key: &str) -> Result<Option<ProviderCacheEntry>, String> {
        let cache = self.provider_cache()?;
        Ok(cache
            .data
            .as_ref()
            .and_then(|data| data.entries.iter().find(|entry| entry.key == key).cloned()))
    }

    fn cached_candidate(&self, id: u32) -> Result<Option<LrclibTrack>, String> {
        let cache = self.provider_cache()?;
        Ok(cache.data.as_ref().and_then(|data| {
            data.entries
                .iter()
                .flat_map(|entry| entry.primary.iter().chain(&entry.results))
                .find(|candidate| candidate.id == id)
                .cloned()
        }))
    }

    fn store_cache_entry(&self, entry: ProviderCacheEntry) -> Result<(), String> {
        let mut guard = self.provider_cache()?;
        let cache = guard.data.get_or_insert_with(ProviderCache::default);
        cache.entries.retain(|candidate| candidate.key != entry.key);
        cache.entries.push(entry);
        cache.entries.sort_by_key(|candidate| candidate.stored_at);
        while cache.entries.len() > MAX_PROVIDER_CACHE_ENTRIES {
            cache.entries.remove(0);
        }
        if let Err(error) = write_bounded_provider_cache(&self.provider_cache_path, cache) {
            guard.data = None;
            return Err(error);
        }
        guard.stamp = file_stamp(&self.provider_cache_path);
        Ok(())
    }

    fn request_json<T: DeserializeOwned>(
        &self,
        endpoint: &str,
        query: &[(&str, String)],
    ) -> Result<Option<T>, String> {
        self.request_while(endpoint, query, &|| Ok(()))
    }

    fn request_while<T: DeserializeOwned>(
        &self,
        endpoint: &str,
        query: &[(&str, String)],
        current: &impl Fn() -> Result<(), String>,
    ) -> Result<Option<T>, String> {
        {
            let mut last_started = self.network_gate.lock().map_err(|_| {
                "The lyrics provider is unavailable after an internal failure".to_owned()
            })?;
            if let Some(last) = *last_started {
                let elapsed = last.elapsed();
                if elapsed < REQUEST_INTERVAL {
                    thread::sleep(REQUEST_INTERVAL - elapsed);
                }
            }
            current()?;
            if !self.sources()?.online {
                return Err("LRCLIB is off".into());
            }
            *last_started = Some(Instant::now());
        }

        (|| {
            let response = self
                .client
                .get(endpoint)
                .query(query)
                .send()
                .map_err(|error| format!("LRCLIB request failed: {error}"))?;
            if response.status() == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                let retry_after = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("a short delay");
                return Err(format!(
                    "LRCLIB is rate limiting requests. Retry after {retry_after}."
                ));
            }
            if !response.status().is_success() {
                return Err(format!("LRCLIB returned HTTP status {}", response.status()));
            }
            if response
                .content_length()
                .is_some_and(|length| length > MAX_LYRICS_BYTES as u64)
            {
                return Err("LRCLIB response exceeds the 1 MiB safety limit".to_owned());
            }
            let mut bytes = Vec::new();
            response
                .take((MAX_LYRICS_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
                .map_err(|error| format!("Could not read LRCLIB response: {error}"))?;
            if bytes.len() > MAX_LYRICS_BYTES {
                return Err("LRCLIB response exceeds the 1 MiB safety limit".to_owned());
            }
            serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|error| format!("LRCLIB returned invalid data: {error}"))
        })()
    }
}

impl SelectedLyrics {
    fn new(result: &LrclibTrack, document: LyricsDocument) -> Self {
        Self {
            source: LyricsSource::Lrclib,
            provider_id: result.id,
            track_name: result.track_name.clone(),
            artist_name: result.artist_name.clone(),
            album_name: result.album_name.clone(),
            duration_seconds: result.duration,
            document,
        }
    }
}

fn automatic_identity(track: &TrackDto) -> Result<(&str, &str), String> {
    let title = track
        .title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let artist = track
        .artist
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match (title, artist) {
        (Some(title), Some(artist)) => Ok((title, artist)),
        _ => Err("Search by title and artist to find lyrics.".to_owned()),
    }
}

fn automatic_query_parameters<'a>(
    track: &TrackDto,
    title: &'a str,
    artist: &'a str,
) -> Vec<(&'static str, String)> {
    let mut query = vec![
        ("track_name", title.to_owned()),
        ("artist_name", artist.to_owned()),
    ];
    if let Some(album) = track
        .album
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        query.push(("album_name", album.to_owned()));
    }
    if let Some(duration_ms) = track
        .duration_ms
        .filter(|value| value.is_finite() && *value >= 0.0)
    {
        query.push(("duration", format!("{:.3}", duration_ms / 1000.0)));
    }
    query
}

fn validate_manual_query(mut query: LyricsSearchQuery) -> Result<LyricsSearchQuery, String> {
    query.track_name = bounded_query_value("Track title", query.track_name)?;
    query.artist_name = bounded_query_value("Artist", query.artist_name)?;
    query.album_name = query
        .album_name
        .map(|value| bounded_optional_query_value("Album", value))
        .transpose()?
        .flatten();
    if query
        .duration_seconds
        .is_some_and(|value| !value.is_finite() || !(0.0..=86_400.0).contains(&value))
    {
        return Err("Duration must be between 0 and 86400 seconds".to_owned());
    }
    Ok(query)
}

fn bounded_query_value(label: &str, value: String) -> Result<String, String> {
    let value = value.trim().to_owned();
    if value.is_empty() {
        return Err(format!("{label} is required"));
    }
    if value.chars().count() > 256 {
        return Err(format!("{label} exceeds 256 characters"));
    }
    Ok(value)
}

fn bounded_optional_query_value(label: &str, value: String) -> Result<Option<String>, String> {
    let value = value.trim().to_owned();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > 256 {
        return Err(format!("{label} exceeds 256 characters"));
    }
    Ok(Some(value))
}

fn manual_query_parameters(query: &LyricsSearchQuery) -> Vec<(&'static str, String)> {
    let mut request = vec![
        ("track_name", query.track_name.clone()),
        ("artist_name", query.artist_name.clone()),
    ];
    if let Some(album) = query.album_name.as_ref() {
        request.push(("album_name", album.clone()));
    }
    request
}

fn automatic_cache_key(track: &TrackDto) -> Result<String, String> {
    let (title, artist) = automatic_identity(track)?;
    cache_key(
        "automatic",
        &serde_json::json!({
            "title": title,
            "artist": artist,
            "album": track.album,
            "durationMs": track.duration_ms,
        }),
    )
}

fn manual_cache_key(query: &LyricsSearchQuery) -> Result<String, String> {
    cache_key("manual", query)
}

fn cache_key(kind: &str, value: &impl Serialize) -> Result<String, String> {
    let serialized = serde_json::to_vec(value)
        .map_err(|error| format!("Could not encode lyrics cache identity: {error}"))?;
    Ok(format!("{kind}:{}", blake3::hash(&serialized).to_hex()))
}

fn now_timestamp() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

fn read_provider_cache(path: &Path) -> Result<ProviderCache, String> {
    if !path.is_file() {
        return Ok(ProviderCache {
            schema_version: PROVIDER_CACHE_SCHEMA_VERSION,
            entries: Vec::new(),
        });
    }
    let Ok(metadata) = fs::metadata(path) else {
        return Ok(ProviderCache::default());
    };
    if metadata.len() > MAX_PROVIDER_CACHE_BYTES as u64 {
        return Ok(ProviderCache {
            schema_version: PROVIDER_CACHE_SCHEMA_VERSION,
            entries: Vec::new(),
        });
    }
    let Ok(contents) = fs::read(path) else {
        return Ok(ProviderCache::default());
    };
    let Ok(mut cache) = serde_json::from_slice::<ProviderCache>(&contents) else {
        return Ok(ProviderCache {
            schema_version: PROVIDER_CACHE_SCHEMA_VERSION,
            entries: Vec::new(),
        });
    };
    if cache.schema_version != PROVIDER_CACHE_SCHEMA_VERSION {
        cache = ProviderCache {
            schema_version: PROVIDER_CACHE_SCHEMA_VERSION,
            entries: Vec::new(),
        };
    }
    cache.entries.truncate(MAX_PROVIDER_CACHE_ENTRIES);
    Ok(cache)
}

fn write_bounded_provider_cache(path: &Path, cache: &mut ProviderCache) -> Result<(), String> {
    cache.schema_version = PROVIDER_CACHE_SCHEMA_VERSION;
    loop {
        let mut bytes = serde_json::to_vec(cache)
            .map_err(|error| format!("Could not serialize lyric provider cache: {error}"))?;
        if bytes.len() < MAX_PROVIDER_CACHE_BYTES {
            bytes.push(b'\n');
            return write_atomic_bytes(path, &bytes);
        }
        if cache.entries.is_empty() {
            return Err("A lyric provider result exceeds the cache safety limit".to_owned());
        }
        cache.entries.remove(0);
    }
}

fn preference_file(
    track: &TrackDto,
    offset_ms: i32,
    selected: Option<SelectedLyrics>,
) -> LyricsPreferenceFile {
    LyricsPreferenceFile {
        schema_version: PREFERENCE_SCHEMA_VERSION,
        track_id: track.id,
        rel_path: track.rel_path.clone(),
        recording: recording_identity(track),
        offset_ms,
        selected,
    }
}

fn recording_identity(track: &TrackDto) -> RecordingIdentity {
    let (title, artist, album) = track.recording_credit();
    RecordingIdentity {
        title,
        artist,
        album,
        duration_ms: track.duration_ms,
    }
}

fn preference_state(preference: Option<&LyricsPreferenceFile>) -> LyricsPreferenceState {
    LyricsPreferenceState {
        offset_ms: preference.map_or(0, |value| value.offset_ms),
        selection: preference.and_then(selection_from_preference),
    }
}

fn decorate_resolution(
    mut resolution: LyricsResolution,
    preference: Option<&LyricsPreferenceFile>,
    warning: Option<&str>,
) -> LyricsResolution {
    resolution = resolution.with_preference(preference_state(preference));
    if let Some(warning) = warning {
        resolution.message = Some(match resolution.message.take() {
            Some(message) => format!("{message} {warning}"),
            None => warning.to_owned(),
        });
    }
    resolution
}

fn selection_from_preference(preference: &LyricsPreferenceFile) -> Option<LyricsSelection> {
    preference
        .selected
        .as_ref()
        .map(|selected| LyricsSelection {
            source: selected.source,
            provider_id: selected.provider_id,
            track_name: selected.track_name.clone(),
            artist_name: selected.artist_name.clone(),
            album_name: selected.album_name.clone(),
            duration_seconds: selected.duration_seconds,
        })
}

fn read_preference(root: &Path, track: &TrackDto) -> Result<Option<LyricsPreferenceFile>, String> {
    let path = preference_path(root, &track.rel_path)?;
    if !path.is_file() {
        return Ok(None);
    }
    let metadata = fs::metadata(&path)
        .map_err(|error| format!("Could not inspect the saved lyric choice: {error}"))?;
    if metadata.len() > MAX_PREFERENCE_BYTES {
        return Err("The saved lyric choice exceeds the safety limit".to_owned());
    }
    let contents = fs::read(&path)
        .map_err(|error| format!("Could not read the saved lyric choice: {error}"))?;
    let preference: LyricsPreferenceFile = serde_json::from_slice(&contents)
        .map_err(|error| format!("The saved lyric choice is invalid: {error}"))?;
    validate_preference(&preference)?;
    if preference.rel_path != track.rel_path || preference.recording != recording_identity(track) {
        return Ok(None);
    }
    Ok(Some(preference))
}

pub(crate) fn validate_saved(path: &Path, relative: &str) -> Result<(), String> {
    if relative.ends_with(".lrc") {
        return read_document(path, LyricsSource::Portable).map(|_| ());
    }
    let preference: LyricsPreferenceFile =
        crate::portable::workspace::read_json(path, "Lyric preference", MAX_PREFERENCE_BYTES)?;
    if relative != format!("lyrics/preferences/{}.json", preference.rel_path) {
        return Err("Invalid lyric preference path".into());
    }
    validate_preference(&preference)
}

fn validate_preference(preference: &LyricsPreferenceFile) -> Result<(), String> {
    if preference.schema_version != PREFERENCE_SCHEMA_VERSION {
        return Err(format!(
            "Saved lyric choice schema version {} is unsupported",
            preference.schema_version
        ));
    }
    if !(-MAX_OFFSET_MS..=MAX_OFFSET_MS).contains(&preference.offset_ms) {
        return Err("Saved lyric offset is outside the supported range".to_owned());
    }
    if preference.rel_path.len() > 16 * 1024 {
        return Err("Saved lyric track path exceeds the safety limit".to_owned());
    }
    if let Some(selected) = preference.selected.as_ref() {
        if selected.source != LyricsSource::Lrclib
            || selected.track_name.chars().count() > 512
            || selected.artist_name.chars().count() > 512
            || selected.album_name.chars().count() > 512
            || selected.document.lines.len() > 20_000
            || selected
                .document
                .plain_text
                .as_ref()
                .is_some_and(|value| value.len() > MAX_LYRICS_BYTES)
        {
            return Err("Saved lyric selection exceeds the safety limit".to_owned());
        }
    }
    Ok(())
}

fn write_preference(
    root: &Path,
    track: &TrackDto,
    preference: &LyricsPreferenceFile,
) -> Result<(), String> {
    validate_preference(preference)?;
    let path = preference_path(root, &track.rel_path)?;
    let mut bytes = serde_json::to_vec_pretty(preference)
        .map_err(|error| format!("Could not serialize the saved lyric choice: {error}"))?;
    if bytes.len() > MAX_PREFERENCE_BYTES as usize {
        return Err("Saved lyric choice exceeds the safety limit".to_owned());
    }
    bytes.push(b'\n');
    write_atomic_bytes(&path, &bytes)
}

pub(crate) fn reconnect(root: &Path, from: &str, track: &TrackDto) -> Result<(), String> {
    let relative = format!("lyrics/preferences/{from}.json");
    let old = root.join(".musiclib").join(&relative);
    if old.try_exists().map_err(|e| e.to_string())? {
        validate_saved(&old, &relative)?;
        let mut pref: LyricsPreferenceFile =
            crate::portable::workspace::read_json(&old, "Lyric preference", MAX_PREFERENCE_BYTES)?;
        let new = root
            .join(".musiclib/lyrics/preferences")
            .join(format!("{}.json", track.rel_path));
        if pref.recording != recording_identity(track)
            || new.try_exists().map_err(|e| e.to_string())?
        {
            return Err(crate::portable::relink::CONFLICT.into());
        }
        pref.rel_path = track.rel_path.clone();
        pref.track_id = track.id;
        crate::portable::workspace::write_bounded_json(&new, &pref, MAX_PREFERENCE_BYTES)?;
        fs::remove_file(old).map_err(|e| e.to_string())?;
    }
    let old = portable_lyrics_path(root, from)?;
    let new = portable_lyrics_path(root, &track.rel_path)?;
    if old != new && old.try_exists().map_err(|e| e.to_string())? {
        if new.try_exists().map_err(|e| e.to_string())? {
            return Err(crate::portable::relink::CONFLICT.into());
        }
        let text = super::notes::read_limited(&old, MAX_LYRICS_BYTES)?;
        write_atomic_bytes(&new, text.as_bytes())?;
        fs::remove_file(old).map_err(|e| e.to_string())?;
    }
    super::notes::reconnect(root, from, track)
}

fn preference_path(root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    let _ = resolve_inside_root(root, rel_path)?;
    let relative = Path::new(rel_path);
    let filename = relative
        .file_name()
        .ok_or_else(|| "Track path has no filename".to_owned())?
        .to_string_lossy();
    let mut path = root.join(".musiclib/lyrics/preferences");
    if let Some(parent) = relative.parent() {
        path.push(parent);
    }
    path.push(format!("{filename}.json"));
    Ok(path)
}

fn manual_candidate_from(
    track: &TrackDto,
    requested_duration_ms: Option<f64>,
    candidate: LrclibTrack,
) -> LyricsCandidate {
    let evaluated = evaluate_candidate(track, candidate.clone());
    let duration_delta_ms = duration_delta(
        requested_duration_ms.or(track.duration_ms),
        candidate.duration,
    );
    let has_synced = has_synced_lyrics(&candidate);
    let mut reasons = evaluated.map(|value| value.reasons).unwrap_or_else(|| {
        vec![
            "Manual search result; metadata was not accepted automatically".to_owned(),
            "Confirm the title, artist, version, and duration before selecting".to_owned(),
        ]
    });
    if candidate.instrumental {
        reasons.push("Marked instrumental by LRCLIB".to_owned());
    }
    LyricsCandidate {
        id: candidate.id,
        track_name: candidate.track_name,
        artist_name: candidate.artist_name,
        album_name: candidate.album_name,
        duration_seconds: candidate.duration,
        has_synced_lyrics: has_synced,
        instrumental: candidate.instrumental,
        confidence: LyricsMatchConfidence::Review,
        duration_delta_ms,
        reasons,
    }
}

fn duration_delta(local_duration_ms: Option<f64>, remote_seconds: f64) -> Option<u32> {
    let local = local_duration_ms.filter(|value| value.is_finite())?;
    if !remote_seconds.is_finite() {
        return None;
    }
    Some(
        (local - remote_seconds * 1000.0)
            .abs()
            .round()
            .min(f64::from(u32::MAX)) as u32,
    )
}

fn resolve_local(
    service: &LyricsService,
    root: &Path,
    audio_path: &Path,
    rel_path: &str,
) -> Result<Option<LyricsDocument>, String> {
    for source in service.sources()?.order {
        let doc = match source {
            LyricsSource::Sidecar => read_local(root, &audio_path.with_extension("lrc"), source),
            LyricsSource::Embedded => service.embedded_lyrics(audio_path),
            LyricsSource::Subtitles => read_subtitles(root, audio_path),
            LyricsSource::Portable => read_local(root, &readable_mirror(root, rel_path)?, source),
            LyricsSource::Lrclib => None,
        };
        if doc.is_some() {
            return Ok(doc);
        }
    }
    Ok(None)
}

fn read_subtitles(root: &Path, audio: &Path) -> Option<LyricsDocument> {
    ["vtt", "srt"]
        .into_iter()
        .find_map(|ext| read_local(root, &audio.with_extension(ext), LyricsSource::Subtitles))
}

fn read_local(root: &Path, path: &Path, source: LyricsSource) -> Option<LyricsDocument> {
    if !fs::symlink_metadata(path).ok()?.is_file()
        || !path
            .canonicalize()
            .ok()?
            .starts_with(root.canonicalize().ok()?)
    {
        return None;
    }
    read_document(path, source).ok()
}
fn read_document(path: &Path, source: LyricsSource) -> Result<LyricsDocument, String> {
    let metadata =
        fs::metadata(path).map_err(|error| format!("Could not inspect local lyrics: {error}"))?;
    if metadata.len() > MAX_LYRICS_BYTES as u64 {
        return Err("Local lyrics exceed the 1 MiB safety limit".to_owned());
    }
    let contents = super::notes::read_limited(path, MAX_LYRICS_BYTES)?;
    if source == LyricsSource::Subtitles {
        return document_from_text(source, &super::subtitles::to_lrc(&contents)?, false);
    }
    document_from_text(source, &contents, false)
}

fn read_embedded(audio_path: &Path) -> Option<LyricsDocument> {
    let tagged = lofty::read_from_path(audio_path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    if let Some(value) = tag.get_string(ItemKey::Lyrics) {
        if value.len() <= MAX_LYRICS_BYTES {
            if let Ok(document) = document_from_text(LyricsSource::Embedded, value, false) {
                return Some(document);
            }
        }
    }
    let value = tag.get_string(ItemKey::UnsyncLyrics)?;
    if value.len() > MAX_LYRICS_BYTES {
        return None;
    }
    Some(LyricsDocument {
        source: LyricsSource::Embedded,
        synced: false,
        instrumental: false,
        lines: Vec::new(),
        plain_text: Some(value.trim().to_owned()),
    })
}

fn document_from_result(result: &LrclibTrack) -> Result<Option<LyricsDocument>, String> {
    if result.instrumental {
        return Ok(Some(LyricsDocument {
            source: LyricsSource::Lrclib,
            synced: false,
            instrumental: true,
            lines: Vec::new(),
            plain_text: None,
        }));
    }
    if let Some(synced) = result
        .synced_lyrics
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        if let Ok(document) = document_from_text(LyricsSource::Lrclib, synced, false) {
            if document.synced {
                return Ok(Some(document));
            }
        }
    }
    Ok(result
        .plain_lyrics
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|plain| LyricsDocument {
            source: LyricsSource::Lrclib,
            synced: false,
            instrumental: false,
            lines: Vec::new(),
            plain_text: Some(plain.trim().to_owned()),
        }))
}

fn document_from_text(
    source: LyricsSource,
    contents: &str,
    instrumental: bool,
) -> Result<LyricsDocument, String> {
    let lines = parse_lrc(contents)?;
    let synced = !lines.is_empty();
    Ok(LyricsDocument {
        source,
        synced,
        instrumental,
        lines,
        plain_text: (!synced).then(|| contents.trim().to_owned()),
    })
}

fn persist_synced(
    root: &Path,
    audio_path: &Path,
    track: &TrackDto,
    contents: &str,
) -> Result<(), String> {
    // A provider response can arrive after the original drive was unplugged.
    let rel_path = &track.rel_path;
    let manifest = crate::portable::manifest::existing_manifest(root, None)?;
    if Uuid::new_v5(&manifest.library_id, rel_path.as_bytes()) != track.id
        || resolve_inside_root(root, rel_path)? != audio_path
    {
        return Err("Music folder changed".into());
    }
    let sidecar = audio_path.with_extension("lrc");
    if sidecar.is_file() {
        return Ok(());
    }
    let mut bytes = contents.as_bytes().to_vec();
    if !bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    }
    if write_atomic_bytes(&sidecar, &bytes).is_ok() {
        return Ok(());
    }
    let mirror = portable_lyrics_path(root, rel_path)?;
    if mirror.is_file() {
        return Ok(());
    }
    write_atomic_bytes(&mirror, &bytes)
}

fn portable_lyrics_path(root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    let relative = Path::new(rel_path);
    crate::portable::paths::reject_nonportable_path(relative)?;
    if relative.file_name().is_none() {
        return Err("Track path has no filename".into());
    }
    Ok(root
        .join(".musiclib/lyrics")
        .join(relative.with_extension("lrc")))
}

// Older versions stripped two extensions, so both "01. A.wav" and
// "01. B.wav" could resolve to "01.lrc". Use such files only as a
// read-only fallback when there is a single possible owner.
fn readable_mirror(root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    let exact = portable_lyrics_path(root, rel_path)?;
    let legacy = exact.with_extension("").with_extension("lrc");
    if legacy == exact || exact.try_exists().unwrap_or(true) || !legacy.is_file() {
        return Ok(exact);
    }
    let audio = root.join(rel_path);
    // Both callers already resolved the audio file inside the library.
    let directory = audio.parent().ok_or("Missing track directory")?;
    let Ok(entries) = fs::read_dir(directory) else {
        return Ok(exact);
    };
    for entry in entries {
        let Ok(entry) = entry else { return Ok(exact) };
        let name = PathBuf::from(entry.file_name());
        if name.file_name() == audio.file_name()
            || !crate::library::scanner::is_supported_audio_path(&name)
        {
            continue;
        }
        if [
            name.with_extension("lrc"),
            name.with_extension("").with_extension("lrc"),
        ]
        .iter()
        .any(|p| {
            p.as_os_str()
                .eq_ignore_ascii_case(legacy.file_name().unwrap_or_default())
        }) {
            return Ok(exact);
        }
    }
    Ok(legacy)
}

fn candidate_from(candidate: EvaluatedCandidate) -> LyricsCandidate {
    let has_synced_lyrics = has_synced_lyrics(&candidate.record);
    let instrumental = candidate.record.instrumental;
    LyricsCandidate {
        id: candidate.record.id,
        track_name: candidate.record.track_name,
        artist_name: candidate.record.artist_name,
        album_name: candidate.record.album_name,
        duration_seconds: candidate.record.duration,
        has_synced_lyrics,
        instrumental,
        confidence: candidate.confidence,
        duration_delta_ms: candidate.duration_delta_ms,
        reasons: candidate.reasons,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{
        document_from_result, manual_candidate_from, portable_lyrics_path, preference_path,
        LrclibTrack, LyricsService, ProviderCacheEntry, MAX_OFFSET_MS,
    };
    use crate::domain::{lyrics::LyricsSource, query::TrackDto};
    use uuid::Uuid;

    fn track() -> TrackDto {
        TrackDto {
            custom_fields: None,
            rating: None,
            labels: None,
            original_credit: None,
            id: Uuid::new_v4(),
            rel_path: "Artist/Album/Track.flac".to_owned(),
            title: Some("Café Song".to_owned()),
            artist: Some("The Artist".to_owned()),
            artists: vec!["The Artist".to_owned()],
            album_artist: None,
            album: Some("Album".to_owned()),
            year: None,
            track_no: None,
            disc_no: None,
            genres: Vec::new(),
            composer: None,
            duration_ms: Some(120_000.0),
            codec: None,
            container: None,
            sample_rate: None,
            bit_depth: None,
            channels: None,
            bitrate: None,
            artwork_key: None,
            added_at: 0.0,
            last_played: None,
            last_recent: None,
            play_count: 0,
            favorite: false,
        }
    }

    fn result() -> LrclibTrack {
        LrclibTrack {
            id: 1,
            track_name: "Cafe\u{301} Song".to_owned(),
            artist_name: "the artist".to_owned(),
            album_name: "Album".to_owned(),
            duration: 122.9,
            instrumental: false,
            plain_lyrics: Some("Plain".to_owned()),
            synced_lyrics: Some("[00:01.00]Synced".to_owned()),
        }
    }

    #[test]
    fn readings_survive_relink_without_changing_lyrics_or_each_other() {
        use crate::lyrics::notes::{
            notes_at, notes_for, reconnect, validate_saved, ListeningNotes, Reading,
        };
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        let mut t = track();
        let audio = base.join(&t.rel_path);
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"fixture").unwrap();
        let texts = [
            (None, "Translated"),
            (Some(Reading::Pronunciation), "Spoken"),
            (Some(Reading::Transliteration), "Romanized"),
        ];
        for (kind, text) in texts {
            let notes = ListeningNotes {
                translation: Some(format!("[00:01]{text}")),
                ..Default::default()
            };
            notes_for(base, &t, Some(notes.clone()), kind).unwrap();
            assert!(notes_for(base, &t, Some(notes), kind).is_err());
        }
        let mut illegal = notes_for(base, &t, None, Some(Reading::Pronunciation))
            .unwrap()
            .notes;
        illegal.edited = Some("[00:00]Wrong layer".into());
        assert!(notes_for(base, &t, Some(illegal), Some(Reading::Pronunciation)).is_err());
        let from = std::mem::replace(&mut t.rel_path, "another.wav".into());
        fs::write(base.join(&t.rel_path), b"fixture").unwrap();
        reconnect(base, &from, &t).unwrap();
        t.id = Uuid::new_v4();
        for (kind, text) in texts {
            let saved = notes_for(base, &t, None, kind).unwrap();
            assert_eq!(saved.translations[0].text, text);
            assert!(saved.lines.is_empty());
        }
        for dir in ["listening", "pronunciation", "transliteration"] {
            let folder = base.join(".musiclib/lyrics").join(dir);
            let path = fs::read_dir(folder)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            assert_eq!(validate_saved(&path).unwrap(), t.rel_path);
            assert!(crate::lyrics::notes::is_note(&format!(
                "lyrics/{dir}/file.json"
            )));
        }
        assert_eq!(
            notes_at(base, &t, None).unwrap().translations[0].text,
            "Translated"
        );
    }

    #[test]
    fn edits_override_a_sidecar_without_changing_it_and_require_a_current_revision() {
        use crate::lyrics::notes::{notes_at, Bookmark, ListeningNotes};
        let root = tempfile::tempdir().unwrap();
        let t = track();
        let path = root.path().join(&t.rel_path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"fixture").unwrap();
        fs::write(path.with_extension("lrc"), "[00:00]Original").unwrap();
        let notes = ListeningNotes {
            edited: Some("[00:01]Edited".into()),
            translation: Some("[00:01]Local".into()),
            bookmarks: vec![Bookmark {
                label: "Intro".into(),
                position_ms: 1,
                lyric: false,
            }],
            ..Default::default()
        };
        let saved = notes_at(root.path(), &t, Some(notes.clone())).unwrap();
        let mut rebuilt = t.clone();
        rebuilt.id = Uuid::new_v4();
        assert_eq!(
            notes_at(root.path(), &rebuilt, None)
                .unwrap()
                .notes
                .bookmarks[0]
                .label,
            "Intro"
        );
        rebuilt.duration_ms = Some(777777.);
        assert!(notes_at(root.path(), &rebuilt, None)
            .unwrap()
            .lines
            .is_empty());
        assert!(notes_at(root.path(), &t, Some(notes)).is_err());
        assert_eq!(
            notes_at(root.path(), &t, None).unwrap().translations[0].text,
            "Local"
        );
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();
        assert_eq!(
            service
                .resolve(root.path(), &t, false)
                .unwrap()
                .document
                .unwrap()
                .lines[0]
                .text,
            "Edited"
        );
        let mut reset = saved.notes;
        reset.edited = None;
        notes_at(root.path(), &t, Some(reset)).unwrap();
        assert_eq!(
            service
                .resolve(root.path(), &t, false)
                .unwrap()
                .document
                .unwrap()
                .lines[0]
                .text,
            "Original"
        );
        let dir = root.path().join(".musiclib/lyrics/listening");
        let file = fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
        fs::write(&file, "future").unwrap();
        assert!(notes_at(root.path(), &t, Some(ListeningNotes::default())).is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), "future");
    }

    #[test]
    fn local_source_priority_and_private_text_search() {
        use crate::domain::lyrics::LyricSources;
        let root = tempfile::tempdir().unwrap();
        let t = track();
        let audio = root.path().join(&t.rel_path);
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"test").unwrap();
        fs::write(audio.with_extension("lrc"), "[00:04.00]Local line").unwrap();
        let mirror = portable_lyrics_path(root.path(), &t.rel_path).unwrap();
        fs::create_dir_all(mirror.parent().unwrap()).unwrap();
        fs::write(mirror, "[00:05.00]Mirror").unwrap();
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();
        service
            .set_sources(LyricSources {
                order: vec![LyricsSource::Portable, LyricsSource::Sidecar],
                online: false,
            })
            .unwrap();
        assert_eq!(
            service
                .resolve(root.path(), &t, true)
                .unwrap()
                .document
                .unwrap()
                .source,
            LyricsSource::Portable
        );
        assert_eq!(
            service
                .find_local(root.path(), &t, "local line", false)
                .as_deref(),
            Some("Local line")
        );
        service
            .set_sources(LyricSources {
                order: vec![],
                online: false,
            })
            .unwrap();
        assert!(service
            .resolve(root.path(), &t, true)
            .unwrap()
            .document
            .is_none());
        assert!(service
            .choose_candidate(root.path(), &t, 12345)
            .unwrap_err()
            .contains("off"));
    }

    #[test]
    fn missing_tags_only_suggest_online_search_when_enabled() {
        let root = tempfile::tempdir().unwrap();
        let mut t = track();
        t.artist = None;
        let audio = root.path().join(&t.rel_path);
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(audio, b"test").unwrap();
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();
        for (online, allow) in [(true, false), (false, true), (true, true)] {
            service
                .set_sources(super::LyricSources {
                    order: vec![],
                    online,
                })
                .unwrap();
            let result = service.resolve(root.path(), &t, allow).unwrap();
            assert_eq!(
                result.message.as_deref(),
                Some(if online && allow {
                    "Search by title and artist to find lyrics."
                } else {
                    super::NO_LOCAL_LYRICS
                })
            );
        }
    }

    #[test]
    fn synced_provider_result_is_preferred_over_plain_text() {
        let document = document_from_result(&result()).unwrap().unwrap();
        assert_eq!(document.source, LyricsSource::Lrclib);
        assert!(document.synced);
        assert_eq!(document.lines[0].text, "Synced");
    }

    #[test]
    fn subtitles_respect_source_order_and_fall_back_from_malformed_files() {
        use crate::domain::lyrics::LyricSources;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let t = track();
        let audio = root.join(&t.rel_path);
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"fixture").unwrap();
        fs::write(audio.with_extension("vtt"), "bad").unwrap();
        fs::write(
            audio.with_extension("srt"),
            "1\n00:00:01,000 --> 00:00:02,000\nTest",
        )
        .unwrap();
        fs::write(audio.with_extension("lrc"), "[00:01]First").unwrap();
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();
        assert_eq!(
            service
                .resolve(root, &t, false)
                .unwrap()
                .document
                .unwrap()
                .source,
            LyricsSource::Sidecar
        );
        service
            .set_sources(LyricSources {
                order: vec![LyricsSource::Subtitles],
                online: false,
            })
            .unwrap();
        let doc = service.resolve(root, &t, false).unwrap().document.unwrap();
        assert_eq!(doc.source, LyricsSource::Subtitles);
        assert_eq!(doc.lines[0].text, "Test");
    }

    #[test]
    fn dotted_mirrors_do_not_share_a_truncated_name_in_playback_or_search() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut first = track();
        first.rel_path = "Album/01. Intro.flac".into();
        let mut second = track();
        second.rel_path = "Album/01. Finale.wav".into();
        fs::create_dir(root.join("Album")).unwrap();
        fs::write(root.join(&first.rel_path), b"fixture").unwrap();
        let legacy = root.join(".musiclib/lyrics/Album/01.lrc");
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        fs::write(&legacy, "[00:01]Legacy").unwrap();
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();
        let line = |track: &TrackDto| {
            service
                .resolve(root, track, false)
                .unwrap()
                .document
                .map(|d| d.lines[0].text.clone())
        };
        assert_eq!(line(&first).as_deref(), Some("Legacy"));
        fs::write(root.join(&second.rel_path), b"fixture").unwrap();
        for item in [&first, &second] {
            assert_eq!(line(item), None);
            assert_eq!(service.find_local(root, item, "legacy", false), None);
        }
        for (item, label) in [(&first, "Intro"), (&second, "Finale")] {
            let exact = portable_lyrics_path(root, &item.rel_path).unwrap();
            assert_eq!(
                exact,
                root.join(format!(".musiclib/lyrics/Album/01. {label}.lrc"))
            );
            fs::write(exact, format!("[00:01]{label}")).unwrap();
        }
        assert_eq!(line(&first).as_deref(), Some("Intro"));
        assert_eq!(line(&second).as_deref(), Some("Finale"));
        assert_eq!(service.find_local(root, &first, "finale", false), None);
        assert_eq!(
            service
                .find_local(root, &second, "finale", false)
                .as_deref(),
            Some("Finale")
        );
        assert_eq!(fs::read_to_string(legacy).unwrap(), "[00:01]Legacy");
    }

    #[test]
    fn local_sidecar_and_portable_mirror_resolve_without_network() {
        let root = std::env::temp_dir().join(format!("basis-lyrics-{}", Uuid::new_v4()));
        let audio = root.join("Artist/Album/Track.flac");
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"not parsed when a sidecar exists").unwrap();
        let sidecar = audio.with_extension("lrc");
        fs::write(&sidecar, b"[00:01.00]Sidecar").unwrap();
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();

        let sidecar_result = service.resolve(&root, &track(), false).unwrap();
        assert_eq!(
            sidecar_result.document.unwrap().source,
            LyricsSource::Sidecar
        );

        fs::remove_file(sidecar).unwrap();
        let mirror = portable_lyrics_path(&root, "Artist/Album/Track.flac").unwrap();
        fs::create_dir_all(mirror.parent().unwrap()).unwrap();
        fs::write(mirror, b"[00:02.00]Portable").unwrap();
        let portable_result = service.resolve(&root, &track(), false).unwrap();
        assert_eq!(
            portable_result.document.unwrap().source,
            LyricsSource::Portable
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn manual_selection_and_offset_survive_restart_identity_and_index_id_changes() {
        let root = std::env::temp_dir().join(format!("basis-lyrics-choice-{}", Uuid::new_v4()));
        let audio = root.join("Artist/Album/Track.flac");
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"audio fixture").unwrap();
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();
        service
            .store_cache_entry(ProviderCacheEntry {
                key: "manual:test".to_owned(),
                stored_at: 1,
                primary: None,
                results: vec![result()],
            })
            .unwrap();

        let first_track = track();
        let chosen = service.choose_candidate(&root, &first_track, 1).unwrap();
        assert_eq!(chosen.selection.as_ref().unwrap().provider_id, 1);
        assert_eq!(chosen.document.unwrap().lines[0].text, "Synced");
        assert!(!audio.with_extension("lrc").exists());

        let reindexed_track = track();
        assert_ne!(reindexed_track.id, first_track.id);
        let preference = service.set_offset(&root, &reindexed_track, 1_500).unwrap();
        assert_eq!(preference.offset_ms, 1_500);
        let offline = service.resolve(&root, &reindexed_track, false).unwrap();
        assert_eq!(offline.offset_ms, 1_500);
        assert_eq!(offline.selection.unwrap().provider_id, 1);
        assert_eq!(offline.document.unwrap().lines[0].text, "Synced");
        assert!(preference_path(&root, &first_track.rel_path)
            .unwrap()
            .is_file());

        assert!(service
            .set_offset(&root, &reindexed_track, MAX_OFFSET_MS + 1)
            .is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_or_newer_portable_preferences_are_not_overwritten() {
        let root = std::env::temp_dir().join(format!("basis-lyrics-invalid-{}", Uuid::new_v4()));
        let audio = root.join("Artist/Album/Track.flac");
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"audio fixture").unwrap();
        let current = track();
        let path = preference_path(&root, &current.rel_path).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = serde_json::to_vec_pretty(&serde_json::json!({
            "schema_version": 999,
            "track_id": current.id,
            "rel_path": current.rel_path.clone(),
            "recording": {
                "title": current.title.clone(),
                "artist": current.artist.clone(),
                "album": current.album.clone(),
                "duration_ms": current.duration_ms,
            },
            "offset_ms": 0,
            "selected": null,
        }))
        .unwrap();
        fs::write(&path, &original).unwrap();
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();

        assert!(service.set_offset(&root, &current, 500).is_err());
        let resolution = service.resolve(&root, &current, false).unwrap();
        assert!(resolution
            .message
            .as_deref()
            .is_some_and(|message| message.contains("ignored without changing it")));
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn manual_search_can_present_a_version_automatic_matching_rejects() {
        let mut live = result();
        live.track_name = "Café Song (Live)".to_owned();
        live.album_name = "Live at Home".to_owned();
        let candidate = manual_candidate_from(&track(), None, live);

        assert_eq!(
            candidate.confidence,
            crate::domain::lyrics::LyricsMatchConfidence::Review
        );
        assert!(candidate.has_synced_lyrics);
        assert!(candidate
            .reasons
            .iter()
            .any(|reason| reason.contains("not accepted automatically")));
    }

    #[test]
    fn disposable_provider_cache_is_bounded_and_recovers_from_invalid_json() {
        let cache =
            std::env::temp_dir().join(format!("basis-provider-cache-{}.json", Uuid::new_v4()));
        let service = LyricsService::with_paths("http://127.0.0.1:1", cache.clone()).unwrap();
        for index in 0..70 {
            service
                .store_cache_entry(ProviderCacheEntry {
                    key: format!("entry:{index}"),
                    stored_at: index,
                    primary: None,
                    results: vec![result()],
                })
                .unwrap();
        }
        assert_eq!(
            super::read_provider_cache(&cache).unwrap().entries.len(),
            64
        );
        fs::write(&cache, b"not json").unwrap();
        assert!(service.cached_entry("entry:69").unwrap().is_none());
        fs::remove_file(cache).unwrap();
    }

    #[test]
    fn delayed_lyrics_cannot_write_to_a_replacement_drive() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let mut current = track();
        let audio = root.join(&current.rel_path);
        let id = crate::portable::manifest::ensure_layout(root)
            .unwrap()
            .library_id;
        current.id = Uuid::new_v5(&id, current.rel_path.as_bytes());
        assert!(super::persist_synced(root, &audio, &current, "draft").is_err());
        assert!(!audio.parent().unwrap().exists());
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"other").unwrap();
        fs::rename(root.join(".musiclib"), root.join("original")).unwrap();
        crate::portable::manifest::ensure_layout(root).unwrap();
        assert!(
            super::persist_synced(root, &audio.canonicalize().unwrap(), &current, "draft").is_err()
        );
        assert!(!audio.with_extension("lrc").exists());
    }

    #[test]
    fn prefetched_provider_data_resolves_offline_then_becomes_a_local_sidecar() {
        let root = std::env::temp_dir().join(format!("basis-prefetch-cache-{}", Uuid::new_v4()));
        let audio = root.join("Artist/Album/Track.flac");
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"audio fixture").unwrap();
        let mut current = track();
        let library_id = crate::portable::manifest::ensure_layout(&root)
            .unwrap()
            .library_id;
        current.id = Uuid::new_v5(&library_id, current.rel_path.as_bytes());
        let mut cached = result();
        cached.duration = 120.4;
        cached.synced_lyrics =
            Some("[00:10.00]First\n[00:50.00]Second\n[01:40.00]Third".to_owned());
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();
        service
            .store_cache_entry(ProviderCacheEntry {
                key: super::automatic_cache_key(&current).unwrap(),
                stored_at: 1,
                primary: Some(cached),
                results: Vec::new(),
            })
            .unwrap();

        let resolved = service.resolve(&root, &current, false).unwrap();
        assert!(resolved.document.unwrap().synced);
        assert!(audio.with_extension("lrc").is_file());
        assert!(!preference_path(&root, &current.rel_path).unwrap().exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn independent_display_requests_share_work_until_the_last_view_leaves() {
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();
        let lookup = service.lookup("demo").unwrap();
        for (slot, label) in ["main", "floating", "presentation"].iter().enumerate() {
            let id = service.begin_visible(label, 1);
            lookup.foreground[slot].store(id, std::sync::atomic::Ordering::SeqCst);
        }
        service.cancel_visible("main", 2);
        assert!(service.is_visible(lookup.foreground[0].load(std::sync::atomic::Ordering::SeqCst)));
        service.cancel_visible("main", 1);
        service.close_display("floating");
        assert!(service.has_consumer(&lookup));
        service.close_display("presentation");
        assert!(!service.has_consumer(&lookup));
        service.begin_visible("presentation", 1);
        assert!(!service.has_consumer(&lookup));
    }

    #[test]
    fn concurrent_prefetch_and_foreground_share_one_http_lookup() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            time::Duration,
        };
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let track = track();
        let audio = root.join(&track.rel_path);
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"fixture").unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let service = LyricsService::with_paths(
            &format!("http://{}", server.local_addr().unwrap()),
            root.join("cache.json"),
        )
        .unwrap();
        let generation = service.begin_prefetch();
        let mut record = result();
        record.duration = 120.;
        record.synced_lyrics = Some("[00:01.00]First\n[00:50.00]Second\n[01:40.00]Third".into());
        let json = serde_json::to_string(&record).unwrap();
        std::thread::scope(|scope| {
            let prefetch = scope.spawn(|| service.prefetch(root, &track, generation));
            server.set_nonblocking(true).unwrap();
            let timeout = std::time::Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                if let Ok((stream, _)) = server.accept() {
                    break stream;
                }
                assert!(std::time::Instant::now() < timeout);
                std::thread::sleep(Duration::from_millis(5));
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut bytes = [0; 2048];
            let n = stream.read(&mut bytes).unwrap();
            assert!(bytes[..n].starts_with(b"GET /api/get"));
            let foreground = scope.spawn(|| service.resolve(root, &track, true));
            let key = super::automatic_cache_key(&track).unwrap();
            while service.lookup(&key).unwrap().foreground[3]
                .load(std::sync::atomic::Ordering::SeqCst)
                == 0
            {
                assert!(std::time::Instant::now() < timeout);
                std::thread::sleep(Duration::from_millis(5));
            }
            service.cancel_prefetch();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                json.len(),
                json
            )
            .unwrap();
            drop(stream);
            assert!(prefetch.join().unwrap().unwrap());
            assert!(foreground.join().unwrap().unwrap().document.unwrap().synced);
            assert_eq!(
                server.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        });
    }

    #[test]
    fn closed_lyrics_stop_before_a_fallback_request_or_cache_write() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            time::{Duration, Instant},
        };
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let track = track();
        let audio = root.join(&track.rel_path);
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"fixture").unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let service = LyricsService::with_paths(
            &format!("http://{}", server.local_addr().unwrap()),
            root.join("cache.json"),
        )
        .unwrap();
        let first = service.begin_visible("main", 1);
        std::thread::scope(|scope| {
            let request = scope.spawn(|| service.resolve_visible(root, &track, true, first));
            let timeout = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                if let Ok((stream, _)) = server.accept() {
                    break stream;
                }
                assert!(Instant::now() < timeout);
                std::thread::sleep(Duration::from_millis(5));
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            assert!(stream.read(&mut [0; 2048]).unwrap() > 0);
            let second = service.begin_visible("main", 2);
            service.cancel_visible("main", 1);
            assert!(service.is_visible(second));
            write!(
                stream,
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            drop(stream);
            assert!(request.join().unwrap().unwrap_err().contains("superseded"));
            assert!(server.accept().is_err());
            assert!(!root.join("cache.json").exists());
        });
    }

    #[test]
    fn stale_prefetch_generations_are_rejected_before_cache_commit() {
        let service = LyricsService::with_base_url("http://127.0.0.1:1").unwrap();
        let first = service.begin_prefetch();
        let second = service.begin_prefetch();
        assert!(!service.prefetch_is_current(first));
        assert!(service.prefetch_is_current(second));
        service.cancel_prefetch();
        assert!(!service.prefetch_is_current(second));
    }
}
