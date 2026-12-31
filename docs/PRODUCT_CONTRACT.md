# Current product contract

Published baseline: Basis 0.6.0. This is
the active summary, not a new specification or permission to implement every
roadmap item.

## Authority and scope

Explicit product-owner decisions take precedence. This contract governs current
work; [DESIGN_UX.md](DESIGN_UX.md) governs interface structure and interaction.
[ROADMAP.md](ROADMAP.md) supplies future sequencing, not evidence of delivery.
[STATUS.md](STATUS.md) separates implemented work from verification still open.

The original [specification](legacy/mvp/DATA_DRIVEN_MUSIC_PLAYER_SPEC.md) and
[D01–D90 decisions](legacy/history/DECISIONS_MVP.md) retain detailed data and
behavior contracts unless explicitly superseded. Read the relevant section when
changing that domain, not the entire archive on every task. Archived milestone
instructions and obsolete status statements are not the current execution plan.
A future feature that changes a locked behavior needs its scoped decision recorded
here before implementation; listing it in the roadmap does not silently change it.

## Data, library, and safety

- The user chooses one active music folder. Never move, rename, delete, or retag
  audio. Multiple recent roots do not imply a merged library.
- Metadata is the semantic center; folders are one navigation dimension.
  Identity, normalization, scanning, and album grouping are offline and deterministic.
  From 0.17, recent folders reopen only by explicit selection or restoration
  of the last folder. Check the saved library ID before reusing a mount path.
  A missing disk must never initialize a replacement library automatically.
- `.musiclib/` contains durable, portable authored state and normalized relative
  paths using `/`. SQLite, caches, machine settings, and the transient queue live
  in app-data. Rebuilding SQLite must preserve authored data.
- Validate paths and all external metadata, artwork, lyrics, playlists, and
  themes. Reject traversal and unsupported schemas safely. Do not overwrite
  invalid/newer portable data. Portable writes are validated and atomic.
- Store user-defined fields in a separate versioned document. IDs survive
  renames. Preserve unknown versions, keep personal values out of remote
  requests and reject unsupported rules without widening the result set.
- A library backup is an explicit offline snapshot of portable data only.
  Restoring a verified snapshot of the same library requires confirmation.
  Keep the entire previous state in a separate recovery folder, including
  damaged data. Never initialize a new library over an interrupted restore.
- From 0.17, a user-confirmed library move can resolve an ambiguous match
  across playlists, edits, lyrics and history. This extends D30 for explicit
  library-wide selections only. Suggestions never commit themselves. Keep
  historical events immutable, preserve repeats and reject occupied targets.
  Store confirmed path mappings separately from the 0.16.1 metadata catalog.
- From 0.10, explicit edits are portable, reversible display overrides. A batch
  applies to the selected paths, including when correcting a common album.
  The underlying tags and recording identity used by saved lyrics and notes
  stay intact. Imported artwork is decoded and re-encoded before storage.
- Preserve original track credits. Album grouping prefers album-artist metadata;
  the narrow, corroborated featured-credit normalization in D89 changes identity
  projection only. Since 0.24, an explicit semicolon within a track artist
  field also separates artist relations in credit order. For M4A only,
  interpret a slash between two names as a separator when the album confirms
  the first name. Prefer an explicit album artist, otherwise require
  independent, consistent credit in the same folder, album and year.
  Keep original credits for editing and recording identity. Never guess on
  compilations, conflicting credits, arbitrary slashes, commas or `&`.
- Use one Query/View Engine with parameterized SQL and field/operator allowlists.
  Centralize typed commands/events. Paginate/virtualize large collections and
  keep scanning off the UI thread; one corrupt file must not abort the library.
- No telemetry, cloud-account requirement, or Syncthing-specific conflict policy.
  Any future online metadata enrichment is opt-in, outside the scanner, and
  requires explicit acceptance of suggestions. No silent network-driven identity changes.

### Optional listening integrations (0.13)

- Last.fm, ListenBrainz and Discord are device-local and disconnected by
  default. Only explicit per-service connections enable sharing. Store API
  secrets and account tokens only in the operating-system credential store.
- Private listening pauses external sharing and retries, leaving local listening
  history intact. Never submit past library events on connection. Exclusions
  apply to artist names and folder prefixes. Never transmit local paths.
- Disconnect clears the service's unsent activity and local credentials.
  Favorite mirroring is separately opt-in and applies to new actions only.

## Playback, lyrics, and interface

- Queue is not playlist. Preserve canonical order, shuffle history, repeat
  semantics, and paused local session restoration; startup never autoplays.
  Preserve the `AudioEngine` boundary. Do not claim gapless/native behavior from mocks.
- Primary navigation is pinned Views in the compact top toolbar, never a
  permanent left sidebar. Search is an entity-aware main-canvas state distinct
  from the command palette. Back/Forward restores navigation; automatic playback
  never steals canvas focus.
- Playlists and the Insights icon default to visible and can be hidden and
  reordered in Navigation alongside pinned Views. Listening history has its own page (menu or Ctrl+H). Insights
  shows rankings and library reports without repeating the listening log.
- Recently Played lists each track once after five seconds of actual listening
  or natural completion, including past skips of at least five seconds.
  Seeking adds no listening time. D32–D34 still govern Listening history,
  rankings, lastPlayed and play counts. A portable recent event records the
  five-second crossing independently of the final played or skipped event.
- Layout owns structure and transitions. The Theme Engine owns all visual
  treatment through semantic tokens, including motion. Themes are sparse,
  non-executable JSON, with no CSS/JS/HTML or remote URLs.
- A user can exchange a theme as plain JSON or as a versioned
  `.basis-theme` ZIP. Package v1 carries only a manifest and one theme
  document. Reject unsupported entries and versions before import. Keep
  the same validated JSON in the library and never extract archive paths.
  Package v2 adds local pixel art in named PNG slots. Store the images in
  the same bounded portable document so backups, edits and duplication
  retain them. Only Basis supplies the renderer, styles, fonts and motion.
  Keep the artwork optional and outside the installed preset catalog.
- Optional scenes use built-in renderers with bounded theme parameters.
  Rich themes can target more capable hardware on both desktop platforms.
  Keep basic themes free of scene work. Respect reduced motion, visibility
  and playback state. Startup branding never delays interaction or audio.
- From 0.24, ship only Paper, Nocturne, Íris and Acid. Retire Chromatic
  from the catalog. Resolve its saved slot to Nocturne without rewriting
  the workspace. Preserve explicit overrides and artwork behavior when
  reading custom themes based on the retired ID. Keep experimental presets
  and their dedicated renderers outside the release.
- Keep Paper, Nocturne, and custom themes independent. Preserve accessible
  effective contrast, keyboard operation, reduced-motion behavior, and responsive
  recomposition. Expressive animation must not block actions or audio, animate
  virtualized geometry, or run perpetually without purpose.
- Lyrics wrap without horizontal scrolling. Artwork and lyric regions scroll
  independently where appropriate. Manual hiding centers artwork; explicit
  instrumental results temporarily do so without overwriting the preference.
  Missing/error lyrics are not instrumental.
- From 0.12, user edits and saved selections still take priority. The device
  can reorder or disable local sources and disable LRCLIB network requests.
  Remote lookup remains a fallback after local sources. A requested search of
  stored lyrics stays offline and ignores provider caches.
- LRCLIB retrieval, semantic evaluation, and selection remain separate. Prefer
  valid synchronized lyrics for the correct recording, not merely the first
  result. Live/remix/acoustic mismatches must not win on availability. Keep safe
  plaintext and review/error states; do not hardcode individual songs.
- D55 is narrowly extended for V1.3: an explicit device-local setting may
  prefetch only the next item in the active queue. It is disabled by default,
  cancels/discards stale targets, uses a bounded disposable app-data cache, and
  never walks the library or writes an automatic choice into portable state.
- D59 is narrowly extended for V1.3: a user may store a bounded per-recording
  line-timing offset with reset. Manual LRCLIB selections and offsets are
  portable authored data under `.musiclib`; provider responses remain an
  app-data cache. Neither operation rewrites an audio file or weakens automatic
  recording matching. New providers remain separately scoped.

## Identity and distribution

- Basis; executable `basis`; application ID `io.github.joaeinsson.basis`;
  repository `JoaEinsson/Basis`; Apache-2.0. Starting with 0.16, the interface supports English and Brazilian Portuguese. Follow the system language by default, with a device-local preference and English fallback. Preserve authored names, paths, lyrics, query syntax and portable data across languages.
- Supported release targets are Windows x86_64 and Linux x86_64. AMD64 also
  supports Intel x86-64 processors; it is not an AMD-only build.
- Preserve signed stable-channel updates, strictly newer stable SemVer checks,
  and signature verification. Never log/commit production private keys or bypass
  verification. Tauri signatures are not Windows Authenticode.
- Final Linux updater assets are `Basis.AppImage` and `Basis.AppImage.sig`.
  Versioning stays in release tags, application metadata, and update manifests.
  Desktop integration is explicit, per-user, and XDG-compliant, not an automatic
  side effect of launching an AppImage. Preserve its stable path through updates.
- Follow [RELEASE_AND_SIGNING.md](RELEASE_AND_SIGNING.md) for supported bundles,
  validation, signing, publication, and native smoke tests.

## 0.14 playback decisions

Audio settings are device-local. Gapless is the default. An overlap replaces
the handoff for two eligible tracks with known durations. Before 0.19, speed
also changed pitch. Bypass restores unity speed and disables processing without
forgetting settings or changing volume, mute or output. Changing the output
pauses the player. Recovering from output loss requires explicit Play.

## 0.19 audio decisions

From 0.19, speed changes from 0.5× to 2× preserve pitch. At 1×, audio
skips time stretching. Seeking, lyrics and play history use source time.

Named EQ presets are local copies of all ten band values. An explicitly
selected device may keep a separate curve. Returning to the system default
or disabling that choice restores the shared curve. Deleting a saved preset
leaves applied curves intact. Bypass and device loss preserve both curves.
Local volume analysis is explicit and cancellable. Embedded ReplayGain takes
priority and measured values are disposable. Never write tags into audio.
A CUE INDEX 01 starts an individual queue entry. Its exclusive end is the
next INDEX 01 in that file or EOF. Keep chapter titles and relative playback
positions while retaining the library recording's ID for history and edits.

## V1.2 scoped decisions (2026-09-07)

V1.1 is deferred, not a prerequisite for V1.2. Preserve the user's confirmed
paused suspension behavior. Output loss must pause playback and require explicit
Play rather than resume unexpectedly on another output (scoped extension to D44).
Mute preserves the selected volume and persists locally. Clearing upcoming items
preserves current playback and history. Native media commands share PlayerService
and never navigate/focus the app. Saving the displayed queue, including repeats,
as a named independent playlist is optional only if existing code makes it small.

## V1.4 scoped decisions (2026-10-15)

The owner reports startup performance improved after removing repeated startup
fetching. V1.1 is partially resolved by that real-machine report; further
optimization remains measurement-driven rather than a prerequisite.

Mini-player reuses the main window and PlayerService; returning to the full
window preserves the routed canvas. Normal/mini window bounds, shortcuts,
notification opt-in, and resume-position preference are device-local.
Startup always remains paused; the resume option chooses saved position or
the beginning of the current track. Sleep timer pauses via Rust, survives
WebView throttling/suspension within the running process, and cancels on exit.
In-app shortcuts remain local. Optional global playback shortcuts are
device-specific, initially empty and separate from SMTC/MPRIS media keys.
Windows registers explicit combinations. Linux delegates assignments to
the desktop portal. Shortcut actions never focus or reveal the window.

The optional phone remote starts off on every launch. It requires a selected
private interface, encrypted transport, desktop confirmation of a matching
pairing code and revocation. Limit it to playback controls and current track
details. No library browsing, file access, account credentials or remote
settings changes. No Internet rendezvous or port forwarding.

Imports resolve only indexed tracks inside the active library. Device exports
copy into a new folder selected by the user and never replace existing files.

Notifications are optional, off by default, and do not focus/navigate the app.
File registration adds Basis to the per-user Open With choices without changing
the default player. On Windows, NSIS registers the installed executable and
removes its own entry on uninstall. Development builds never register themselves.
On Linux, registration and removal remain explicit in Settings. OS/file
picker requests are reviewed before playback, resolve only inside the active
indexed library, and never choose another root implicitly. Files outside that
library get actionable feedback and leave the existing queue untouched.

## Desktop integration and update notes

Thumbnail controls share playback state without raising the window. Tray
minimization and login startup are opt-in, per-user, and reversible. Close
still quits. Login startup restores paused playback. Update notes contain
user-facing changes only. Signing requirements remain enforced separately.

## V1.8 playback and lyrics

- Immersive mode, a separate presentation window and floating lyrics are
  explicit actions. They share playback, never start another audio engine and
  never change the user's library. Presentation preferences stay device-local.
- D55 includes an explicitly opened lyrics display. D57–D59 retain automatic
  sidecar behavior. Explicit edits, local translations and personal markers
  live separately in versioned recording-bound files under `.musiclib/lyrics`.
  They survive rebuilding the index. Imported files remain untouched. Only
  explicit export writes a standalone LRC. Word timing uses supplied tags.
- In 0.20, pronunciation and transliteration are independent, optional timed
  texts. Local imports and edits never replace lyrics or translations.
  Reading preferences stay on the device.
- A–B is temporary and belongs to the current queue item. The waveform timeline
  and live visualizer default to on, with the visualizer capped at 24 FPS by
  default. Both respect saved device preferences and must not block audio.

## 0.21 listening choices

Discovery uses only the active index. A recent marker or skip does not count
as a play. Calendar periods use local time. Shuffle may space repeated artists
and albums without dropping queue occurrences or changing past playback.
Continuation is opt-in. Respect repeat, stop after track, loops, device loss
and manual pauses. Never play on startup or navigate on automatic changes.

## Documentation maintenance

Keep this contract and STATUS concise. ARCHITECTURE describes the implemented
system, not speculative scaffolding. ROADMAP contains only active/future cycles.
Move closed-cycle evidence into a named archive, retain unresolved checks in
STATUS, and update links when moving documents. Never delete historical evidence
or treat an archived checklist as an instruction to restart a finished milestone.
