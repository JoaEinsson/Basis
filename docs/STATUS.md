# Current status

Updated: 2026-10-15. Published baseline: `v0.4.0`. The prepared V1.4 source
candidate is `0.5.0` (new desktop features, not a fixes-only patch).
No commit, tag, push, or release was performed by the agent.

## Baseline and current scope

- MVP M0–M8 and P0–P8 are historical baselines, not reopened milestones.
- V1.2 player/system controls and V1.3 lyric selection, timing offsets, and
  bounded optional prefetch are implemented. Their earlier automated evidence
  is [archived](legacy/v1-2-v1-3/STATUS_2026-09-24.md); publication does not
  substitute for the outstanding packaged checks below.
- V1.1 is partially resolved by the owner's report of acceptable startup on
  the HDD notebook after repeated startup fetching was removed. No measured
  performance budget or general optimization program is claimed.
- Authorized work is V1.4 desktop use and integration.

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

## Verification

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

Next priority is native V1.4 verification, not V1.5 audio features or a release
claim based on mocks. Use the [release runbook](RELEASE_AND_SIGNING.md) for
packaged validation; retain unresolved checks until evidence exists.

## Release preparation

The Node, Cargo, lockfile, and Tauri versions are aligned to `0.5.0`.
[Versioned notes](releases/0.5.0.md) explicitly retain outstanding native checks;
the final workflow applies them to the GitHub release and updater manifest.
Release validation now requires those notes and the matching Basis lockfile
version. CI Rust tests and Clippy use `--locked`. Existing cross-platform
signing, stable AppImage naming, and final signature verification are unchanged.
All listed automated checks were repeated with version `0.5.0`, including
positive/negative tag validation and frozen Cargo metadata. Rust tests requiring
atomic replacement of temporary files passed outside the Windows sandbox after
its temporary-directory permissions denied those operations; no data or safety
check was disabled. The new tag push remains the owner's release action.
