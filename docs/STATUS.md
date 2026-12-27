# Current status

[0.7.2](releases/0.7.2.md) passed local validation with the expected
`v0.7.2` tag and all 10 release tests. Tagging and publication are pending.

## Desktop integration

- Windows preview commands passed an isolated hidden-window Win32 test
  (previous, toggle, next, unrelated messages, teardown). Check visible
  Explorer buttons during playback and after restoring from the tray.
- Tray and login are opt-in. Verify launch, minimize, restore, quit and
  disconnected Bluetooth output with the packaged apps. XDG registration
  retargeting and stale Windows command detection passed isolated tests.
  Check the packaged AppImage on Arch/KDE with and without a tray host,
  login after removing the download, and lyric hover, focus and touch.
  This WSL installation lacks Cargo and WebKitGTK.

## Insights and library navigation

- Settings → Navigation can hide and reorder Playlists and Insights.
  Both start visible for existing workspaces. Hidden entries stay in the
  overflow menu. Listening history opens via the menu or Ctrl+H.
- Recently Played lists each track once after five seconds of listening or
  natural completion. History and rankings retain the counted-play rule.
  Tests cover SQLite migration from v4, rebuilding from older skips and
  keeping recent entries separate from counted plays.
- Visual rules and combined filters share the existing query engine. Tests
  cover a 10,001-track query, editable later pages, saved filter removal,
  Unicode artist matching, passive review rows, one multi-disc viewport,
  both history entry points and a new play inserted between pages.
- Next, play a long track for six seconds in a packaged build, then skip.
  Check Recently Played, unchanged history and rankings, and navigation
  preferences after restart and rescan. Check a saved rule after restart
  and review multi-disc albums on Arch/KDE.
- Frontend passed 123 tests, type checking, build, ESLint and Prettier.
  Rust passed 103 library tests and one signature test with a short
  Windows temp path. Clippy and rustfmt passed.
  Five opt-in benchmarks/audio tests were skipped.

## V1.1 performance

- Library scans skip unchanged metadata and redundant history projections.
  Watchers filter read traffic and batch stable changes. Global search reuses
  an index connection and ranked hits. The UI coalesces bounded reads.
- Artwork is deferred and large grids window their tiles. The visible timeline
  and active lyric subscribe separately to progress. Small session checkpoints
  avoid rewriting the entire queue on every save. Lyric consumers can share a
  lookup and abandon stale requests. Repeated cover art shares thumbnail
  encoding within an import batch. See [architecture](ARCHITECTURE.md).
- [Windows measurements and reproduction](PERFORMANCE.md) cover the v0.6.0
  comparison and the Linux procedure. Warm scans, history and search improved
  in synthetic runs. Fresh indexing, launch and active mini-player CPU need
  further profiling. No general startup or hardware budget is established.
- Album and track grids exclude recycled tiles and deferred covers from scroll
  anchoring. A Windows Edge scroll test with 61 synthetic albums in seven columns
  went from two unintended shifts to zero. Scrolling down and back also passed
  with 180 albums in five columns. Repeat in packaged WebView2 and WebKitGTK.
- On Windows the isolated release build displayed the same embedded cover for
  two different FLAC albums after scrolling away and back. Verified the album,
  Now Playing, transport and mini-player artwork, and paused restart at 12 s.
  Tests cover stale visibility callbacks and reading all four WebP sizes after
  reopening the database and scanning again.
- MVP and P0–P8 are historical baselines. Keep the
  [V1.2/V1.3 evidence](legacy/v1-2-v1-3/STATUS_2026-09-24.md) and the
  [interface copy rules](DESIGN_UX.md#interface-copy) in effect.

## Remaining checks and next priority

1. Finish V1.4 native Windows smoke: shortcut capture/dispatch, normal/mini
   restart bounds, multi-monitor/DPI recovery, timer expiry/cancel with audio,
   notifications while unfocused, and explicit Open With registration/removal.
   Repeat on packaged Arch/KDE; this host cannot prove Linux behavior.
2. Carry V1.2 checks forward: unfocused SMTC/MPRIS metadata/artwork and media
   keys without duplicate commands; output disconnect/default-output recovery,
   paused suspension restoration, restart mute, and queue actions with audio.
3. Carry V1.3 checks forward: live/offline provider selection, offset survival
   through restart/reindex, and next-track prefetch cancellation after rapid
   queue changes.
4. Complete the outstanding [packaged P8 matrix](legacy/polish-p0-p8/P8_VERIFICATION.md#final-packaged-matrix)
   and an installed older-to-new signed Arch update, preserving the stable
   AppImage path, executable permission, launcher/icon, relaunch, and user data.

The owner will test the packaged AppImage on the Arch/KDE HDD notebook later
using the [Linux procedure](PERFORMANCE.md#archkde-validation). WSL checks
covered filesystem events and the sampler only. For further profiling,
prioritize fresh-profile launch and foreground mini-player CPU. Check long
synchronized lyrics, offsets, resizing, keyboard navigation, WebKitGTK
scrollbars and reduced motion. Use the [release runbook](RELEASE_AND_SIGNING.md)
for packaging and installed updates.
