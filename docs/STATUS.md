# Current status

Updated 2026-12-26. The `v0.6.0` run at `893ee62` stopped at Cargo audit.
The Rust dependency fixes still need a tagged release run.

## Baseline and current scope

- MVP M0–M8 and P0–P8 are historical baselines, not reopened milestones.
- V1.2 player/system controls and V1.3 lyric selection, timing offsets, and
  bounded optional prefetch are implemented. Their earlier automated evidence
  is [archived](legacy/v1-2-v1-3/STATUS_2026-09-24.md); publication does not
  substitute for the outstanding packaged checks below.
- V1.1 is partially resolved by the owner's report of acceptable startup on
  the HDD notebook after repeated startup fetching was removed. No measured
  performance budget or general optimization program is claimed.
- Current work covers visual refinement across the library, player and Settings.

## Interface refresh

- Settings shows one section at a time and retains drafts. View options,
  track lists, queue and player controls use fewer persistent actions and
  separators. Home previews six recent albums and up to five tracks in
  each of Recently Played and Favorites.
- Lyrics follow the active line on load, resize and timing changes. Search
  has a separate dialog. Side controls respond to hover, focus and touch.
- Frontend passed 95 tests in 26 suites, ESLint and production build.
  The existing Vite chunk warning remains. Rust passed Clippy, 80 library
  tests and the signature integration test. Two device tests were ignored.
  Retried outside the sandbox after temporary SQLite open failures.
- Browser fixture checks covered Paper and Nocturne, Settings, View options,
  album navigation, queue, and lyric offset and visibility at 640 × 560.
  Native playback, WebKitGTK scrollbars and real-library visual checks remain.

## V1.4 implementation

- Same-window mini-player retains the full canvas and uses the existing player;
  separate window bounds and optional always-on-top are machine-local.
- Rust sleep timer pauses playback, supports cancellation, and cancels on exit.
- Configurable in-app shortcuts reject conflicts; native media keys remain
  separate. Listening history and current-track album/artist/folder actions
  reuse existing queries and navigation.
- Local preferences control paused resume position and optional background
  track notifications, disabled by default.
- Explicit per-user Open With registration is reversible and does not change
  the default player. Audio-open requests are reviewed against the active
  indexed library before changing the queue.
- Copy review removed explanatory settings subtext, readiness/success copy,
  implementation details, and redundant navigation/dialog instructions.
  Labels, actionable failures, relevant values, and destructive consequences
  remain. The rule is explicit in [DESIGN_UX](DESIGN_UX.md#interface-copy).

## V1.4 baseline verification

On 2026-10-15:

- Frontend: 26 suites / 92 tests passed; TypeScript project build, ESLint,
  production build, release configuration, and 10 updater/release-note tests passed.
  Regression assertions cover concise settings labels without explanatory subtext.
- The production bundle still emits Vite's >500 kB chunk warning; it is not
  suppressed and does not fail the build.
- RustSec audit passed with eight previously allowed upstream warnings.
  Production npm audit reported no known vulnerabilities.
  Targeted lockfile updates use rustls `0.23.46` and quinn-proto `0.11.18`;
  no advisory was ignored to pass validation.
- With the final lockfile, Rust all-targets passed 79 library tests with two
  hardware tests ignored, plus the updater-signature integration test. Clippy
  passed with warnings denied. Prettier, Rust formatting, and `git diff --check`
  passed.
- Isolated Windows dev smoke opened the native mini-player and verified pin
  preference persistence without selecting or altering a music library.
  Custom shortcut injection, restart bounds, and real-audio behavior are not
  yet a completed native matrix.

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

Next verify the refreshed interface in Windows and Arch/KDE with real artwork,
long synchronized lyrics, offsets, resizing, keyboard navigation and reduced
motion alongside the native checks above. See the
[release runbook](RELEASE_AND_SIGNING.md) for packaged validation.

## Release preparation

The Node, Cargo, Cargo.lock and Tauri versions match `0.6.0`.
The [release notes](releases/0.6.0.md) feed GitHub Releases and the updater.
React Router and react-router-dom now resolve to `7.18.5`. The frozen install,
`pnpm audit --prod`, tag validation, 10 release tests, lint, frontend build
and 95 frontend tests passed locally.

Updated bundled SQLite and affected Rust dependencies. The updater keeps
Rustls and signature verification for direct NSIS and AppImage binaries.
Unused archive extraction is disabled. Cargo audit passed with 13 warnings
and zero vulnerabilities. Rustfmt, Clippy, 80 library tests, the signature
integration test, tag validation and 10 release tests passed locally.
Two hardware tests remain ignored. Next verify packaging, signing and
installed updates on both platforms with the corrected lockfile.
