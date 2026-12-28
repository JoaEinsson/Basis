# Executable architecture

This document resolves decisions that the specification leaves optional. They
may be changed only for a technical reason observed during implementation and
recorded in [STATUS.md](STATUS.md); historical implementation evidence is in
[the M0–P8 record](legacy/history/PROGRESS_M0_P8.md).

The locked identity is **Basis**, package `basis`, bundle identifier
`io.github.joaeinsson.basis`, version `0.6.0`, and repository
`JoaEinsson/Basis`. `DECISIONS.md` is authoritative for all numbered decisions.
`DESIGN_UX.md` is authoritative for interface composition and interaction.

## Selected stack

- Tauri 2, Rust, React, TypeScript, and Vite.
- `pnpm` with committed lockfiles (`pnpm-lock.yaml` and `Cargo.lock`).
- React Router for routes/history, Zustand for transient UI/player state,
  TanStack Virtual for long tables, and Lucide for icons.
- Vitest + Testing Library for logic/components; Rust tests for domain logic,
  persistence, filesystem integrations, and SQLite.
- Custom token-based CSS and CSS custom properties. Do not add Tailwind or a
  large visual framework: the Theme Engine is already the design system.
- `rusqlite` with bundled SQLite/FTS5; `lofty`; `ignore`; `notify`; `uuid`;
  `serde`; Rust `reqwest` for lyrics, optional metadata lookups and listening services;
  pinned `tauri-specta` for generated command/event DTO bindings.
- Voxio behind `AudioEngine`, subject to the fallback policy in `AGENTS.md`.

Use current versions compatible with Tauri 2 and pin them in the lockfiles. Do
not guess APIs: confirm them against the resolved version and crate examples.

## System boundaries

```text
React/UI
  | typed commands + small events
  v
Tauri commands
  |-- LibraryService ---- scanner / metadata / artwork / watcher
  |-- QueryService ------ SQLite / FTS / projections
  |-- PortableService --- manifest / workspace / views / playlists / themes / events
  |-- PlayerService ----- queue + AudioEngine adapter
  |-- LyricsService ----- sidecar / embedded / LRCLIB
  `-- UpdaterService ---- local policy + signed updater plugin
```

The frontend never receives generic filesystem access. Every privileged
operation goes through a Rust command with a known DTO. Events carry deltas and
progress, not repeated dumps of the entire library.

## Data classification

| Data | Local | Portable under `.musiclib/` | Rule |
|---|---|---|---|
| Audio and `.lrc` sidecars | music folder | already part of the library | never reorganize |
| Manifest/workspace | no | `.musiclib/` root | atomic writes |
| Views/playlists/themes | no | one readable JSON file per item | stable ID, versioned schema |
| Events | `device_id` originates locally | `events/<device_id>.jsonl` | append-only per device |
| SQLite/FTS | app-data | no | disposable by `library_id + root_instance_hash` |
| Thumbnails | app-cache | no | derived and bounded |
| Device/volume/window/updater | app-data | no | never synchronize |
| Queue/session | optional app-data | no | separate from playlists |

Suggested local layout:

```text
<app-data>/basis/
  settings.json
  libraries/<library_id>/<root_instance_hash>/index.sqlite3
  sessions/<library_id>/<root_instance_hash>.json
  sessions/<library_id>/<root_instance_hash>.progress.json
<app-cache>/basis/
  artwork/<cache-key>-<size>.webp
```

## Paths and identity

At the input boundary:

1. canonicalize the library root;
2. reject empty or absolute references, drive/prefix components, UNC paths,
   NUL, non-UTF-8 paths, and `..` escapes;
3. normalize portable paths to Unicode NFC and `/`, preserving filename case;
4. resolve at runtime and confirm the canonicalized target remains below the
   root before every write;
5. do not follow symlinks during the default scan.

Use exactly `track_id = UUIDv5(library_id, normalized_relative_path)`. The local
ID supports indexes; the relative path remains the canonical portable reference.
An external rename follows D30 and never chooses between ambiguous matches.

Scan only the case-insensitive extension allowlist in D10. Do not honor Git
ignore files, follow symlinks, enter `.musiclib/`, or treat generic `.mp4` as
audio.

## Startup and concurrency

1. load local settings and the most recent root, when present;
2. open/create the manifest and workspace;
3. validate/resolve the theme before rendering the complete shell;
4. compute `root_instance_hash = blake3(canonical_root)`, open that local
   library instance database, and run transactional migrations;
5. display the shell and existing results immediately;
6. start scanning in a blocking worker and publish rate-limited progress;
7. apply index updates in batches/transactions;
8. start the watcher only after the base scan, with exactly 500 ms debounce.

Cancellation or a new scan must invalidate the previous worker through a token
or generation number. A metadata/artwork failure is attached to the individual
file and increments the error summary; it does not abort the batch.

The scanner reports the initial state and at most one intermediate update every
150 ms. The shell receives completion after history reconciliation. A cancelled
scan stops between entries and skips the final deletion pass. Only modifications
and write-close events enter watcher debounce, alongside create, remove and
rescan events. Stability sampling shares a 125 ms interval across changed files.

## Recovery and long collections

Startup opens only the most recent root and requires its existing manifest.
An incomplete directory walk cannot prune unvisited tracks. Rebuild index
rereads tags, rebuilds FTS and projects albums and history on the scan worker.
An invalid workspace falls back to default navigation for reads only. Navigation
reports unreadable custom Views separately. Saves check existing documents
and enforce the reader's byte budget before replacing files.

Playlists and local sessions each have a 64 MiB ceiling. Static playlists
hold up to 50,000 entries. Playback takes up to 10,000 available tracks,
using an explicit occurrence index even when several rows share one track ID.
Unreadable sessions are retained under a unique preserved filename.
History writers reserve a full record before the 128 MiB segment boundary,
and continue in a deterministic UUID-named segment after a torn tail.
Rebuild reads bounded lines, including legacy logs up to 256 MiB.

## SQLite and projections

- Use versioned, transactional migrations and enable foreign keys.
- `tracks` is the indexed source; FTS5 covers title, artists, album, genre,
  composer, and path.
- Maintain FTS through triggers or through one repository routine used by
  insert, update, and delete. Never create two divergent write paths.
- Incremental indexing compares `file_size + mtime_ns`. A changed file removes
  and reinserts its FTS/metadata within the same transaction boundary.
- Results are paginated and DTOs never carry raw artwork.
- Preserve original metadata display values and use normalized relation tables
  for structured artists and genres; never split an artist display string into
  relations by punctuation heuristics. D89 permits only a deterministic,
  identity-only featured-suffix fallback for corroborated album grouping; it
  never changes the stored track credit or its artist relations.
- Albums/artists may be derived tables or aggregate queries. Album identity and
  missing-metadata behavior follow D15–D18 and D89 exactly. Album projection
  presents the canonical primary release credit rather than an arbitrary
  featured-track string.
- FTS5 uses `unicode61 remove_diacritics 2` and BM25 ranking.

Opening a library uses one SQLite connection for schema migration, checking
the album projection and counting tracks. The projection handles missing
keys on migration. A current projection marker skips that full table pass.

Each scan tracks unchanged paths in a temporary SQLite table. Committed catalog
changes invalidate the album projection marker until grouping succeeds. A warm
scan with no changes keeps the existing groups. Local history appends and full
reconciliation share a per-index lock. A verified append updates one track.
An unknown or externally modified log takes the full validation, deduplication
and relinking path. Reconciliation reuses a prepared path lookup and only writes
changed projections. The device logs remain authoritative.

Rebuilds process validated events one at a time and retain UUIDs for
deduplication instead of keeping a second copy of every full event.
The disposable indexed_plays table stores one resolved play per event ID,
with the relative path and timestamp. Updates share the transaction that
projects track statistics. Separate report kinds join these events to the
current catalog for a time range. Rankings reads only the top primary artists
and albums. History reads the count and paginated plays without ranking.
Reports return up to 50 rows per page. Listening history uses a
timestamp and event ID cursor so new plays cannot shift the next page.
Duplicate candidates share a normalized title, the primary artist's Unicode
comparison key and durations within two seconds. Numbering conflicts are scoped to album and
disc. Review reports never write tags or remove files.

## Query and View Engine

One serializable AST is used by search, filter chips, the builder, views, and
smart playlists. The SQL compiler contains:

- a field -> column/expression allowlist;
- an operator allowlist by type;
- bind parameters for every value;
- limits on depth, node count, text length, and pagination;
- allowlisted sorting, never persisted SQL text.

Grammar, public fields, operators, page limits, deterministic tie-breaking,
group depth, and Nucleo candidate limits follow D19–D24. Unknown fields are
parse errors, not free-text fallback. Rust generates frontend DTOs through
`tauri-specta`; generated bindings are not hand-edited.

Built-ins are immutable `ViewDefinition` values supplied by the app and rendered
by the same `GenericView`. Saving a change to a built-in means duplicating it to
`.musiclib/views/`, never mutating the embedded definition.

Custom views restore saved predicates as removable chips. The built-in
query stays fixed until the view is duplicated. Smart playlists resolve
250 tracks per page. On playback, the same query and sort can project just
the IDs up to the 10,000-track queue limit. Larger lists remain editable
and offer playback of the displayed page. Album discs share a virtual list.

Home reuses the Recently Added filter and sort for a six-album preview.
Album sorting by `addedAt` uses the newest matching track per album
(`MAX(t.added_at)`) with the existing stable path tie-breaker before pagination.
The full Recently Added View still lists individual tracks.

Global search is a Query Service projection, not a frontend-only FTS list. It
returns entity-grouped results with deterministic ranking tiers and relationship
expansion under D75. For example, an artist match projects related album and
track entities even when their titles do not contain the query. The command
palette is a separate bounded Nucleo interaction and never substitutes for the
main-canvas SearchView.

Minimum routes:

```text
/onboarding
/home
/views/:viewId
/search
/albums/:albumKey
/artists/:artistKey
/playlists/:playlistId
/now-playing
/settings/appearance
/settings/about
```

`/onboarding` is an implementation route name only. Its visible surface is the
quiet Library empty state in `DESIGN_UX.md`, not a welcome or marketing page.

Album detail receives an album key/query and lists only that album's tracks,
ordered by disc and track number. Do not reuse the global list with scrolling.

Default free-text ranking uses a single FTS5 MATCH cursor for filtering and
BM25, with the relative path as a deterministic tie-breaker. Global search
shares one SQLite connection across sections and checks for supersession
between them. The command palette and search page have independent generations.

The WebView coalesces pending reads. Its shared query/detail cache holds up to
48 entries for 30 seconds with an 8 MiB estimated serialized payload budget.
Changing libraries and completing scans invalidate all entries. History changes
invalidate track data, history-dependent catalog results and search. Playlist
and View changes invalidate search. Failed results are discarded.

## Frontend shell and navigation

The shell owns a compact top toolbar, optional View toolbar, main canvas,
optional temporary context pane, and persistent bottom transport. There is no
permanent left navigation sidebar. The schema v1 `workspace.sidebar` field is a
compatibility name for the ordered pinned Views displayed in the top toolbar.
The same list orders Playlists and Insights, which are direct links and
do not create query Views. The navigation catalog appends both links for
older workspaces until the first explicit navigation save sets
`toolbar_destinations_configured`. Hidden links remain in the app menu.
The menu and the history shortcut open `/history`. It shares the report
component with `/insights` and keeps its own period and pagination state.

Page identity is a discriminated navigation state, reflected in routes and
history entries. An entry stores or can restore its View/search/detail identity,
filters, sort, grouping, representation, pagination/window state, scroll, and
selection where practical. Do not derive mutually exclusive pages from an
accumulation of booleans.

React Router owns route/history transitions. A small navigation store owns only
restorable UI state that is unsuitable for the URL. Scroll restoration waits
until the virtualized content window is ready. The persistent transport and
`PlayerService` are mounted outside the routed canvas and are never reconstructed
by Back/Forward.

Primary play actions may push `/now-playing`. Automatic track advance only
updates PlayerService/transport state and never pushes or replaces a route.
Clicking current-track artwork/title in the transport pushes `/now-playing` as
an explicit user navigation.

Toolbar Search pushes `/search` with a serializable query and uses `Ctrl+F` or
`/`; `Ctrl+K` opens the separate command palette. Search results occupy the main
canvas. Autocomplete is an optional bounded overlay and not a result surface.

Responsive composition and context-pane behavior follow D77 and
`DESIGN_UX.md`. Theme tokens may style these regions but cannot rearrange them.

Settings, Playlists and Now Playing load on navigation. Large uniform album
and track grids render the visible rows plus three rows on each side. The
navigation entry retains the last loaded page. Keyboard traversal can expand
the grid to preserve focus order. Artwork requests start near the viewport,
share work by image key and dimension and prioritize transport controls.
At most four reads run together. The WebView retains up to 240 successful
thumbnails with a 12 MiB estimated string budget.

Each scan or watcher batch retains the four encoded thumbnails and accent
for the last cover it processed. Identical embedded bytes reuse that output
while keeping each track’s file-specific cache key. Image dimensions are
checked against the 40 megapixel limit before decoding the body.

## Layout and Theme Engine boundary

The frontend has two one-way responsibilities:

```text
navigation state + View data
        -> layout components choose regions and semantic roles
        -> CSS variables from the resolved Theme Engine determine appearance
```

Layout components own region existence, placement, content order, pane behavior,
responsive recomposition, entity structure, and state transitions. They contain
no concrete color, font, radius, border, shadow, blur, glow, density, artwork,
selection, lyric, progress, or motion values. They also contain no conditionals
for Paper, Nocturne, or Chromatic.

The Theme Engine owns those visual values through the canonical registry and
the single `--mv-*` conversion boundary. Components select semantic roles such
as surface, selected state, active lyric, or progress; they do not parse JSON or
choose the role's appearance. A custom theme may substantially alter the visual
treatment without changing navigation or information architecture.

Container existence is a layout decision only when the container has a
structural/content purpose. Radius and elevation never justify creating it;
their appearance is theme-controlled. See D80.

## PortableService

- Every document has `schema_version` and deterministic validation.
- Write sequence: serialize in memory -> validate -> temporary file in the same
  directory -> flush/sync when available -> atomic rename/replace.
- Migration sequence: read -> preserve unknown fields -> migrate in memory ->
  validate -> atomic backup -> replace.
- Authored item filenames are exactly `<uuid>.json`; mutable names remain inside
  the document.
- Basis implements no Syncthing-specific conflict detection, warning, merge, or
  policy. It validates the filesystem state it receives like any other input.

## Theme Engine

The canonical token registry must be a shareable data artifact containing a
stable ID, type, hard-default value, range/unit, and category. Resolution is:

```text
hard defaults -> built-in base -> sparse overrides -> artwork accent
-> critical accessibility corrections -> CSS variables
```

Rust validates the envelope, schema, inheritance, types/ranges, and safety before
returning a theme. The frontend performs a single conversion from the resolved
theme to `--mv-*` variables; components never interpret theme JSON. Future fields
and tokens remain preserved in the source document but are not applied when
unknown.

The three built-in definitions use the same exportable schema:
`builtin:paper`, `builtin:nocturne`, and `builtin:chromatic`. Chromatic extracts
color from an already sanitized, small thumbnail; it changes only accent/ambient
values, with deterministic fallback and corrected contrast.

Custom inheritance, accepted color syntax, runtime-only contrast correction,
light/dark system selections, import collisions, token bounds, and Chromatic
extraction follow D46–D53.

Legacy sidebar-named tokens remain parseable to preserve the versioned theme
contract, but shell components must not use them to render permanent navigation.

## Player and queue

`PlayerService` owns the queue, current index, shuffle/repeat state, and adapter.
React keeps the transport snapshot separate from the playback clock. Visible
timelines subscribe to the clock. Synchronized lyrics subscribe to changes in
line index. Only active playback needs periodic progress events. Commands and
engine events own transport state, while clock samples update timing only.
No Voxio type crosses the `AudioEngine` trait.

The full local session carries a queue revision. Queue/order changes replace
the base file atomically. A small atomic checkpoint stores cursor, timing,
volume, mute, repeat and listening state for that revision. Restore ignores
stale or invalid checkpoints and accepts old base files without a revision.
An unchanged paused session needs no periodic writes. Volume changes use a
small state event and coalesce saves for 180 ms. Only the main window needs
the queue. Separate displays receive the current item and transport state.
Artwork and waveform caches periodically evict old entries above 512 MiB
or 50,000 files and 8 MiB or 8,192 files respectively. Thumbnail misses
rebuild through a single decoder and indexed source lookup.

The native media-control bridge is a projection of `PlayerService`: Linux MPRIS
and Windows SMTC callbacks enqueue bounded commands back into that same service,
while metadata, playback state, position, volume where supported, and sanitized
cached artwork flow outward. It never changes routes or focuses the window.
Browser-level media-key handling is intentionally absent so one physical key
cannot dispatch both through WebView and the operating-system bridge.

When playing a collection:

- `replace`: replace the queue and start at the selected item;
- `next`: insert after the current item;
- `append`: add to the end.

A playlist/view/album never becomes queue state through a mutable reference. The
service materializes the ordered selection into queue items.

Queue ordering, previous/repeat behavior, paused session restore, volume mapping,
default-device recovery, and the Rodio fallback are fixed by D38–D45.
Mute is persisted in the local player session independently from the selected
volume. Clearing upcoming queue entries retains playback history and the current
item. A device-loss/rebind event latches playback paused until an explicit Play;
the recovered adapter is repositioned before resuming. Saving a queue materializes
its displayed order into an independent static playlist, including repetitions.

## Desktop use (V1.4)

DesktopService owns schema-v1 app-data `basis/desktop.json`: normal/mini bounds,
window mode, paused resume-position policy, notifications, always-on-top, and
validated per-action in-app shortcuts. A single native window retains the same
React canvas and PlayerService in both modes. Bounds are clamped to connected
monitor work areas and writes are coalesced; invalid/newer files are preserved.

Windows taskbar preview buttons and the optional Tauri tray menu dispatch
bounded commands to the same player as SMTC and MPRIS. The local Windows-only
`basis-taskbar` crate confines Win32 subclass and COM calls to the window thread.
Player state events update the controls on the main thread when availability
or playback changes. Minimize hides the window only with an enabled tray.
Linux also checks for an active StatusNotifier host and an item owned by
the Basis process over D-Bus. Failure falls back to regular minimization.
Close exits. Login registration uses HKCU Run or an owned XDG entry. Linux
desktop installation retargets an existing opt-in to the managed AppImage.
Removal clears that entry only if it still targets the managed executable.

A Rust worker checks the process-local sleep deadline independently of the
WebView and pauses PlayerService once it expires, including after suspension.
The deadline is cancelled by process exit. Background track notifications use
the official Tauri plugin and are opt-in; they never focus or navigate. Media
control availability is projected into DesktopState, including bridge failure.

Recently Played uses the paginated Query/View Engine with `lastRecent`.
Schema 5 seeds it from `last_played`. The event projection takes the latest
timestamp from a five-second `recent` event, a skip after at least five
seconds, or a counted play (including a shorter natural completion).
Only counted plays affect `lastPlayed`, play counts, history and rankings.
Local playback changes notify the UI after commit. The watcher suppresses
the matching local echo and still reconciles external log changes.
Current-track destinations query the existing album identity
and primary artist relation; folder navigation uses the existing folder facet.

Native file selection/launch arguments are bounded to 200 audio paths and resolved
by canonical containment against the active library and its index. A pending
request survives frontend mounting and is reviewed before materializing a queue.
Outside/unindexed paths remain unavailable until the user explicitly chooses a
root/indexes and refreshes the request. A Rust command resolves the indexed track and opens Explorer or
FileManager1, falling back to xdg-open on the parent directory. No arbitrary
frontend path is accepted. The Linux single-instance adapter uses dbus 0.9
while preserving the Tauri 2 callback. See the vendored adapter's README.
Windows NSIS hooks manage the per-user Basis.Audio ProgID and OpenWithProgids
values. The installer accepts an existing key only with the Basis ownership
marker. Uninstall also checks the executable path. Linux keeps manual NoDisplay
XDG registration. Neither platform changes UserChoice or default MIME handlers.

## Playback displays and analysis (V1.8)

The main WebView opens at most one floating lyrics window and one presentation
window. Both read events from the existing PlayerService. They never drive
prefetch or create another engine. Each window has an independent lyric request
generation. Windows share provider lookups and cancel stale requests when they
change tracks or close. The main window owns the lifetime of both displays.
Full screen leaves normal and mini window bounds intact.

The temporary A–B range belongs to one queue entry. It suspends gapless
priming and lyric prefetch. The engine worker checks the end every 25 ms
while looping and restarts at A on end of stream. Seeking outside the range,
changing tracks or restoring a session clears the loop.

Waveform extraction runs on a serialized blocking worker after a short dwell
on the current track. The app cache holds 512 amplitude bytes per file stamp.
Decode failure leaves the normal timeline usable. A live envelope uses the
Voxio tap with one outstanding read at a time, capped at 15, 24 or 30 FPS.
Artwork colors come from a small thumbnail sample with a 96-entry memory
cache. Presentation settings use device-local WebView storage.

## Lyrics and network

Default resolution order: an edited LRC -> explicit portable user selection -> `.lrc` sidecar ->
convenient embedded lyrics -> portable LRC mirror -> bounded app-data provider
cache -> LRCLIB. The request uses metadata and duration; the response is bounded,
untrusted text and is never rendered as HTML. Automatically selected synchronized
lyrics are written atomically beside the audio when writable; otherwise they
mirror the relative path under `.musiclib/lyrics/`.

Schema 1 files in `.musiclib/lyrics/listening/<hash>.json` hold local edits,
a timed translation and up to 512 bookmarks or saved lines. The hash includes
the relative audio path, title, artist, album and duration. Reads validate the
recording identity independently of the SQLite track ID. Atomic writes require
the previous revision and preserve malformed or newer files. Restore original
removes only the edited LRC. Imported LRC files are bounded UTF-8 text.
Enhanced word tags and repeated timestamps survive editing and export.
Translations match the nearest original line within 1.5 seconds. The editor
retains up to six interrupted drafts in memory until the WebView closes.

V1.3 user choices use schema-v1 JSON at
`.musiclib/lyrics/preferences/<relative-audio-path>.json`. Each document carries
the relative path, local recording metadata/duration identity, selected provider
recording identity and safe rendered document, plus a ±15-second line offset.
The stored track UUID is evidence, not the only lookup key, so a disposable index
rebuild does not lose the choice. Invalid/newer documents are not overwritten.
Resetting a manual selection preserves its offset; neither action rewrites audio.

LRCLIB query payloads are disposable app-data at
`basis/lyrics/provider-cache.json`, capped at 64 entries and 8 MiB. The optional
device-local setting is off by default. When enabled, the player requests only
the next play-order item while playback is active; a new queue target invalidates
the previous generation and stale results cannot enter the cache. An in-flight
HTTP operation remains bounded by D60 and never blocks playback. Matching and
persistence follow D55–D60 plus their scoped V1.3 extensions.

Automatic requests share an in-flight lookup by recording key. A visible
panel can take over a pending prefetch. Hiding or leaving the panel cancels
its request ID. An already sent request can finish within D60, but a stale
consumer cannot start a fallback search or persist its result. Parsed provider
data is reused while the file stamp matches. Up to three embedded lyric
results are retained by audio path, size and modification time.

Network calls originate in Rust, with the official updater plugin as the only
separate stack. Apply the D60 timeouts and response limit. LRCLIB and updater
calls have cancellation and non-fatal errors. No
network is required for scanning, search, playback, views, playlists, themes, or
already saved lyrics. Manual search may present rejected automatic candidates for
deliberate confirmation, but it does not alter the conservative automatic matcher.

Metadata normalization is always local and offline. MusicBrainz Web Service 2
provides optional enrichment on request. Scanning and playback remain local.
Suggestions require explicit confirmation and leave audio tags intact. See D11–D18 and the
metadata provider section in `DECISIONS.md`.

## Updater

Use the official Tauri v2 plugin and only its signature-verified mechanism. The
stable endpoint is
`https://github.com/JoaEinsson/Basis/releases/latest/download/latest.json`.
Preferences and `last_update_check` are local. The startup check runs in the
background at most once every 24 hours; installation always requires explicit
consent in the MVP. GitHub Actions publishes Windows x86_64 NSIS and Linux
x86_64 AppImage artifacts. Tauri signing is mandatory; Authenticode is not
available initially and must not be implied. See `RELEASE_AND_SIGNING.md`.

## Trust limits

- UI strings: maximum 16 KiB per field after parsing;
- embedded artwork: skip above 25 MiB;
- decoded image: reject above 40 megapixels;
- limit artist/genre arrays and network response sizes;
- strict CSP, minimum Tauri capabilities, no shell plugin;
- no `dangerouslySetInnerHTML`;
- use `#![forbid(unsafe_code)]` in first-party modules where feasible.

### Portable edits (0.10)

An edit replaces a sparse map per relative path in the bounded, atomic
`.musiclib/overrides/tracks/catalog.json`. A revision guards stale editors.
One previous batch supports undo. Missing fields inherit tags, empty strings
clear them. The picker stages up to 16 sanitized covers for one library in memory,
with a combined 32 MiB limit.
On acceptance its digest addresses a WebP in `.musiclib/overrides/artwork/`.
The SQLite projection compares per-track stamps in addition to file stats.
It preserves original title, artist and album for lyrics and note identity.
Newer or malformed catalogs reject edits and scans fall back to file tags.

### Metadata lookup (0.11)

The editor sends only manually requested tags to [MusicBrainz](https://musicbrainz.org/doc/MusicBrainz_API).
The desktop worker limits the process to [one request per second](https://musicbrainz.org/doc/MusicBrainz_API/Rate_Limiting)
and backs off on 429/503. Cached responses expire after seven days. Scores
compare title, artist, edition name and local duration. Pause finishes the
current track and cancel ignores late results. No suggestion is committed
until the normal edit review. Single and batch selections default to blank
fields. Each new search resets the option to replace existing values. Both
paths preserve excluded fields and changes made since lookup. Automatic batch
fill requires a unique best score of at least 85 and skips conflicting IDs
and manually selected alternative editions. A selected release UUID enables a separate
[cover request](https://musicbrainz.org/doc/Cover_Art_Archive/API).
Revisit [Discogs](https://support.discogs.com/hc/en-us/articles/360009334593-API-Terms-of-Use)
if edition coverage warrants a second catalog with its own data-use terms.
[AcoustID](https://acoustid.org/webservice) needs an application key and an
explicit decision to introduce fingerprinting. Neither is enabled.

### Lyrics sources (0.12)

Device preferences order sidecars, embedded tags and portable mirrors after
authored edits and manual selections. A network gate also covers prefetch and
manual LRCLIB requests. Cached matches remain available offline. Manual previews
use the existing bounded provider cache. A user-initiated text search pages by
track ID, checking 64 local tracks at a time. Embedded reads are opt-in.
Translation and individual word timing edits use the same revision-checked
notes and enhanced LRC reader as playback. [TTML](https://www.w3.org/TR/ttml2/)
would need a bounded XML reader and explicit profile, time base and style
mapping. Defer it until representative licensed files can be round-tripped.
Musixmatch and [LyricFind](https://www.lyricfind.com/) require a provider
agreement review covering display, offline storage and export before integration.

### Device connections (0.13)

Connections are off by default. In Settings → Connections, supply a personal
[Last.fm application](https://www.last.fm/api/account/create) key and secret,
authorize in the browser and confirm. [ListenBrainz](https://listenbrainz.readthedocs.io/en/latest/users/api/core.html)
uses a user token. Discord uses a registered application ID and local desktop
[Rich Presence](https://discord.com/developers/docs/rich-presence/overview).
No application credentials ship with the repository. The Windows credential
store and Linux Secret Service (encrypted session) hold account secrets.

Scrobble time comes from active playback ticks, independent of history imports,
seeks or restored progress. Tracks longer than 30 seconds qualify at half
duration or four minutes, whichever comes first. A worker handles delivery.
Device-local state tracks at most 2,048 pending submissions and 512 recent
delivery IDs. Bounded backoff and per-service IDs avoid repeated enqueueing,
though a lost acknowledgment can lead to retries. Now-playing and Discord
presence are transient. Artist and folder exclusions filter future activity
and remove matching queued submissions. Private listening stops new activity
and defers queued retries. An already sent request cannot be recalled.

## Audio preferences

PlayerService owns machine-local output and processing preferences. The
AudioEngine adapter passes them to the pinned Voxio source in vendor/voxio.
The decoder mixes optional overlap before the output callback. The incoming
position includes audio already mixed. Playback rate changes pitch. Bypass
keeps settings for comparison. An unavailable output requires manual resume.

## Organization and reports

Schema 7 indexes sparse portable ratings and labels and projects played and
skipped event durations separately. Recent markers never add listening time.
Rankings and history filter skipped events. Complete albums count distinct
indexed tracks with a qualifying play during the period. Monthly and hourly
reports use local time. Session slots are machine-local per library and root,
restore paused, re-resolve paths and preserve current volume and mute.

Static playlist entries may carry a CUE start offset in milliseconds. CUE
playback starts at the selected chapter and continues through the recording.
Folders are optional playlist metadata. UTF-8 exchanges only resolve indexed
paths. M3U export refuses chapter loss. The desktop drop target is a separate
window so native file handling cannot intercept in-app drag and drop.

## Interface language and access

The webview resolves the device preference at startup. System mode maps
Portuguese locales to pt-BR and otherwise uses English. The app translates
interface strings and built-in view and token labels. User names, lyric text,
query keys and portable files retain their original values. Changing language
from the selector immediately saves the preference and reloads the webview.
The selector is disabled during pending theme edits.
The queue manages focus while open, including when entries are virtualized.

The collection start request carries track ID, optional occurrence index and
optional CUE offset together. The decoder receives the offset with the play
command so it can seek before buffering. Playlist paths are matched against
the active index. Windows drive paths from native dialogs and verbatim drive
paths from canonicalization use the same form during exchange.
