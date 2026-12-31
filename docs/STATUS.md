# Current status

Release metadata is prepared for 0.25.0 on top of 0.24.0.
Packaging, publishing and tagging are separate. See the
[earlier implementation evidence](legacy/history/STATUS_through_0.15.md),
[architecture](ARCHITECTURE.md) and [release runbook](RELEASE_AND_SIGNING.md).

## 0.25.0 — Portable theme packages

Appearance exchanges JSON, stored ZIP v1 themes and v2 packages with PNG
artwork. Pixel themes support Night and Dusk palettes. The four built-ins
stay unchanged. The gallery is maintained in a separate repository.
All 236 frontend tests passed. Rust imported the unpacked sample in a
temporary library, selected it, duplicated it and reimported the export.
Edge fixtures verified both palettes, volume dragging, the editor and
cleanup on switching to Nocturne and Paper. Next check native file
selection, export, reimport and playback in a disposable library on
Windows and Linux. Pages deployment remains manual.

## 0.23 interface and 0.24 UX audit

Now Playing links indexed credits and albums. Artist and playback use toolbar
history. Home uses a mix picker, Insights puts the report before its period
and Queue locates stop-after on the current row. Launch waves and the phone
mark use the Basis identity. Appearance ships Paper, Nocturne,
Íris and Acid. Nocturne replaces Chromatic in the selector. Custom
themes retain explicit overrides and artwork behavior.
Íris stretches and recoils slowly. Acid sends smaller drops farther and
lights their edges. Both use the meter’s output stream. The editor exposes
viscosity and three simulated bass strengths.

The toolbar shares the canvas in every theme. The playing indicator animates
only during playback with motion enabled. Narrow Settings uses a section
picker. Tag review groups identical edits and preserves per-track undo.
Import lists missing entries first. Device copy shows destination and progress.
Lyrics timing and file tools are contextual. Theme previews include selection,
text, lyric colors and transport. Motion caps include 12 FPS.

Search offers library shortcuts. Track lists support keyboard navigation
across discs. Theme previews are temporary and section changes preserve
drafts. Desktop and Updates load on demand.

Artist pages and Now Playing split semicolon credits on new and existing
indexes. Regression tests cover reopening a combined credit, unchanged
album keys, dates and play counts, and sharing exclusions. A read-only
check of 12 real M4A tracks with Lofty and the album projection produced
one album instead of two and separated a confirmed guest credit. Tests
cover losing that evidence after removing a sibling from the test index.
The owner confirmed Windows playback before these fixes.

Verified 228 frontend tests, typecheck, lint, production web build and
10 release tests. Windows passed 199 Rust library tests (26 ignored), the
signature test and Clippy. WSL passed 197 (25 ignored), two integrations,
standard and Flatpak Clippy and a Linux debug build. Both dependency audits
passed with 14 allowed Cargo warnings. The 0.22 reader built from the tag
preserved the reactive presets' scene tokens on re-export.

Edge checked 22 fixture routes in pt-BR at 640 × 560 and English at
1120 × 720. The sweep found no page overflow or unlabeled controls in
its sample. Separate 125% CSS zoom and forced-color captures verified
toolbar overflow, switch indicators and theme swatches in Search and
Appearance. In Edge fixtures at 1280 × 720 and 640 × 560, ten Now Playing
options switches kept the tab bar stationary and avoided horizontal
overflow. Eight animated and two skipped motion as configured.

Dialogs, popovers and menus share resize motion. Edge recorded 26 animated
editor transitions across Credits, custom fields, review and discard, plus
eight immediate switches with reduced motion. Artist profile, smart playlist,
view options and filter fixtures also animated without horizontal overflow.
Recheck the editor transitions in packaged WebView2 and WebKitGTK.

Edge captured four opening rings and the final Basis mark in all four
palettes. Reduced motion skipped the intro. Check the new intro in
packaged Windows and Linux builds.

The track editor has a dedicated scroll region and space for focus rings.
Edge fixture drags at 1280 × 720, 960 × 600 (125%) and 800 × 1000 moved
the content with no outer scrolling. Both editor tests passed, including
a semicolon credit through review and back. Recheck dragging in packaged
WebView2.

Edge screenshots used fixtures at widths from 640 px up. An isolated
WebView2 window with simulated audio at 1150 × 700 showed 225 distinct
bar transforms in 3 s and one with reduced motion. Íris and Acid drew
33 and 64 updates each over 3 s at 12 and 24 FPS caps. The 95th percentile
animation frame interval was 14–17 ms. Ubuntu WSL WebKitGTK MiniBrowser
with software rendering showed 68 bar transforms and one with reduced
motion. Both ink themes drew 35 updates at 12 FPS and 65–66 at 24 FPS.
Animation frame intervals were less consistent (81–130 ms at p95 for
the ink scenes). Nocturne had a separate cold-start stall.
The WSL plugin scanner warned at startup. These checks used synthetic
audio and do not establish sustained CPU, memory or playback continuity.

Next check packaged WebView2 and Arch/KDE WebKitGTK with real playback,
seeks, pause, minimize, scrolling, full screen, transfer cancellation and
long credits. Finish peak contrast, physical touch, OS zoom and native
high contrast checks.

## 0.17.0 library integrity

Settings → Library now offers recent folders, integrity checks, backup,
restore and missing-track review. Windows tests with temporary folders
covered drive replacement, interrupted restore, ambiguous moves, return
at the original path and rebuilding the index after a confirmed move.
Further Windows tests covered a second move and reuse of the same path,
an undo-only field value, and a target with an unindexed favorite. Conflicts
with an existing lyric edit or a different recording preserved the original
notes, field assignments and path mappings. After
restore and a clean index, CUE titles, repetitions, boundaries and the
Humor → Calmo playlist still matched. Integrity checks identified both
dependent files for missing or mistyped fields. Invalid snapshots were
refused and the previous tree was retained when restoring a good one.
Windows (`node scripts/check-field-compat.mjs`) and Ubuntu under WSL
compiled an isolated v0.16.1 editor and tested both writer orders. On Windows, the probe uses
a short temporary path for the original SQLite reader. The old editor preserved
the new fields, saved view and smart playlist byte for byte. Reopening and a
clean reindex preserved the standard edits and playlist results.
Headless Edge covered
pt-BR at 640 × 560 and English at 1160 × 720 with simulated native commands.
In Ubuntu's WebKitGTK the Portuguese integrity check reported six healthy
data files. Reindexing retained all four disposable tracks.
An isolated Windows release build with WebView2 selected a four-track
folder in pt-BR, created a backup, switched to English, opened a one-track
folder and returned via Recent folders. With the test folder temporarily
unavailable at startup, the app kept both shortcuts. Reconnecting restored
the paused queue without a restart. After confirming restore, the six files
in both the restored tree and `.basis-recovery/` matched the backup by SHA-256.
Rebuilding kept both Calmo matches and the four original WAV hashes.
Static playlists now share one SQLite read transaction for paths and
suggestions. A [10,000-track probe](PERFORMANCE.md#missing-playlist-entries)
and regression tests cover missing, ambiguous and repeated references.
Album detail now uses the toolbar for Back. A Windows regression test with
two albums preserved Home ordering after creating and editing a sibling LRC.
Adding a WAV promoted the album and removing it restored the previous order.
Check physical drive removal and installed builds on Windows and Arch/KDE.

Standalone playback outside the library still requires a separate decision.

## 0.18.0 metadata

Edit details now includes typed personal fields, batch preview, dependent
views and playlists, and extraction from filenames. The query engine uses
stable field IDs for filters, sorting, columns, grouping and smart playlists.
Temporary Windows libraries covered Humor → Calmo, a label change, reindex,
restore and ten undo steps for standard edits. MusicBrainz → Album editions
includes track pairing, release selection and artwork previews. Headless Edge
exercised the edit and review screens in both languages and themes with
simulated IPC, including track credits, AcoustID and artist profiles.
Windows passed 185 frontend tests, 154 Rust unit tests, the updater signature
test, Clippy, types, lint and build. A later parallel test exposed a race
between artist and album previews. The fix retains previews by library ID
and digest under the same memory limit. Live requests returned album editions,
an archive thumbnail, 11 recording credits, five articles and an attributed
Commons photo. Provider requests occasionally returned busy. The synthetic
11,025 Hz fingerprint matched FFmpeg. Backup, rebuild, undo and relinking
used temporary libraries. A Windows → Ubuntu/WSL → Windows round trip with
separate fixtures passed in both directions. Only the music tree and a test
marker crossed the boundary. Each destination rebuilt SQLite twice, checked
the renamed field, view, playlist order and original WAV bytes. Test AcoustID
with configured credentials and check packaged desktop dialogs separately.

## 0.19.0 audio

Audio settings include named EQ presets, output-specific curves and local
ReplayGain with cancellation. Track information shows the active stream.
Headless Edge used simulated IPC in pt-BR Nocturne and English Paper for
these flows. Windows desktop tests with synthetic files passed for gain,
AIFF 16/24-bit, WavPack PCM, silent APE, seeking and overlap. Two seconds of
440 Hz measured 439.67–440 Hz across 50%, 125% and 200% tempo in DSP tests.
All 11 Windows audio checks passed, including CUE seeks and handoff, forced
output loss with a stale resume request, and non-silent APE samples compared
with FFmpeg. Edge simulated CUE queue and playlist behavior in both locales.
191 web tests, 160 Rust tests, the signature check, 30 Voxio tests, Clippy,
TypeScript, ESLint and web build passed. Shared WASAPI is documented in
ARCHITECTURE. Under WSLg, ALSA's Pulse plugin reported transient I/O errors
before its first buffer. After the startup fix all nine native playback
checks passed twice, including natural continuation. Two Windows tests
forced an output rebuild. A stale Resume and a late suggestion after
Stop both left the replacement output paused until explicit playback.
Windows and Ubuntu imported a two-file CUE with INDEX 00 and INDEX 01
in different files. In the Windows release build the preview matched
three entries, the playlist showed all three titles and ranges and the
middle chapter played with a duration of 12 seconds. A separate
muted audio check on Windows and WSLg confirmed gapless handoff from a
1,200 ms tail to the first 600 ms of the next recording.
Physical Bluetooth loss and Arch/KDE remain open.

## 0.20.0 lyrics

The local SRT/WebVTT source, reading layers and sync editor passed 192 web
tests, 163 Rust tests, signature verification, Clippy, TypeScript, ESLint and
web build. Edge with simulated IPC covered the compact editor, reverse layout
and stacked/parallel readings in pt-BR Nocturne and English Paper. WebView2
loaded two WebVTT markers offline. Clicking the second while paused sought
to 0:30 of 1:25. Closing and reopening restored the same paused position.
The Windows file dialogs exported both markers as LRC and reimported them
over a changed draft without saving a lyric edit. Check Linux pickers and
synchronized presentation on a second display.
On Ubuntu under WSL, WebKitGTK loaded a local WebVTT beside a
silent WAV, followed successive lines and revealed timing controls on hover.
The active line remained visible after a half-second offset and reset.
Windows playback resolution and offline search tests distinguished
multi-dot filenames, including ambiguous and unique legacy LRC mirrors.
LRCLIB is still the only online source. Other services need approved access
to full lyrics.

## 0.21.0 discovery

Home opens five local selections. Insights now includes a monthly and
annual recap. Queue continuation is off by default. Windows passed 194 web
tests, 166 Rust tests, the signature test, Clippy, types, lint and build.
Edge with simulated IPC covered both locales and themes, the compact queue,
album suggestions and calendar controls. The queue test also passed after
tightening undo and resume handling. On Windows the muted native audio test
reached the end of a temporary queue and started the next daily selection.
Slow discovery could miss the decoder handoff. Tests now cover a result
withheld until after the decoder stopped, cancellation, empty results and
a two-second timeout. All ten native player tests passed on Windows and
in three consecutive WSLg runs. One earlier WSLg run timed out connecting
to PulseAudio before the chapter test opened its output.
The [synthetic catalog check](PERFORMANCE.md#022-discovery) measured the
daily selection and album suggestions at 1,000 through 100,000 tracks on
Ubuntu under WSL. Check sparse libraries and HDD performance on Arch/KDE.

## 0.22.0 integrations

Settings includes global shortcuts, Last.fm authorization on return,
optional Discord details and a phone remote. Playlists previews imports
and copies tracks to a new folder. Windows registered and released a
temporary global shortcut. HTTPS loopback tests exercised pairing, origin
checks, desktop confirmation and revocation with a simulated transport.
Edge with simulated IPC covered desktop pairing, import, copy and shortcuts.
Two mobile viewports covered reload during pairing, playback and revocation.
Test an actual phone, KDE portal assignments, removable storage and accounts
separately.

File selection keeps repeated paths in order and expands folders in one
read transaction. Windows and Ubuntu tested a folder containing literal
`%` and `_`, nested tracks, an outside file and both sides of the 200-track
limit. Oversized selections offer a new pick without replacing the queue.
The file picker retains paths for Refresh without a second OS event.
WebKitGTK on a private Ubuntu display handled a repeated file and an
unavailable path, a second request with 201 entries and a three-track
folder in English and pt-BR. All three WAV hashes stayed unchanged.
Folder selection and Refresh appear only for unresolved paths.
An Ubuntu second launch timed out waiting for the first window and panicked.
After separating D-Bus replies from window work, two runs of four folder
opens returned in 103–150 ms per launch. A private D-Bus test held the
first callback open, filled the queue, rejected overflow and malformed
input, then verified ordered delivery and recovery. It passed three
times independently and again in the full Ubuntu suite.

The [50,000-entry import probe](PERFORMANCE.md#playlist-import-preview)
previewed repeated references in 826 ms on Ubuntu and 1.39 s on Windows.
Both refused oversized metadata without writing a playlist and checked smart export
order, validation of personal fields, CUE boundaries and skipped entries
in an Apple XML library. Run a copy to a removable drive on the target PC.

The [Flatpak preview](RELEASE_AND_SIGNING.md#flatpak-preview) compiled
offline with GNOME SDK 50. WSL used a separate export with the icon validator
mounted at its expected location. The 12 MB bundle installed into a temporary
profile with a byte-identical executable after the playlist, file selection
and D-Bus changes. On a private X11 display, the installed app in pt-BR
showed two copies of the selected track and one unavailable path, refused
201 entries and handled four consecutive folder launches in the same window.
The three WAV hashes were unchanged. This WSL session lacked the Flatpak
session helper and used a preselected test folder. Verify portal access on KDE.
An earlier WebKitGTK build
detected a seventh WAV while the sixth was playing. Enabling continuation
added the new track and playback advanced to it. MPRIS confirmed its title.
Pause held at 3.445 s across two polls and Play advanced to 5.237 s.
Earlier installs covered package-managed updates, persistent pt-BR and local
WebVTT. Ubuntu's native build showed offline lyrics in both languages.

The Windows x64 release build produced an unsigned local NSIS installer.
Its CRC passed. The extracted executable matched the build byte for byte
after Tauri set the bundle marker from `UNK` to `NSS`. Installation, shell
registration and signed upgrade remain separate checks.

204 frontend tests, TypeScript, ESLint, Prettier, the production web build,
rustfmt, Clippy, ten release tests and the version check passed. Windows
passed 192 Rust unit tests and Ubuntu under WSL passed 190. The Linux suite
and both Clippy configurations passed after updating zbus and zvariant
for 0.22.0. Both platforms
passed updater signature verification. Windows reproduced and fixed failures on long
paths for SQLite and atomic session writes, plus playlist imports where
the root differed in capitalization. The original sandbox paths now pass.
Linux Clippy also checked the Flatpak feature set. Production pnpm and
Cargo audits passed with 14 allowed Cargo warnings. AppStream and desktop
file validation passed on Ubuntu.
The web tests cover the English and pt-BR parameters sent to ten native
file and folder commands. The queue tests now supply a waveform response
even when a slow run crosses the 450 ms loading delay.

## Playback defaults

The waveform and 24 FPS visualizer default to on. Saved choices take priority.
Edge with synthetic levels verified motion and stable artwork on pause/resume
at 640 × 560, 1160 × 676 and 1440 × 900 in Nocturne and Paper. All 161 web
tests, TypeScript, ESLint, web build and the Rust waveform cache test passed.
Check live playback and first-track load on the Arch/KDE notebook next.

## Local evidence for 0.16.1

- Release validation for v0.16.1 and all ten release tests passed. Links to
  the removed Insights collections tab open Rankings.
- The web build, TypeScript, ESLint and 159 tests in 37 files passed, including
  direct language selection, installer-managed Open With and MusicBrainz draft
  filling. Edge at 640 × 560 in pt-BR exercised opt-in replacement, review,
  per-field undo and discard with synthetic matches. The native temporary
  library test verified rebuild, undo and unchanged WAV bytes.
  Before the version bump, three offline Rust enrichment tests, rustfmt, Clippy and the
  release configuration check passed. The Windows debug NSIS bundle compiled
  without signing. Verify Explorer registration, upgrade and removal on an
  installed build, plus live metadata searches.
- Headless Edge exercised 24 UI states per run with synthetic
  data in pt-BR (Nocturne 640 × 560 and 1280 × 800, Paper 820 × 560,
  mini 340 × 190). Verified dialog footers, playlist action bounds and
  Ctrl-click staying on the album. Check these flows in the installed builds.
- After the CI test failure on ef0d0fb (`NowPlaying.test.tsx` `Alt+ArrowDown`
  seek racing against passive `useEffect` registration), `NowPlaying` now binds
  its lyric navigation `keydown` listener and updates its state ref in
  `useLayoutEffect`. ESLint, `tsc -b`, all 148 frontend tests (37 files), and
  Prettier passed locally. Recheck on the Linux CI runner.
- After the CI lint failure on 3d7b027, the player and listening commands
  now end with their unchanged test modules. All 31 inline test modules in
  `src-tauri/src` passed the placement check. Windows Clippy 1.97 passed with
  `-D warnings -D clippy::items_after_test_module`. Recheck the corrected
  commit on the Linux stable runner (1.101 at the reported failure).
- Windows passed 131 Rust library tests and one updater signature test.
  The eight opt-in tests ran separately. Four exercised real audio output
  with synthetic recordings, including seven codecs, pause, gapless advance,
  overlap at 1.25× and a CUE offset. Four measured generated catalogs, scans,
  artwork and history. See [resource checks](PERFORMANCE.md#0160-resource-checks).
  Four focused Voxio checks covered processing, gain and decoder prefill.
- UTF-8 playlist import, export and reimport preserved repeated references,
  non-ASCII filenames and audio bytes across local and external destinations.
  CUE chapter positions survived import. An export that would lose them failed.
  Metadata overrides and artwork survived a fresh SQLite index.
- 148 frontend tests, TypeScript, production web build, ESLint, Prettier,
  rustfmt, all-target Clippy with warnings denied, ten release tests and the
  version check passed. Both dependency audits passed during the cycle with
  11 allowed Cargo warnings. All nine release note files validated.
- Headless Edge with generated data and reduced motion checked 14 routes
  each at 1366 × 768 (Nocturne) and 683 × 384 (Paper). Checked horizontal
  overflow in major containers, control names, expanded connection exclusions,
  queue Escape and switching from pt-BR to English. Screen reader and actual
  desktop zoom checks remain manual.

## Next priority — installed builds

1. Windows and Arch/KDE: use a disposable library, review metadata and a cover,
   undo, reindex and restart. Check native file pickers, drop, relink, multi-file
   CUE, queue recovery, a six-second skip versus counted history, smart filters,
   and playlist navigation. Exercise inaccessible drives, low space and interrupted
   writes. Check live MusicBrainz, cover and lyric selection, then work offline,
   adjust timing, restart and verify cancellation after rapid skips.
2. Pair a phone on the same LAN, confirm the code, pause, resume and revoke.
   Check that a revoked tab cannot control playback. Copy a playlist to
   removable storage and compare the exported files with the originals.
   With test credentials, identify a track through AcoustID. With test
   accounts, authorize Last.fm and ListenBrainz, play to threshold,
   retry after reconnect and verify exactly one entry. Check private listening,
   artist/folder exclusions, favorite mirroring, Discord presence, credential
   storage and disconnect. No live accounts were used here.
3. Check unplug and default-output recovery, suspend, mute, long playback,
   transition quality and resource use. Check media keys and artwork without
   focus, shortcut capture, timer, tray, login, notifications, Open With, second
   launch and Explorer/KDE controls. Repeat keyboard, screen reader, zoom,
   artwork scrolling and lyric controls on WebView2 and WebKitGTK. Check
   floating, mini and presentation windows across physical monitors and DPI.
4. Run the [Arch/KDE procedure](PERFORMANCE.md#archkde-validation) on the HDD
   notebook and the [packaged matrix](legacy/polish-p0-p8/P8_VERIFICATION.md#final-packaged-matrix).
   Validate XDG install/removal and a signed installed update from a previous
   version, including the executable path, icon, desktop entry, relaunch and
   user data. The Linux job and installed update were not run on this host.
