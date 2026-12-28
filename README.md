<h1 align="center">
  <img src="assets/brand/basis-icon-signal.svg" width="56" height="56" alt=""><br>
  Basis
</h1>

<p align="center">
  A local music player for Windows and Linux.
</p>

<p align="center">
  <a href="https://github.com/JoaEinsson/Basis/releases/latest"><strong>Download</strong></a> &nbsp;·&nbsp;
  <a href="#installation">Install</a> &nbsp;·&nbsp;
  <a href="#build-from-source">Build</a> &nbsp;·&nbsp;
  <a href="https://github.com/JoaEinsson/Basis/issues">Issues</a>
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/now-playing-paper.png">
  <img src="assets/screenshots/now-playing.png" alt="Now Playing with synchronized lyrics beside Glass Signals, a live visualizer below the album and a waveform showing playback progress." width="100%">
</picture>

Pick a folder and start listening while Basis indexes your collection. Fix an
artist’s name, replace a cover or adjust a lyric by half a second. Basis saves
your edits, playlists and listening history in the same folder and leaves the
audio files untouched.

Playback and browsing work offline. No account is required. The interface is
available in English and Brazilian Portuguese.

## Installation

Download the [latest release](https://github.com/JoaEinsson/Basis/releases/latest)
for your system. Both builds target x86-64.

**Windows 10 and 11** · Run the file ending in `-setup.exe`. The installer adds
Basis to **Open with** and leaves your default player unchanged. Windows may
show an unknown publisher warning because the installer lacks an Authenticode
signature. Check that the download came from this repository.

**Linux** · Download [Basis.AppImage](https://github.com/JoaEinsson/Basis/releases/latest/download/Basis.AppImage)
and run these commands in the download directory.

```sh
chmod +x Basis.AppImage
./Basis.AppImage
```

For an application menu entry, open **Settings → Desktop → Linux desktop integration**
and choose **Install**. The launcher uses `~/.local/bin/Basis.AppImage`.

On first launch, choose **Add folder** and select the parent folder of your
collection. Basis watches it for changes, so new albums appear without a restart.
You can switch languages in **Settings → Appearance**.
**Open with** and `Ctrl+O` work with files indexed in the active library.

**Audio formats** · MP3, FLAC, AAC, ALAC, Ogg Vorbis, Opus and WAV, including
AAC and ALAC in M4A files.

## Browsing your collection

<picture>
  <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/home-paper.png">
  <img src="assets/screenshots/home.png" alt="Home showing six recently added albums and the recently played list, with Signal Bloom playing." width="100%">
</picture>

Press `/` to search. Combine a name with filters to narrow the results.

| Find | Search |
| --- | --- |
| Favorites released since 2020 | `favorite:true year:>=2020` |
| Tracks by a particular artist | `artist:"Mira Vale"` |
| FLAC tracks you haven't played yet | `codec:FLAC playCount:0` |

In **Tracks**, choose the columns, filters and sort order you want, then use
**Save as View** to return to that layout. Smart playlists update as new tracks
match their rules. You can also import M3U, M3U8 and CUE files or export a
playlist as M3U8.

To correct a whole album, select the tracks with `Ctrl` or `Shift` and choose
**Edit details**. MusicBrainz suggestions fill blanks by default. Turn on
**Replace existing values** to include corrections to existing details, then
review the differences before saving.

## Listening

- **Albums and mixes.** Set crossfade to zero for gapless playback, or overlap
  tracks by up to ten seconds. ReplayGain can use track or album gain.
- **Now Playing.** Seek along the waveform or hover to preview a lyric.
  Open **Now Playing options → View** to switch to a plain progress bar
  or turn off the visualizer below the album.
- **Lyrics.** Follow the current line, open floating lyrics or edit the timing
  of individual words. Import and export LRC files, add a translation or
  bookmark a line.
- **Queue.** Save up to three sessions, undo a removal or stop after the current
  track. Basis restores your session paused.
- **Themes.** Choose Nocturne, Paper or Chromatic, which picks its accent from
  the cover. You can edit a copy of a theme and share it as JSON.

<details>
<summary>Audio settings and ten-band equalizer</summary>

Choose an output device and compare presets with **Bypass audio processing**.
Changing playback speed also changes pitch. A CUE chapter starts at its
timestamp and plays through the rest of the recording.

![Audio settings in Paper with album ReplayGain, gapless playback and the Rock equalizer preset](assets/screenshots/audio.png)

</details>

<details>
<summary>Keyboard shortcuts</summary>

| Action | Default shortcut |
| --- | --- |
| Search the library | `/` or `Ctrl+F` |
| Open the command palette | `Ctrl+K` |
| Play or pause | `Space` |
| Previous or next track | `Ctrl+←` / `Ctrl+→` |
| Seek ten seconds | `Ctrl+Shift+←` / `Ctrl+Shift+→` |
| Mute or unmute | `Ctrl+M` |
| Toggle the mini-player | `Ctrl+Shift+M` |
| Listening history | `Ctrl+H` |
| Settings | `Ctrl+,` |

Customize playback shortcuts in **Settings → Desktop**. Media keys work
while another app has focus.

</details>

## Moving or backing up a library

**Copy the entire music folder, including the hidden `.musiclib/` directory.**
Keep the files in the same relative locations. Choose the copied folder in
Basis on the other computer and let it rebuild the index.

| What travels with the folder | What stays on this computer |
| --- | --- |
| Audio files, covers, metadata edits, lyrics, playlists, saved views, themes, favorites and listening history | Search index, thumbnail cache, queue sessions, device preferences and connected accounts |

Basis leaves the audio files in place. It can save synchronized lyrics as
`.lrc` files beside them. If that location is unavailable, it uses
`.musiclib/lyrics/`. If you sync the folder yourself, include hidden files
and check for conflicts before editing on another device.

## Network and privacy

Basis collects no telemetry. You can use the library offline and choose which
services to connect.

| Feature | What gets sent |
| --- | --- |
| Lyrics | LRCLIB receives track details and duration when local sources have no match. Disable **Online lookup with LRCLIB** in **Settings → Lyrics**. |
| Metadata and covers | MusicBrainz receives your search terms when you request a lookup. Cover Art Archive receives the release ID when you request artwork. |
| Listening activity | After you connect a service, Last.fm and ListenBrainz can receive plays and timestamps. Discord can show the current track. **Private listening** pauses sharing and retries. |
| Updates | Basis checks GitHub Releases for new versions and verifies the update signature before installation. |

[Connection setup and credential storage](docs/ARCHITECTURE.md#device-connections-013) · [Update and signing details](docs/RELEASE_AND_SIGNING.md)

## Build from source

Install [Node.js 22](https://nodejs.org/), pnpm 11.17.0, stable Rust and the
[Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform.
On Linux, include the ALSA and D-Bus development packages. The
[CI workflow](.github/workflows/quality.yml) lists the Ubuntu dependencies.

```sh
git clone https://github.com/JoaEinsson/Basis.git
cd Basis
pnpm install --frozen-lockfile
pnpm tauri dev
```

<details>
<summary>Run checks and build installers</summary>

```sh
pnpm format:check
pnpm lint
pnpm typecheck
pnpm test
pnpm build
pnpm release:validate
pnpm release:test

cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked --all-targets
```

For dependency checks, run `pnpm audit --prod` and
`cargo audit --file src-tauri/Cargo.lock` with
[cargo-audit](https://crates.io/crates/cargo-audit) installed.

Run `pnpm tauri:build:windows` on Windows or `pnpm tauri:build:linux` on Linux.
See the [release guide](docs/RELEASE_AND_SIGNING.md) for signing and publishing.

</details>

## Contributing

[Report a bug](https://github.com/JoaEinsson/Basis/issues/new) with your Basis
version, operating system and steps to reproduce it. Remove private paths and
credentials from logs and screenshots.

For pull requests, keep changes focused, preserve compatibility with existing
libraries and include tests for behavior changes. Contributions are accepted
under the [Apache License 2.0](LICENSE) unless explicitly stated otherwise.

[Roadmap](docs/ROADMAP.md) · [Project status](docs/STATUS.md) · [Product decisions](docs/PRODUCT_CONTRACT.md) · [Architecture](docs/ARCHITECTURE.md) · [Interface guidelines](docs/DESIGN_UX.md)

Copyright 2026 JoaEinsson · [Apache-2.0](LICENSE)
