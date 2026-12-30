# Basis performance checks

## Windows results

Compared v0.6.0 (`dd940ee`) and the working tree on an i7-8700K with
12 logical processors, 16 GiB RAM and a Kingston SA400 SATA SSD. These are
local samples. No timing threshold is enforced in CI.

### Index, history and search

Run the three ignored Rust measurements in the debug test profile with no
other builds running. For the baseline, copy the scan and history `measure_` test
functions into the corresponding test modules in a separate v0.6.0 checkout.
They generate synthetic inputs under temporary directories. In the older
checkout, use `let db = IndexDatabase::open_for_library(path, id).unwrap();`
then `db.track_count().unwrap()` in the timed open loop, using the fixture
index path. The current API returns the count with the database.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib measure_ -- --ignored --nocapture --test-threads=1
```

| Work measured | v0.6.0 | Working tree | Final rerun |
| --- | ---: | ---: | ---: |
| First scan of 500 tagged WAVs | 631 ms | 646 ms | 623 ms |
| Mean of two unchanged scans | 100.5 ms | 56.0 ms | 55.6 ms |
| Progress callbacks per unchanged scan | 502 | 2 | 2 |
| History rebuild, 1,000 tracks and events | 2,264 ms | 59 ms | 57 ms |
| Ten global index searches for `song` | 3,344 ms | 166 ms | 156 ms |

History and search are medians of three passes. Each search requests up to
40 results per section. They exercise SQLite without the WebView cache or
the extra filesystem lookup of named views and playlists. The fixture omits
large artwork. First index time was essentially unchanged.

A separate paired test of ten warm database opens and counts on this
1,000-track fixture took 95.5 ms before consolidating connections and
25.8 ms afterwards (median of three), then 25.1 ms on the final rerun.
This excludes WebView startup.

The separate `measure_album_artwork` benchmark tested eight consecutive
file identities with one synthetic 640 × 640 PNG and a fresh cache. The
pre-reuse implementation took 12.30 s and batch reuse took 1.60 s in the
debug test profile (1.64 s on the final rerun). To reproduce the control, instantiate a new
`ArtworkBatch` inside the loop. Both runs wrote 40 per-source cache files.
This measures artwork processing alone. The first desktop timing samples
precede the connection and artwork changes and did not use embedded covers.

### Desktop

Windows release executables used the embedded frontend, separate application
identifiers and disposable profiles. The 1200 × 800 WebView2 window opened
Albums with 150 synthetic albums, local timed text and no embedded covers.
The main JS chunk decreased from 516.24 to 467.14 kB (156.06 to 144.37 kB
gzip). Settings, Playlists and Now Playing load separately.

Elapsed time starts at launch and includes automation and accessibility
polling. The shell marker is the playback slider and the library marker is
the first album. First launch used fresh app profiles with no OS cache flush.
Three subsequent alternating pairs used populated profiles, paused on the
same track at different positions. Values are milliseconds.

| Marker | v0.6.0 | Working tree |
| --- | ---: | ---: |
| First window / shell / library | 3236 / 4571 / 4909 | 2386 / 7742 / 7742 |
| Warm shell | 1029, 1059, 1069 | 1105, 864, 843 |
| Warm library | 1029, 1059, 1069 | 1105, 864, 1052 |

Warm library medians were similar. The single fresh run was slower and
needs investigation before making a startup claim. A visible slider alone
does not prove input latency.

For each process-tree sample, take the difference in summed Windows
`Win32_Process` kernel and user times, read and write transfer counters
for Basis and its WebView2 descendants. CPU is a percentage of **one** core.
Memory is summed private MiB at the end. Transfers are KiB including IPC,
so they cannot establish physical disk traffic. Each cell shows old → new.

| State | Seconds | CPU % | Private MiB | Read KiB | Write KiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Albums playing | 6 | 7.03 → 6.25 | 246 → 216 | 1495 → 1549 | 926 → 990 |
| Mini paused | 6 | 4.28 → 1.25 | 196 → 186 | 156 → 100 | 148 → 54 |
| Mini playing | 6 | 9.57 → 12.80 | 214 → 199 | 672 → 706 | 146 → 130 |
| Mini playing | 15 | 7.27 → 8.01 | 176 → 230 | 1629 → 1683 | 296 → 369 |
| Minimized playing, pass 1 | 15 | 11.48 → 7.59 | 280 → 248 | 5402 → 12891 | 3758 → 8368 |
| Minimized playing, pass 2 | 15 | 10.37 → 6.78 | 271 → 221 | 4546 → 3497 | 2334 → 2232 |

Each sample covered seven processes. The first minimized run started after
opening page two. The old grid returned to 100 items during playback. Pass
two used the first page. Playback positions, history updates and process
warmup varied. The active mini-player CPU increase merits a longer trace.
No overall reduction in I/O or gaming impact has been established.

The release smoke verified 25 mounted album links on entry instead of 100,
30 near the end, and the last album still visible after opening album 150
and going Back. Playback advanced while minimized, and the paused position
survived restart. Local lyrics followed the seek and restored position.
The paused mini-player left the saved session unchanged during sampling.

### Final Windows check

Two silent FLACs with the same embedded Basis icon were added to the
isolated test library. Both covers displayed on entry and after scrolling
to the bottom of page one and back. The second cover also displayed in
album detail, Now Playing, the transport and mini-player. On restart the
track was paused at 12 seconds with its cover still visible.

With Albums underneath the mini-player, both builds played the same
three-minute silent WAV. Process IDs stayed stable during each 30.7 s
interval. Private memory was sampled every five seconds. The mini-player
was obscured for part of both runs. CPU uses the same single-core scale
as above. This single pair cannot settle the foreground CPU difference.

| Metric | v0.6.0 | Final build |
| --- | ---: | ---: |
| CPU, all seven processes | 6.36% | 6.21% |
| CPU, native process | 3.41% | 3.21% |
| Sampled peak private MiB | 286 | 222 |
| Final private MiB | 232 | 211 |
| Read / write KiB including IPC | 3210 / 543 | 3249 / 619 |

## Arch/KDE validation

Use the i3-6006U notebook with 4 GB RAM and HDD. Compare the current and
candidate AppImages on the same library and output device. Record build,
session type, number of files, storage and whether indexing was complete.
Keep the normal profile intact. For first indexing use a separate test
library and disposable profile. Do not clear system caches.

1. Time fresh startup and three warm launches until the first usable control
   and first usable library result. Note delay separately from background scan.
2. With one Basis instance, run the following command from the checkout as
   the same user for idle, playing, mini, minimized and active scrolling.
   Repeat with another foreground app running. Keep the track and volume
   constant. Note any stutter, delayed input, gaps or lost position.

   ```sh
   python3 scripts/measure-linux.py "$(pgrep -n -x basis)" --seconds 30
   ```

3. Compare peak proportional memory, CPU and storage counters **within Linux**.
   The local script samples the process tree once per second. Short-lived
   processes can be missed. Check process count and missed samples before
   interpreting results. Restricted access to WebKit children may undercount.
4. Check Home, search, artwork scrolling, Back across pages, resize, keyboard
   traversal, lyrics offset, hide/show, reduced motion and restart. Add a
   synthetic file to a disposable library and check that indexing settles.
   Repeat reads should not cause a scan loop. Check missing-folder recovery.

WSL Ubuntu verified the sampler with a parent and child and produced 300
inotify events for 100 reads. The read filter retained none and write and
rename events remained observable. This does not exercise a packaged WebKitGTK
session, the notebook HDD, or the KDE audio stack.

## 0.9.0 synthetic catalog

Run `cargo test --manifest-path src-tauri/Cargo.toml --lib measure_large_catalogs -- --ignored --nocapture --test-threads=1`.
One local Windows debug run, generated metadata only. Milliseconds, with
warm reopen including schema checks and the row count. These are single
samples of the index, excluding audio decoding and WebView startup.

| Tracks | Album projection | Global search | Warm reopen |
| ---: | ---: | ---: | ---: |
| 1,000 | 43.6 | 7.9 | 2.5 |
| 10,000 | 402.9 | 40.7 | 2.6 |
| 50,000 | 2056.8 | 181.7 | 3.4 |
| 100,000 | 3954.1 | 345.8 | 4.4 |

## 0.16.0 resource checks

Run `cargo test --manifest-path src-tauri/Cargo.toml --lib measure_ -- --ignored --nocapture --test-threads=1`.
A Windows debug run included catalog growth, repeated artwork, generated WAV
scans and history projection. The four tests took 121.29 s together. The test
process used 74.1 CPU seconds and peaked at 88.4 MiB working set. These figures
exclude the desktop shell, WebView and playback. Builds were running on the
same machine. Repeat on the target machine before comparing releases.

| Tracks | Album projection (ms) | Global search (ms) | Warm reopen (ms) |
| ---: | ---: | ---: | ---: |
| 1,000 | 82.4 | 9.3 | 3.1 |
| 10,000 | 419.8 | 43.4 | 2.8 |
| 50,000 | 2298.2 | 197.4 | 3.4 |
| 100,000 | 4608.2 | 388.7 | 4.5 |

Indexing 500 WAV files took 702 ms initially and 76 and 79 ms on unchanged
runs. The large catalog uses generated rows, so its projection time excludes
file decoding. Projection and search were slower in this sample than in the
0.9.0 sample. Repeat under controlled load before attributing the difference
to a particular change.

## Missing playlist entries

`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib measure_missing_playlist -- --ignored --nocapture`
creates a temporary catalog of 10,000 tracks and resolves a static playlist
of 1,000 missing paths. Each has exactly one indexed match. The probe verifies
all suggestions on every pass. Timings include path resolution and assertions.
They exclude fixture creation, reading the portable JSON, IPC and rendering.

| Debug test build | Pass 1 (ms) | Pass 2 (ms) | Pass 3 (ms) |
| --- | ---: | ---: | ---: |
| Windows, new connection per missing entry | 9,493 | 9,002 | 9,363 |
| Windows, shared snapshot and title/duration index | 128 | 127 | 125 |
| Ubuntu on WSL, shared snapshot and title/duration index | 121 | 130 | 203 |

The Windows baseline checked the full candidate rows. The revised probe
checks the suggested paths in the resolved playlist, including the cloned
playlist items. The index is built once on opening an existing catalog.
The HDD and its first-open cost still need a separate check.

## Playlist import preview

`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib measure_import_preview -- --ignored --nocapture`
uses a temporary M3U8 with 50,000 references to one WAV. In a debug build on
Ubuntu under WSL, the first preview resolved all entries in 826 ms with an
8 KiB label that the playlist does not need. Adding an 8 KiB title made the
expanded preview exceed its budget. Basis rejected it in 2.70 s. On Windows
the same debug probe took 1.39 s and 3.75 s respectively while the desktop
packages were compiling. Neither preview created a playlist or changed
the WAV. These timings cover repeated references to one recording.

The isolated test executable peaked at 96,156 KiB of resident memory across
both cases, measured with Python `resource.getrusage(RUSAGE_CHILDREN)` after
running the compiled test directly. This includes fixture setup and SQLite.
It excludes the compiler, webview and rendering. It does not measure the
notebook's HDD or a library of 50,000 distinct recordings.

## 0.22 discovery

The ignored `measure_large_catalogs` test also requests 30 daily tracks and
six complete albums from the same synthetic catalog. Run with
`cargo test --locked --manifest-path src-tauri/Cargo.toml --lib measure_large_catalogs -- --ignored --nocapture`.

| Tracks | Daily mix (ms) | Album selection (ms) | Warm reopen (ms) |
| ---: | ---: | ---: | ---: |
| 1,000 | 8.6 | 5.5 | 1.6 |
| 10,000 | 46.7 | 19.4 | 1.1 |
| 50,000 | 290.4 | 108.7 | 2.0 |
| 100,000 | 564.2 | 197.5 | 1.6 |

One Ubuntu 26.04 WSL debug run, SQLite on the Linux volume, 7.7 GiB
available to WSL, with other builds running. The times measure index queries
without decoding files, rendering or scanning the music folder. Daily selection
reads the catalog on demand and keeps at most 240 candidates. Test cold reads
on the 4 GB Arch laptop separately.
