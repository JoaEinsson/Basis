# Basis roadmap

The current cycle covers 0.25.0 on top of 0.24.0. See [STATUS.md](STATUS.md)
for implementation evidence and remaining checks. Version numbers below
identify development scope. Publishing and tagging are separate operations.

## Release sequence

| Version | Scope |
| --- | --- |
| 0.8.1 | Queue and playlist integrity, history segments, invalid inputs, interruption recovery, manual reindex |
| 0.9.0 | Queue virtualization, IPC and disk traffic, cache budgets, keyboard and zoom, CI, resource measurements and 1k–100k stress tests |
| 0.10.0 | Portable metadata and artwork overrides, single and batch editing, preview, guest credits, renumbering, undo and restore |
| 0.11.0 | Optional MusicBrainz and Cover Art Archive lookup, edition and field comparison, batch control and cache. Evaluate Discogs and AcoustID |
| 0.12.0 | Lyrics provider preferences, manual comparison, local text search, word timing, translation editing and LRC exchange. Evaluate licensed providers and TTML |
| 0.13.0 | Optional Last.fm, ListenBrainz and Discord integrations, private listening, local retry and account controls |
| 0.14.0 | Device selection, ReplayGain, crossfade and gapless modes, fade, equalizer, speed and bypass |
| 0.15.0 | M3U, CUE, ratings, labels, duplicates and relinking, playlist folders, queue actions, sessions, file actions and listening reports |
| 0.16.0 | English and Brazilian Portuguese, accessibility and resource checks, Linux packaging, Flatpak evaluation and documentation |
| 0.16.1 | Playlist and selection improvements, MusicBrainz field replacement, streamlined Insights and Windows Open With registration |

## Library, playback and integrations

### 0.17.0 — Library integrity and format compatibility

Detect external moves and renames. Preserve listening history, favorites,
ratings, playlists, lyrics and edits when reconnecting a track. Review
ambiguous matches. Diagnose damaged data, back up and restore `.musiclib`,
and recover interrupted writes without overwriting the only good copy.
Keep the index intact on disconnect. Let the user reopen recent folders
with one active library at a time. Standalone playback outside the library
requires a separate product decision.

Include custom fields in the backup, restore and relinking plan before
exposing them in the editor. The 0.16.1 reader rejects unknown keys in the
track override catalog. Keep that catalog readable and store field definitions
and values separately in versioned, atomically written files under `.musiclib/`.
Use stable field IDs so renaming a label preserves values and saved rules.
SQLite remains a rebuildable index.

Test a shared library with 0.16.1 and the new reader in both write orders.
Editing standard tags in the older app must preserve custom data. Protect
saved views and smart playlists that reference new fields, too. An unsupported
rule must never silently broaden results or be dropped on save. Verify recovery
after an interrupted write, backup restoration, relinking and a clean reindex.

### 0.18.0 — Metadata and user-defined fields

Match recordings with Chromaprint and AcoustID. Review MusicBrainz albums by
edition, country, release year and track position. Offer alternate covers and
resolutions, optional artist photos and biographies, filename extraction,
detailed credits and multi-level undo. Preview changes before saving.

Make custom fields a core part of the metadata editor before 1.0.

- Define fields per library and edit values on one track or a selection.
  Support text, numbers, dates, lists and yes/no. Distinguish an unset value
  from zero or no. Examples include mood, occasion and where a song was first heard.
- Surface fields automatically in filters, table columns, sorting, grouping,
  saved views and smart playlists through the shared Query/View Engine.
  Validate operators by type and bind field IDs and values as SQL parameters.
- Preview batch changes, support undo, and show affected views and playlists
  before deleting a field or changing its type. Keep personal values local
  to the library and outside MusicBrainz lookups and replacements.

Acceptance check: create a list field named “Humor”, assign “Calmo” to
several tracks, group by it and save a matching smart playlist. Rename the
field, reopen the library on another device and rebuild the index. The same
tracks must still match and the original audio files must remain unchanged.

### 0.19.0 — Audio

Analyze missing ReplayGain locally. Add per-output and custom EQ presets,
pitch-preserving speed, CUE boundaries, AIFF, WavPack, APE, playback details
and Bluetooth recovery. Evaluate exclusive WASAPI and bit-perfect playback.

### 0.20.0 — Lyrics and Now Playing

Check provider APIs and licenses. Extend translation layouts, pronunciation
and transliteration, word timing, typography, layouts, the sync editor and
track transitions. Preserve reduced motion and offline editing.

### 0.21.0 — Offline discovery

Rediscover old favorites, less played tracks by favorite artists and music
from the same season in past years. Suggest full albums and daily mixes.
Reduce shuffle repetition, offer optional queue continuation, and show
monthly and annual statistics and an annual recap. Use local history only.

### 0.22.0 — Integrations and distribution

Streamline Last.fm and Discord. Add global shortcuts, optional paired LAN
remote control with revocation, player and playlist imports, export copies to
external devices, file manager integration and Flatpak. Evaluate Flathub.

## 0.23.0 — Interface and theme authoring

Release scope and acceptance checks. The baseline is 0.22.0.

### 1. Navigation and playback

- Use the existing toolbar history on Artist and both the empty and populated
  Now Playing screens. Keep Back within a multi-step edit. Preserve Escape
  for the foremost dialog and full screen. Give an empty player a useful
  library destination. A direct launch needs a valid way home.
- Make the album and each identified artist below the cover keyboard and
  pointer links. Reuse the current track destinations lookup, extended to
  ordered artist identities. It currently resolves only the first artist.
  Never infer a link by splitting display text. Leave unresolved credits as
  text. Ignore stale responses on skips, edits and library changes.
- Test the round trip from a filtered, scrolled album list through playback
  and an artist page. Restore scroll and focus, keep the queue, position
  and lyric visibility, and allow automatic track changes without navigation.

### 2. Shared controls and browsing

- Establish restrained primary, secondary and contextual actions, type sizes,
  focus, disabled, menu, error, pending and undo states in both languages.
  Keep the title area draggable. Give the two narrow toolbar menus distinct
  purposes and labels. Let the top bar share the page surface, with enough
  contrast when content scrolls beneath it. Keep the transport anchored.
- Home currently stacks navigation, mix tabs and a repeated mix heading.
  Keep the overview immediately accessible, use one mix selector with a
  single heading and place Play beside it. In Insights choose the report
  first, then show only relevant time controls. Avoid repeating the year.
- Check covers, fallback art, virtual rows, folder trails, album and artist
  detail, search, palette, saved views and playlists with long names.
  Distinguish focus, selected, hovered and playing. Use opacity and local
  transitions without changing row geometry. Keep keyboard and touch access.
- In Queue, move Stop after this track out of the full-width default action.
  Show its active state next to the affected item with a direct way to undo.
  Keep auto-continue discoverable and explain disabled states on demand.

### 3. Editing, transfers and settings

- Separate choosing an edition, matching tracks and reviewing changes in
  the same editor. Automatically prepare unambiguous matches after explicit
  lookup. Highlight conflicts and changes, group common album values once,
  and expose per-track exceptions. Keep a persistent commit action and
  undo by field. Apply this pattern to credits, artwork, filename extraction,
  AcoustID, artist profiles and personal fields. Preserve drafts on return.
- Show unavailable import items first with the filename and optional path.
  Offer equally weighted choices for playlist export and device copy.
  Include destination, collisions, progress, cancellation and partial results.
- On narrow windows use a single section picker in Settings. Split ordinary
  folder choices from maintenance and restore. Keep device and EQ presets
  together and reveal analysis detail while running. Show shortcut removal
  only on assigned rows. Group service actions by connection state, with
  credentials on demand. Distinguish cancelling a pairing from stopping the
  remote. Preserve confirmation for pairing, replacement, restore and writes.
- Keep the lyric editor focused on the current line and preview. Move drift,
  offsets, import and export into contextual tools. Make the current reading
  editable from the same place. Show actual type size and spacing values.
- Recheck first launch, offline, empty, unavailable, error and recovery
  states, update prompts, mini-player, floating lyrics, presentation, full
  screen, file opening and mobile remote. Keep short status text only when
  it changes a decision. Preserve source credits and accessibility labels.

### 4. Theme engine and motion study

- Use one Basis mark for the phone and desktop. Draw it from waves on launch
  using the active palette. Skip the animation for reduced motion.
- Prototype one bounded corner effect before expanding the editor. Compare a
  static baseline, vector contours from a small metaball field and a low-cost
  fallback. Measure frame time, CPU, memory and audio continuity with lyrics,
  artwork changes and scrolling. Test at 24 and 12 FPS on WebView2 and
  WebKitGTK, including Linux. The older notebook targets basic themes. Stop when hidden or paused.
- The existing display samples peak levels. Measure bass energy separately
  from the audio tap with the actual sample rate, off the audio callback.
  Share one bounded stream with the meter. Compare short and rolling energy
  for transients, gate silence, cap consecutive hits and reset on seek.
  Start with 45–140 Hz, 40–80 ms attack and 650–1200 ms return. Check sustained
  bass, kick drums, cymbals, speech, quiet masters, rapid skips and crossfade.
- Keep scene structure and rendering in Basis. Expose a typed, allowlisted
  background, corner, palette, spread, response, decay and glow
  through the registry and resolver. Keep device motion and resource limits
  authoritative. Test old themes, new exports opened in 0.22, inheritance,
  duplicate, reset, unknown fields and invalid ranges before fixing the schema.
  Provide a static base for older readers. No theme scripts or remote assets.
- Basic mode should offer a palette, visual intensity and a simulated hit.
  Advanced mode exposes validated parameters, individual reset and search.
  Preview real text, selection, lyrics and transport at rest and peak.
  Recreate both presets from the public editor and round-trip through JSON.
- Light study: warm paper, plum text, raspberry controls and violet, rose
  and coral pigment. Dark study: green-black canvas, ivory text, lime
  controls and emerald, chartreuse and honey pigment with a local glow.
  Keep the player surface distinct. Protect text, artwork and focus from
  the effect. Reduce it in dense views and keep auxiliary windows static.
- Ship Paper, Nocturne, Íris and Acid. Defer the pixel landscape and
  alternate wordmark to a separate theme project.

## 0.24.0 — UX audit and theme selection

Review the 0.23 interface changes before distributing them together.
Check navigation, playback, settings, editors, and the four built-in
themes. Prioritize tasks that are difficult to find or finish with a
keyboard or at a narrow width. Preserve older custom themes.

### Acceptance

Compare before and after at 640 × 560, laptop and desktop sizes, with
English and pt-BR, keyboard, touch, zoom, reduced motion, high contrast
and long metadata. Include Paper, Nocturne, Íris, Acid and a custom
theme from an earlier version. Verify text at 4.5:1, large text and essential
controls at 3:1 against composited backgrounds at rest and peak. Record
actual desktop checks separately from mock data and simulated beats.

## 0.25.0 — Portable theme packages

Import and export theme packages alongside JSON. Preserve local pixel
art through editing, duplication and export. Keep the four built-in themes
and verify that switching themes clears custom styling.

## Earlier cycle references

### V1.1 — Startup performance and reliability

The owner reported better startup after repeated fetching was removed.
The current pass covers watcher events, indexing and history, playback,
read coalescing, thumbnails and grids, lyrics, rendering, and measurement.
See [performance evidence](PERFORMANCE.md) for the Windows comparison and
remaining Arch/KDE validation. No cross-platform budget has been agreed.

- Measure cold/warm launch, time to responsive shell and usable library,
  database open/query/projection work, peak memory, and UI stalls separately.
- Use the reported Arch/KDE i3-6006U with 4 GB RAM as a real validation target;
  distinguish app work, disk pressure, and WebView/platform behavior.
- Render the shell and restored paused session early; load collection data
  progressively. Avoid redundant full scans, full-library transfers, and renders.
- Keep progress/error/retry states usable during indexing and recovery.
- Preserve incremental watcher updates, durable state, and audio continuity.

Exit: reproducible before/after results with hardware, library size, and build
recorded; measurement-based budgets agreed before optimization; input and audio
remain usable during startup/scan/scroll. Test cold and warm starts, missing
folders, rebuildable SQLite, and failure recovery. No invented timing claims
from a browser fixture or a different machine.

### V1.2 — Player and operating-system controls

Current implementation priority; V1.1 dependency waived by the product owner.
Preserve the already-working paused suspension restoration. On output loss,
pause and wait for explicit Play after recovery. Mute preserves volume and local
state. Saving the queue as a playlist is optional and only enters this cycle if
existing infrastructure keeps the implementation small.

- Audit and complete Linux MPRIS and Windows SMTC: playback state, title,
  artist, artwork, transport/media keys, and seek where the platform supports it.
- Recover cleanly from suspend/resume and default-output-device changes.
- Complete mute behavior and queue actions: clear upcoming, save as playlist,
  and consistent session restoration, reusing existing implementations.
- Ensure external controls and in-app controls use the same playback state.

Source implementation includes MPRIS/SMTC projection and commands, sanitized
artwork metadata, persistent mute, safe output-change pause, clearing upcoming
items, and the small queue-to-static-playlist reuse. Automated and browser checks
are green. Keep this cycle open until the native exit matrix below passes.

Exit: native Windows and Arch/KDE tests cover controls while the window is
unfocused, paused restoration without autoplay, track changes, suspend/resume,
device loss, and queue semantics without duplicate commands or stale metadata.

### V1.3 — Lyrics 2

Depends on reliable playback position and track identity.

- Complete manual candidate search/selection and persist the selected source
  with recording identity; build on existing candidate review rather than replace it.
- Add a per-track synchronization offset with reset and clear feedback.
- Define durable storage/migration for user lyric choices and offsets, separate
  from disposable provider cache and without rewriting audio files.
- Add bounded next-track prefetch only with explicit network behavior/settings,
  cancellation, cache limits, and no whole-library fetching. Record its scoped
  change to D55 before implementation.
- Keep synchronized/plain/instrumental/missing/error states distinct. Preserve
  conservative automatic matching and enable deliberate user correction.

Source implementation adds editable LRCLIB search, deliberate candidate
selection, portable recording-bound choices, a bounded ±15-second per-track
offset, reset controls, and optional next-item prefetch. Prefetch is disabled by
default, runs only while playing, discards superseded targets, and uses an
app-data cache limited to 64 lookups/8 MiB. Automatic matching remains unchanged.
The automated recording-version, malformed-LRC, offline-cache, cancellation,
and restart/reindex matrix is green; packaged live LRCLIB behavior remains in
the exit matrix.

Exit: regression matrix spans original/live/acoustic/remix recordings, differing
release tags, durations, malformed LRC, offline/cache behavior, track-switch races,
and preference survival after restart/index rebuild. No song-specific production
branches. Document the scoped extension of D59 for offsets before implementation.
Translations, word-level timing, and additional providers require separate
feasibility/licensing decisions; they are not promised in this cycle.

### V1.4 — Everyday desktop use

Builds on V1.2; lyric-aware presentation uses V1.3 where relevant.
Authorized by the owner on 2026-10-15, including the Windows/Linux controls audit.

- Mini-player with accessible controls and reliable window-state persistence.
- Sleep timer with cancel/remaining-time feedback and no surprise autoplay.
- Expose useful listening history and configurable resume behavior, keeping
  default startup paused and portable history semantics intact.
- Configurable shortcuts with conflict handling; current-track navigation to
  album, artist, and folder through existing navigation states.
- Optional notifications and explicit file/folder opening/association flows.
  OS registration must remain user-controlled and reversible.

Exit: keyboard-only operation, narrow/normal layouts, multiple monitors,
restart persistence, timer completion/cancel, and platform entry points pass
without stealing focus or changing the active library implicitly.

### V1.5 — Audio controls

Depends on V1.1/V1.2 measurements and device recovery.

- Explicit output-device selection with safe fallback when a device disappears.
- ReplayGain track/album modes with clipping protection and defined behavior
  for missing/invalid tags; no destructive loudness normalization of files.
- Optional crossfade, with a documented relationship to gapless playback.
- Evaluate a modest equalizer/DSP path behind the existing audio abstraction;
  ship only with bounded CPU/memory use and a transparent bypass mode.

Exit: format/device matrix, transitions, volume/clipping behavior, bypass,
and continuous playback under load pass on Windows and the modest Linux target.
No claims of exclusive or bit-perfect output without independent verification.

### V1.8 — Playback and lyrics

1. Now Playing layouts, cover palette, transitions and immersive full screen.
2. Word timing, local translations, line search, typography and instrumental breaks.
3. Floating lyrics, click-through and a separate presentation display.
4. Local LRC import, synchronization editor, drift correction and export.
5. Playback preview, waveform, A–B loop, bookmarks and track information.
6. Optional live audio visualization, frame limits and reduced motion.

Verify offline, invalid input, restart, playback continuity, window lifecycle,
keyboard navigation and resource use on both supported platforms.

## Outside this program

Streaming services, accounts/cloud sync, recommendation radio, automatic online
metadata rewriting, and a new audio architecture are not part of these cycles.
Any metadata lookup requires explicit opt-in. Historical M9/backlog
items do not automatically enter this roadmap.

## Delivery rules

Each cycle is a bounded set of usable vertical slices, with empty/error states,
proportional automated tests, and native evidence where needed. Keep existing
playback, library portability, themes, lyrics, and signed updates working.
An external smoke-test blocker stays explicit while independent work proceeds.
Do not publish a release as fully verified while its required native checks are open.

After each cycle, update STATUS and implemented ARCHITECTURE details; archive
closed evidence rather than growing a perpetual execution diary. Do not create
a new plan document for every small fix.
