# Current status

The source covers [0.8.1 through 0.16.1](ROADMAP.md#release-sequence).
Packaging, publishing and tagging are separate. See the
[earlier implementation evidence](legacy/history/STATUS_through_0.15.md),
[architecture](ARCHITECTURE.md) and [release runbook](RELEASE_AND_SIGNING.md).

## Working tree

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
2. With test accounts, authorize Last.fm and ListenBrainz, play to threshold,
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
