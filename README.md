<p align="center">
  <img src="assets/brand/basis-icon-signal.svg" width="128" height="128" alt="Basis icon">
</p>

<h1 align="center">Basis</h1>

<p align="center">
  A local-first, data-driven desktop music player for people who want their library to remain theirs.
</p>

<p align="center">
  <a href="https://github.com/JoaEinsson/Basis/actions/workflows/release.yml"><img alt="Release workflow" src="https://github.com/JoaEinsson/Basis/actions/workflows/release.yml/badge.svg"></a>
  <a href="https://github.com/JoaEinsson/Basis/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/JoaEinsson/Basis?display_name=tag&sort=semver"></a>
  <a href="LICENSE"><img alt="Apache-2.0 license" src="https://img.shields.io/badge/license-Apache--2.0-blue.svg"></a>
</p>

Basis turns an existing music folder into a searchable, customizable library
without rearranging the audio files. Metadata drives albums, artists, genres,
folders, saved views, playlists, search, and playback; a rebuildable SQLite
index keeps those operations fast while user-authored state remains portable.

> [!IMPORTANT]
> Basis is early `0.x` software. Back up any library you care about before
> evaluating new software. Basis does not move, rename, edit, or delete audio
> files, but it does create a hidden `.musiclib/` directory inside the folder
> selected as the library.

## Highlights

- **Your folder is the library.** Basis indexes music in place instead of
  importing it into a proprietary directory.
- **Metadata-first browsing.** Explore albums, artists, tracks, folders, and
  genres without assuming that the folder layout defines the collection.
- **One flexible View Engine.** Combine free text, structured filters, sorting,
  grouping, columns, density, and Grid/List/Table representations, then save the
  result as a custom view.
- **Playback.** Select an output, set ReplayGain, adjust a ten-band EQ and
  choose gapless playback or crossfade. Speed changes also change pitch.
  Save up to three local queue sessions and restore them paused.
- **Desktop tools.** Mini-player, sleep timer, media keys, optional notifications,
  custom shortcuts, tray controls and Open With registration.
- **Organization.** Rate and label tracks, compare duplicates and review listening
  reports. Import UTF-8 M3U/M3U8 or CUE files for tracks in your library.
  Export playlists as M3U8. CUE chapters play through the rest of the recording.
- **Metadata.** Edit tracks or albums, apply batch changes and undo edits.
  Review MusicBrainz and Cover Art Archive suggestions before applying them.
  Edits and artwork live in the portable library alongside your originals.
- **Lyrics.** Choose sources, search local text, import and export LRC,
  adjust line and word timing, edit translations or open floating lyrics.
- **Data-driven themes.** Paper, Nocturne, and artwork-adaptive Chromatic share
  the same versioned token system. Custom themes can be edited, imported,
  exported, and carried with the library.
- **Portable history.** Favorites and listening history are append-only,
  per-device events that can rebuild the local projection.
- **Live library updates.** A recursive watcher incrementally reflects added,
  changed, or removed music and externally synchronized portable data.
- **Languages.** Follow your system or choose English or Brazilian Portuguese
  in Settings → Appearance.
- **Optional connections.** Share plays with Last.fm or ListenBrainz and
  show your current track on Discord. Browsing and playback work offline.

[Home](assets/screenshots/home.png) · [Now Playing](assets/screenshots/now-playing.png) · [Audio settings](assets/screenshots/audio.png)
— Brazilian Portuguese previews with a synthetic library.

## Supported platforms and audio

| Platform | Distribution |
|---|---|
| Windows 10/11 x86-64 | NSIS installer |
| Linux x86-64 | AppImage |

The tested codec targets are MP3, FLAC, AAC/M4A, ALAC/M4A, Ogg Vorbis, WAV,
and Opus. In Settings → Audio, follow the system default or choose a specific
output device.

## Install

Download the newest build from [GitHub Releases](https://github.com/JoaEinsson/Basis/releases/latest).

### Windows

Download and run the x86-64 NSIS installer. Update artifacts are signed for the
Basis updater, but the initial releases do **not** have a paid Authenticode
publisher certificate. Windows SmartScreen may therefore show an
unknown-publisher warning. Verify that the installer came from this repository's
release page before continuing.

### Linux

Download the x86-64 AppImage, mark it executable, and run it:

```bash
chmod +x ./Basis.AppImage
./Basis.AppImage
```

The AppImage targets ordinary x86-64 processors; `x86_64`/`amd64` names describe
the instruction-set architecture and work on supported 64-bit Intel and AMD
CPUs. Optional per-user desktop integration is available in Settings; launching
the AppImage does not install a menu entry automatically. Integration uses
`~/.local/bin/Basis.AppImage` so updates keep the same launcher target.

The Windows installer adds Basis to **Open with** and removes the entry on
uninstall. On Linux, registration is optional in Settings. Your default
player stays unchanged. Opened audio files are reviewed against the active
indexed library before playback; files elsewhere do not switch the library.

## First run

1. Select **Add folder** and choose the directory that contains your music.
2. Let the initial scan build the local index and bounded artwork cache. A large
   collection can take a while on its first pass.
3. Browse while scanning completes. Later starts reuse the index, and the
   watcher processes ordinary changes incrementally.

Selecting a new root, moving a library to a new absolute path, or deleting the
local application database requires a full rebuild. This is intentional: the
SQLite database is disposable and can be recreated from the audio files and
portable `.musiclib/` state.

## Portable library model

Basis separates durable library state from device-local acceleration:

| Location | Contents |
|---|---|
| Music folder | Existing audio files, unchanged by Basis |
| `<library>/.musiclib/` | Manifest, workspace, views, playlists, themes, lyrics, overrides, and per-device event logs |
| OS application data | Rebuildable SQLite index, local settings, and paused queue/session state |
| OS cache | Generated artwork thumbnails and other disposable cache data |

All portable references use normalized paths relative to the chosen library
root. Copying or synchronizing the complete library — including `.musiclib/` —
therefore preserves authored state without storing the previous machine's
absolute path. Basis consumes the resulting filesystem state but deliberately
does not implement sync-tool-specific conflict resolution.

## Search and keyboard

Structured predicates can be mixed with free text, for example:

```text
artist:"Massive Attack" year:>=1998 favorite:true
```

| Shortcut | Action |
|---|---|
| `Ctrl/Cmd + F` or `/` | Open the full library search view |
| `Ctrl/Cmd + K` | Open the command palette |
| `Space` | Play or pause when focus is outside an editable control |
| Media play/next/previous keys | Control playback |
| `Ctrl + Shift + M` | Toggle mini-player |
| `Ctrl + O` | Open audio files |
| `Ctrl + H` | Open listening history |
| `Ctrl + M` | Mute or unmute |
| `Esc` | Close the active menu, palette, or transient interaction |

In-app playback and desktop shortcuts can be changed in Settings.

## Privacy and security

- No analytics, telemetry, account, or cloud library is required.
- Audio, metadata, artwork, themes, playlists, and lyrics are treated as
  untrusted input and pass through bounded Rust-side parsing and validation.
- The webview has a restrictive content security policy and a minimal Tauri
  capability set.
- LRCLIB uses track information to find lyrics. Disable online lyrics in
  Settings → Lyrics. Prefetch for the next queued track is optional.
- MusicBrainz receives search terms when you look up metadata. Artwork
  requests use the selected release ID. Local editing works offline.
- In Settings → Connections, use a personal Last.fm application key and
  secret, a ListenBrainz user token or a Discord application ID. Account
  secrets stay in the device credential store. Connected services may receive
  track details and timestamps. Private listening stops new submissions and
  pauses retries. It does not erase earlier activity or local history.
  See [account setup and exclusions](docs/ARCHITECTURE.md#device-connections-013).
- Update checks use the signed stable channel on this repository. Signature
  verification is never bypassed after a network failure.

## Development

### Prerequisites

- [Node.js 22](https://nodejs.org/) and Corepack
- pnpm `11.17.0` (locked in `package.json`)
- the stable Rust toolchain
- the [Tauri 2 system prerequisites](https://v2.tauri.app/start/prerequisites/)

The Ubuntu 22.04 release job additionally installs
`libwebkit2gtk-4.1-dev`, `libappindicator3-dev`, `librsvg2-dev`, `patchelf`, and
`libasound2-dev`, and `libdbus-1-dev`. Use the equivalent packages for your distribution.

### Run locally

```bash
corepack enable
pnpm install --frozen-lockfile
pnpm tauri dev
```

### Quality checks

```bash
pnpm format:check
pnpm lint
pnpm typecheck
pnpm test
pnpm build

cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --all-features

pnpm audit --prod
cargo audit --file src-tauri/Cargo.lock
```

`cargo audit` requires the separately installed
[`cargo-audit`](https://crates.io/crates/cargo-audit) command.

### Package

Build on the target operating system:

```bash
# Windows
pnpm tauri:build:windows

# Linux
pnpm tauri:build:linux
```

Production releases are created only from matching `v<semver>` tags. The
workflow builds Windows and Linux artifacts, signs updater payloads, validates
the combined metadata, and keeps incomplete releases as drafts. Maintainer key
setup and the complete process are documented in
[`docs/RELEASE_AND_SIGNING.md`](docs/RELEASE_AND_SIGNING.md).

## Repository map

```text
src/                 React interface, application state, and typed Tauri clients
src-tauri/src/       Rust library, index, player, lyrics, themes, and updater policy
assets/brand/        Source artwork for the Basis identity
fixtures/            Generated audio and signed-updater regression fixtures
schemas/             Portable JSON schemas
scripts/             Release, manifest, signing, and AppImage validation tools
docs/                Product decisions, architecture, UX, acceptance, and evidence
```

The main engineering references are:

- [`docs/PRODUCT_CONTRACT.md`](docs/PRODUCT_CONTRACT.md) — current product
  invariants and detailed-contract reference routing;
- [`docs/ROADMAP.md`](docs/ROADMAP.md) — next development cycles and exit gates;
- [`docs/STATUS.md`](docs/STATUS.md) — current baseline and outstanding checks;
- [`docs/DESIGN_UX.md`](docs/DESIGN_UX.md) — navigation, composition, and
  responsive interaction contract;
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — system boundaries and data
  ownership;
- [`docs/RELEASE_AND_SIGNING.md`](docs/RELEASE_AND_SIGNING.md) — release operations;
- [`docs/legacy/README.md`](docs/legacy/README.md) — archived MVP specification,
  decisions, P0–P8 plans, and verification evidence (consult as needed).

## Project status and scope

The current source targets 0.16.1. See the [roadmap](docs/ROADMAP.md),
[verification status](docs/STATUS.md) and [release notes](docs/releases/0.16.1.md).
The [latest published build](https://github.com/JoaEinsson/Basis/releases/latest)
may differ from the source tree.

## Contributing

Issues and focused pull requests are welcome. Before changing behavior, read
the specification, relevant locked decisions, and architecture/UX contracts.
Keep portable data backward-compatible, do not commit private signing material,
and include tests for behavior changes. Run the quality checks above before
opening a pull request.

Unless explicitly stated otherwise, contributions intentionally submitted for
inclusion in Basis are accepted under the same Apache-2.0 terms.

## License

Copyright 2026 JoaEinsson.

Licensed under the [Apache License, Version 2.0](LICENSE).
