import type { InvokeArgs } from "@tauri-apps/api/core";
import { DEFAULT_DESKTOP_PREFERENCES } from "../components/desktop/shortcuts";
import type { DesktopState } from "../lib/types";
import type {
  AlbumDto,
  ArtistDto,
  GlobalSearchResults,
  LyricsResolution,
  PlayerSnapshot,
  Playlist,
  QueryItems,
  QueryRequest,
  ThemeAppearance,
  TrackDto,
  ViewDefinition,
} from "../lib/types";
import nocturneTheme from "../../src-tauri/themes/nocturne.json";
import paperTheme from "../../src-tauri/themes/paper.json";

import iris from "../../src-tauri/themes/iris.json";
import acid from "../../src-tauri/themes/acid.json";
const scenes = [iris, acid];
type FixtureMode =
  "library" | "synced" | "plain" | "instrumental" | "lyrics-error";

const tracks: TrackDto[] = [
  track({
    id: "signal-bloom",
    relPath: "Northbound/Glass Signals/01 Signal Bloom.flac",
    title: "Signal Bloom",
    artist: "Northbound",
    album: "Glass Signals",
    year: 2026,
    favorite: true,
    playCount: 7,
    lastPlayed: 1_788_201_600_000,
    artworkKey: "artwork:glass-signals",
  }),
  track({
    id: "afterimage",
    relPath: "Northbound/Glass Signals/02 Afterimage.flac",
    title: "Afterimage",
    artist: "Northbound feat. Mira Vale",
    albumArtist: "Northbound",
    album: "Glass Signals",
    year: 2026,
    trackNo: 2,
    artworkKey: "artwork:glass-signals",
  }),
  track({
    id: "low-tide",
    relPath: "Mira Vale/Low Tide/01 Low Tide.flac",
    title: "Low Tide",
    artist: "Mira Vale",
    album: "Low Tide",
    year: 2024,
    artworkKey: "artwork:low-tide",
  }),
  track({
    id: "static-rooms",
    relPath: "Kestrel/Static Rooms/04 Static Rooms.flac",
    title: "Static Rooms (Live at the Observatory)",
    artist: "Kestrel",
    album: "Static Rooms",
    year: 2023,
    trackNo: 4,
    artworkKey: "artwork:static-rooms",
  }),
  track({
    id: "instrumental",
    relPath: "Northbound/Glass Signals/05 Carrier Wave.flac",
    title: "Carrier Wave",
    artist: "Northbound",
    album: "Glass Signals",
    year: 2026,
    trackNo: 5,
    artworkKey: "artwork:glass-signals",
  }),
];

const albums: AlbumDto[] = [
  album("album:glass-signals", "Glass Signals", "Northbound", 2026, 3),
  album("album:low-tide", "Low Tide", "Mira Vale", 2024, 1),
  album("album:static-rooms", "Static Rooms", "Kestrel", 2023, 1),
  album("album:night-geometry", "Night Geometry", "Soft Divide", 2025, 9),
  album("album:unlit", "The Unlit Archive", "Various Artists", 2022, 12),
];

const artists: ArtistDto[] = [
  {
    artistKey: "artist:northbound",
    name: "Northbound",
    albumCount: 2,
    trackCount: 14,
  },
  {
    artistKey: "artist:mira-vale",
    name: "Mira Vale",
    albumCount: 3,
    trackCount: 27,
  },
  {
    artistKey: "artist:kestrel",
    name: "Kestrel",
    albumCount: 1,
    trackCount: 8,
  },
];

const views: ViewDefinition[] = [
  view("builtin:home", "Home", "track", "list", false, "addedAt"),
  view("builtin:albums", "Albums", "album", "grid", true, "album"),
  view("builtin:artists", "Artists", "artist", "grid", true, "artist"),
  view("builtin:tracks", "Tracks", "track", "table", true, "title"),
  view("builtin:folders", "Folders", "folder", "list", true, "path"),
  view("builtin:genres", "Genres", "genre", "list", true, "genre"),
  view(
    "builtin:recently-added",
    "Recently Added",
    "track",
    "list",
    false,
    "addedAt",
  ),
  view(
    "builtin:recently-played",
    "Recently Played",
    "track",
    "list",
    false,
    "lastRecent",
  ),
  view("builtin:favorites", "Favorites", "track", "table", false, "title"),
];

let pinned = [
  ...views.filter((view) => view.pin_to_sidebar).map((view) => view.id),
  "builtin:playlists",
  "builtin:insights",
];
const staticPlaylist: Playlist = {
  type: "static",
  schema_version: 1,
  id: "fixture-static",
  name: "Late Signals",
  items: [
    ...tracks.slice(0, 3).map((item) => ({
      path: item.relPath,
      hint: hintFor(item),
    })),
    {
      path: "Moved/Unavailable Signal.flac",
      hint: {
        title: "Unavailable Signal",
        artist: "Northbound",
        album: "Glass Signals",
        duration_ms: 224_000,
        disc_no: 1,
        track_no: 9,
      },
    },
  ],
};

const smartPlaylist: Playlist = {
  type: "smart",
  schema_version: 1,
  id: "fixture-smart",
  name: "Recently Loved",
  query: {
    kind: "predicate",
    field: "favorite",
    op: "eq",
    value: true,
  },
  sort: [{ field: "lastPlayed", direction: "desc" }],
};

let activeMode: FixtureMode = "library";
const fixtureRoots = [
  "C:/Basis Visual Fixture",
  "D:/Music/Archive",
  "E:/Portable/Concerts",
];
let fixtureRoot = 0;
let playerSnapshot = snapshotFor("library");
let activeThemeId = "builtin:nocturne";
let globalKeys: unknown = { enabled: false, bindings: [] };
let phoneOn = false;
let phoneInvited = false;
let desktopState: DesktopState = {
  systemControlsAvailable: true,
  preferences: DEFAULT_DESKTOP_PREFERENCES,
  mini: false,
  sleepDeadlineMs: null,
  pendingOpen: false,
  openRequestVersion: 0,
  error: null,
};

export async function installVisualFixture(requestedMode: string) {
  const { mockIPC, mockWindows } = await import("@tauri-apps/api/mocks");
  const fixture = requestedMode.replace(
    /^(paper|nocturne|iris|lume|acid)-/,
    "",
  );
  const preset = scenes.find(
    (entry) =>
      requestedMode.startsWith(entry.id.slice(8) + "-") ||
      requestedMode.startsWith(entry.name.toLowerCase() + "-"),
  );
  if (preset) {
    window.localStorage.setItem(
      "basis.theme.manualAppearance",
      preset.appearance,
    );
    activeThemeId = preset.id;
  } else if (requestedMode.startsWith("paper-")) {
    window.localStorage.setItem("basis.theme.manualAppearance", "light");
    activeThemeId = "builtin:paper";
  } else if (requestedMode.startsWith("nocturne-")) {
    window.localStorage.setItem("basis.theme.manualAppearance", "dark");
    activeThemeId = "builtin:nocturne";
  }
  window.localStorage.setItem("basis.now-playing.lyrics-visible", "true");
  activeMode = isFixtureMode(fixture) ? fixture : "library";
  fixtureRoot = 0;
  playerSnapshot = snapshotFor(activeMode);
  mockWindows("main");
  mockIPC(handleFixtureCommand, { shouldMockEvents: true });
  document.documentElement.dataset.visualFixture = activeMode;
}

export function handleFixtureCommand(
  command: string,
  input: InvokeArgs = {},
): unknown {
  const payload = (
    !Array.isArray(input) && !(input instanceof ArrayBuffer) ? input : {}
  ) as Record<string, unknown>;
  switch (command) {
    case "phone_remote": {
      const request = payload.request as { action: string };
      if (request.action === "start") phoneOn = true;
      if (request.action === "stop") phoneOn = false;
      if (request.action === "cancel") phoneInvited = false;
      if (["start", "invite"].includes(request.action)) phoneInvited = true;
      return {
        addresses: ["192.168.1.21"],
        url: phoneOn ? "https://192.168.1.21:49866" : null,
        fingerprint: "00:12:34:56:78:90",
        pending: null,
        devices: [],
        qr:
          phoneOn && phoneInvited
            ? Array.from({ length: 33 }, (_, i) =>
                Array.from({ length: 33 }, (_, j) =>
                  (i * 13 + j * 19 + i * j) % 11 > 5 ? "0" : "1",
                ).join(""),
              )
            : null,
      };
    }
    case "desktop_global_shortcuts":
      if (payload.keys) globalKeys = payload.keys;
      return { portal: false, keys: globalKeys, issue: null };
    case "desktop_state":
      return desktopState;
    case "desktop_set_mini":
      desktopState = { ...desktopState, mini: Boolean(payload.mini) };
      return desktopState;
    case "desktop_set_preferences":
      desktopState = {
        ...desktopState,
        preferences: payload.preferences as DesktopState["preferences"],
      };
      return desktopState;
    case "desktop_sleep_timer":
      desktopState = {
        ...desktopState,
        sleepDeadlineMs:
          payload.minutes == null
            ? null
            : Date.now() + Number(payload.minutes) * 60_000,
      };
      return desktopState;
    case "desktop_startup":
      return Boolean(payload.enabled);
    case "desktop_file_registration":
      return { supported: true, registered: Boolean(payload.enabled) };
    case "desktop_track_destinations":
      return {
        albumKey: albums[0].albumKey,
        artistKey: artists[0].artistKey,
        artists: [[artists[0].name, artists[0].artistKey]],
        folder: "Northbound/Glass Signals",
      };
    case "desktop_open_files":
      return {
        limitExceeded: false,
        tracks: tracks.slice(0, 2),
        unavailable: ["Other folder/Missing.flac"],
      };
    case "desktop_dismiss_files":
    case "desktop_reveal_track":
      return null;
    case "app_health":
      return { appName: "Basis", version: "0.1.0", status: "ok" };
    case "updater_policy":
      return updatePolicy();
    case "updater_begin_check":
      return { allowed: false, policy: updatePolicy() };
    case "updater_set_automatic_checks":
      return {
        ...updatePolicy(),
        automaticChecksEnabled: Boolean(payload.enabled),
      };
    case "library_missing_tracks":
      return {
        tracks: [
          {
            path: "Northbound/Signal Bloom.flac",
            candidates: [
              "Albums/Northbound/01 - Signal Bloom.flac",
              "Mixes/Northbound/Signal Bloom.flac",
            ],
          },
          {
            path: "Night Drive/04 - Low Tide.mp3",
            candidates: ["Night Drive/04 - Low Tide (Studio).mp3"],
          },
          { path: "Music/Daybreak.wav", candidates: [] },
        ],
        more: false,
      };
    case "library_reconnect":
      return fixtureRoots[fixtureRoot] + "/.basis-recovery/previous";
    case "library_integrity":
      return { files: 38, scanFailures: 0, issues: [] };
    case "library_backup":
      return "D:/Backups/Basis-2026-12-28";
    case "library_select_backup":
      return { token: "fixture-backup", path: "D:/Backups/Basis-2026-12-28" };
    case "library_restore_backup":
      return payload.confirm
        ? fixtureRoots[fixtureRoot] + "/.basis-recovery/previous"
        : null;
    case "library_rebuild":
      return null;
    case "library_recent_roots":
      return fixtureRoots;
    case "fields_list":
      return {};
    case "library_status":
      return librarySummary();
    case "library_choose_root":
      if (
        typeof payload.recent === "string" &&
        fixtureRoots.includes(payload.recent)
      ) {
        fixtureRoot = fixtureRoots.indexOf(payload.recent);
      }
      return librarySummary();
    case "views_list":
      return {
        views: views.map((view) => ({
          ...view,
          pin_to_sidebar: pinned.includes(view.id),
        })),
        pinned,
        warnings: [],
      };
    case "views_set_pinned":
      pinned = payload.ids as string[];
      return pinned;
    case "views_save":
      return payload.view;
    case "views_duplicate":
      return { ...views[1], id: "fixture:duplicate", name: payload.name };
    case "views_delete":
    case "playlists_delete":
      return null;
    case "query_parse":
      return { kind: "text", value: String(payload.input ?? "") };
    case "library_discovery":
      return {
        tracks: payload.mix === "albums" ? [] : tracks,
        albums: payload.mix === "albums" ? albums : [],
      };
    case "library_insights": {
      const history = payload.kind === "history";
      const rankings = payload.kind === "rankings";
      const rows = history
        ? tracks.map((track, i) => ({
            track,
            albumKey:
              albums.find((a) => a.title === track.album)?.albumKey ??
              albums[0].albumKey,
            playedAt: Date.now() - 60000 * (i + 1),
            conflict: false,
          }))
        : [];
      return {
        cursor: null,
        summary: rankings
          ? {
              plays: 28,
              skips: 3,
              seconds: 5040,
              previousSeconds: 4095,
              activeDays: 9,
              discoveries: 4,
              completeAlbums: 1,
              genres: [["Indie", 17]],
              months: [
                ["2026-01", 6],
                ["2026-02", 10],
                ["2026-03", 12],
              ],
              hours: [["20", 7]],
              topTracks: tracks.map((track, i) => ({ track, plays: 10 - i })),
            }
          : undefined,
        total: rows.length,
        rows,
        artists: rankings
          ? [
              {
                name: artists[0].name,
                key: artists[0].artistKey,
                plays: 2,
                credit: null,
              },
            ]
          : [],
        albums: rankings
          ? [
              {
                name: albums[0].title,
                key: albums[0].albumKey,
                credit: albums[0].albumArtist,
                plays: 2,
              },
            ]
          : [],
        hasMore: false,
      };
    }
    case "query_execute":
      return queryPage(payload.request as QueryRequest);
    case "search_global":
      return searchResults();
    case "album_detail":
      return { album: albums[0], tracks: tracks.slice(0, 3) };
    case "artist_profile":
      return {
        current: { bio: "", photo: null, article: null, credit: null },
        image: null,
        revision: null,
        undo: null,
        undoImage: null,
      };
    case "artist_detail":
      return {
        artist: artists[0],
        albums: albums.slice(0, 2),
        tracks: tracks.slice(0, 3),
      };
    case "listening_waveform":
      return Array.from({ length: 512 }, (_, i) => {
        const section = [0.45, 0.8, 0.64, 1, 0.6, 0.9, 1, 0.5][i >> 6];
        const peak = 150 + 48 * Math.sin(i * 0.28) + 55 * Math.cos(i * 1.77);
        return Math.round(section * peak);
      });
    case "listening_levels": {
      const time = performance.now() / 320;
      const peaks = Array.from({ length: 64 }, (_, i) => {
        const level =
          0.44 +
          0.26 * Math.sin(i * 0.36 + time) +
          0.2 * Math.cos(i * 1.37 - time);
        return level * level;
      });
      return {
        peaks,
        bands: [
          0.03,
          0.04 + 0.4 * Math.pow(Math.sin(time), 12),
          0.11,
          0.08,
          0.02,
          0.01,
        ],
        rms: 0.22,
        width: 0.42,
        centroidHz: 1200,
      };
    }
    case "listening_notes":
      return {
        notes: {
          revision: null,
          edited: null,
          translation: null,
          bookmarks: [],
        },
        lines: [],
        translations: [],
      };
    case "listening_display":
      return false;
    case "artwork_thumbnail":
      return null;
    case "integrations_action":
      return {
        private: false,
        lastFm: null,
        listenBrainz: null,
        discord: null,
        pending: 0,
        sharing: {
          private: false,
          mirrorFavorites: false,
          nowPlaying: true,
          excludedFolders: [],
          excludedArtists: [],
        },
      };
    case "player_audio_details":
      return {
        device: "Headphones",
        sampleRate: 48000,
        channels: 2,
        speed: 125,
        equalizer: true,
        gainDb: -3.5,
        bypass: false,
      };
    case "player_analyze_gain":
      return {
        running: payload.action === "start",
        cancelled: payload.action === "cancel",
        total: payload.action === "status" ? 0 : 24,
        processed: payload.action === "status" ? 0 : 9,
        analyzed: 9,
        failed: 0,
        error: false,
      };
    case "player_sound":
      return {
        settings: payload.settings ?? {
          output: null,
          replayGain: "off",
          speed: 100,
          equalizer: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
          crossfadeMs: 0,
          fadeMs: 0,
          bypass: false,
        },
        outputs: [["fixture", "Headphones"]],
      };
    case "player_get_state":
      return playerSnapshot;
    case "player_play_collection":
    case "player_resume":
    case "player_next":
    case "player_previous":
      playerSnapshot = { ...playerSnapshot, status: "playing" };
      return playerSnapshot;
    case "player_pause":
      playerSnapshot = { ...playerSnapshot, status: "paused" };
      return playerSnapshot;
    case "player_seek":
      playerSnapshot = {
        ...playerSnapshot,
        positionMs: Number(payload.positionMs ?? 0),
      };
      return playerSnapshot;
    case "player_set_volume":
      playerSnapshot = {
        ...playerSnapshot,
        volume: Number(payload.volume ?? 72),
      };
      void import("@tauri-apps/api/event").then(({ emit }) =>
        emit("player://state", playerSnapshot),
      );
      return null;
    case "player_queue_action": {
      const action = payload.action as { action: string; enabled?: boolean };
      if (action.action === "autoplay")
        playerSnapshot = { ...playerSnapshot, autoplay: action.enabled };
      return playerSnapshot;
    }
    case "player_set_shuffle":
      playerSnapshot = { ...playerSnapshot, shuffle: Boolean(payload.enabled) };
      return playerSnapshot;
    case "player_set_muted":
      playerSnapshot = { ...playerSnapshot, muted: Boolean(payload.muted) };
      return playerSnapshot;
    case "player_clear_upcoming": {
      const playOrder = playerSnapshot.playOrder.slice(
        0,
        (playerSnapshot.currentIndex ?? -1) + 1,
      );
      playerSnapshot = {
        ...playerSnapshot,
        playOrder,
        queue: playerSnapshot.queue.filter((item) =>
          playOrder.includes(item.queueId),
        ),
      };
      return playerSnapshot;
    }
    case "player_set_repeat":
      playerSnapshot = {
        ...playerSnapshot,
        repeat: payload.repeat as PlayerSnapshot["repeat"],
      };
      return playerSnapshot;
    case "player_reorder_queue": {
      const queueId = String(payload.queueId ?? "");
      const targetIndex = Number(payload.targetIndex ?? -1);
      const sourceIndex = playerSnapshot.playOrder.indexOf(queueId);
      if (
        sourceIndex >= 0 &&
        targetIndex >= 0 &&
        targetIndex < playerSnapshot.playOrder.length
      ) {
        const playOrder = [...playerSnapshot.playOrder];
        const [moved] = playOrder.splice(sourceIndex, 1);
        playOrder.splice(targetIndex, 0, moved);
        playerSnapshot = {
          ...playerSnapshot,
          playOrder,
          currentIndex: playOrder.indexOf(
            playerSnapshot.currentTrack?.queueId ?? "",
          ),
        };
      }
      return playerSnapshot;
    }
    case "lyrics_cancel":
      return null;
    case "lyrics_resolve":
    case "lyrics_search":
    case "lyrics_choose_candidate":
    case "lyrics_clear_selection":
      if (activeMode === "lyrics-error") throw "Lyrics provider unavailable.";
      return lyricsFor(activeMode);
    case "lyrics_set_offset":
      return { offsetMs: Number(payload.offsetMs ?? 0), selection: null };
    case "lyrics_sources":
    case "lyrics_prefetch_policy":
      return {
        enabled: false,
        sources: { order: ["sidecar", "embedded", "portable"], online: true },
        cacheEntryLimit: 64,
        cacheBytesLimit: 8 * 1024 * 1024,
      };
    case "lyrics_set_prefetch":
      return {
        enabled: Boolean(payload.enabled),
        sources: { order: ["sidecar", "embedded", "portable"], online: true },
        cacheEntryLimit: 64,
        cacheBytesLimit: 8 * 1024 * 1024,
      };
    case "lyrics_prefetch":
      return false;
    case "credits_read":
      return {
        path: tracks.find((track) => track.id === payload.id)?.relPath,
        items: [],
        revision: null,
        undo: null,
      };
    case "fields_read":
      return {
        fields: [],
        values: (payload.ids as string[]).map(() => ({})),
        revision: null,
        undo: null,
      };
    case "metadata_read":
      return {
        revision: null,
        canUndo: false,
        tracks: tracks
          .filter((t) => (payload.ids as string[]).includes(t.id))
          .map((t) => ({
            id: t.id,
            path: t.relPath,
            original: {
              title: t.title,
              artist: t.artist,
              album: t.album,
              track: String(t.trackNo ?? 1),
            },
            changes: {},
            durationMs: t.durationMs,
            artworkKey: t.artworkKey,
          })),
      };
    case "preview_import":
      return {
        token: "fixture",
        lists: [
          {
            name: "Music Library",
            matched: 3,
            skipped: 1,
            unavailable: ["Old library/Absent signal.flac"],
            sample: tracks.slice(0, 3).map((t) => t.relPath),
          },
          {
            name: "Late Signals",
            matched: 1,
            skipped: 0,
            unavailable: [],
            sample: [tracks[0].relPath],
          },
        ],
      };
    case "finish_import":
      return payload.index == null ? null : "fixture-static";
    case "playlist_copy":
      return payload.action === "start"
        ? {
            id: payload.id,
            total: 3,
            done: 3,
            destination: "E:/",
            folder: "E:/Basis - Late Signals",
            running: false,
            error: null,
          }
        : null;
    case "playlist_exchange":
      return null;
    case "playlists_list":
      return {
        playlists: [staticPlaylist, smartPlaylist],
        warnings: ["fixture-invalid.json: unsupported schema version"],
      };
    case "playlists_create":
      return {
        ...(payload.draft as object),
        schema_version: 1,
        id: "fixture-created",
      };
    case "playlists_update":
      return payload.playlist;
    case "smart_playlist_ids":
      return tracks.slice(0, 2).map((t) => t.id);
    case "playlists_resolve":
      return {
        ...resolvedPlaylist(String(payload.id ?? staticPlaylist.id)),
        has_more: false,
        page_only: false,
      };
    case "favorite_set":
      return {
        id: "fixture:favorite",
        ts: "2026-09-01T12:00:00Z",
        type: "favorite_set",
        track: { path: tracks[0].relPath, hint: hintFor(tracks[0]) },
        payload: { value: Boolean(payload.value) },
      };
    case "themes_list":
      return {
        themes: [
          theme("builtin:nocturne", "Nocturne", "dark"),
          theme("builtin:paper", "Paper", "light"),
          ...scenes.map((item) =>
            theme(
              item.id,
              item.name,
              item.appearance === "dark" ? "dark" : "light",
            ),
          ),
        ],
        warnings: [],
      };
    case "theme_selection":
      return {
        lightSelection:
          activeThemeId === "builtin:iris" ? activeThemeId : "builtin:paper",
        darkSelection: ["builtin:paper", "builtin:iris"].includes(activeThemeId)
          ? "builtin:nocturne"
          : activeThemeId,
        followSystemAppearance: false,
      };
    case "theme_resolve": {
      const id = String(payload.id ?? "builtin:nocturne");
      const scene = scenes.find((item) => item.id === id);
      if (scene)
        return {
          id,
          name: scene.name,
          appearance: scene.appearance,
          tokens: {
            ...fixtureThemeDefaults,
            ...(scene.appearance === "dark" ? nocturneTheme : paperTheme)
              .tokens,
            ...scene.tokens,
          },
          warnings: [],
        };
      const paper = id === "builtin:paper";
      return {
        id,
        name: paper ? "Paper" : "Nocturne",
        appearance: paper ? "light" : "dark",
        tokens: {
          ...fixtureThemeDefaults,
          ...(paper ? paperTheme.tokens : nocturneTheme.tokens),
        },
        warnings: [],
      };
    }
    case "theme_set_selection":
      return {
        lightSelection:
          payload.appearance === "light" ? payload.id : "builtin:paper",
        darkSelection:
          payload.appearance === "dark" ? payload.id : "builtin:nocturne",
        followSystemAppearance: Boolean(payload.followSystemAppearance),
      };
    case "theme_token_registry":
      return [];
    default:
      throw new Error(
        `Visual fixture does not implement Tauri command: ${command}`,
      );
  }
}

function queryPage(request: QueryRequest) {
  let items: QueryItems;
  switch (request.entity) {
    case "album":
      items = { kind: "albums", items: albums };
      break;
    case "artist":
      items = { kind: "artists", items: artists };
      break;
    case "folder":
      items = {
        kind: "folders",
        items: [
          {
            path: "Northbound/Glass Signals",
            name: "Glass Signals",
            trackCount: 3,
          },
          { path: "Mira Vale/Low Tide", name: "Low Tide", trackCount: 1 },
          { path: "Kestrel/Static Rooms", name: "Static Rooms", trackCount: 1 },
        ],
      };
      break;
    case "genre":
      items = {
        kind: "genres",
        items: [
          { name: "Alternative", trackCount: 3 },
          { name: "Electronic", trackCount: 2 },
          { name: "Post-rock", trackCount: 1 },
        ],
      };
      break;
    default:
      items = { kind: "tracks", items: tracks };
  }
  return {
    entity: request.entity,
    page: request.page,
    pageSize: request.pageSize,
    hasMore: false,
    items,
  };
}

function searchResults(): GlobalSearchResults {
  return {
    query: { kind: "text", value: "signal" },
    artists: artists.slice(0, 2),
    albums: albums.slice(0, 2),
    tracks: tracks.slice(0, 3),
    folders: [
      {
        path: "Northbound/Glass Signals",
        name: "Glass Signals",
        trackCount: 3,
      },
    ],
    genres: [{ name: "Alternative", trackCount: 3 }],
    playlists: [
      { id: "fixture:playlist", name: "Late Signals", kind: "playlist" },
    ],
    views: [{ id: "builtin:favorites", name: "Favorites", kind: "view" }],
  };
}

function resolvedPlaylist(id: string) {
  const playlist = id === smartPlaylist.id ? smartPlaylist : staticPlaylist;
  if (playlist.type === "smart") {
    return {
      playlist,
      items: tracks.slice(0, 2).map((item) => ({
        item: { path: item.relPath, hint: hintFor(item) },
        track: item,
        suggested_path: null,
      })),
    };
  }
  return {
    playlist,
    items: playlist.items.map((item) => {
      const matchingTrack = tracks.find((track) => track.relPath === item.path);
      return {
        item,
        track: matchingTrack ?? null,
        suggested_path: matchingTrack
          ? null
          : "Northbound/Glass Signals/09 Signal.flac",
      };
    }),
  };
}

function snapshotFor(mode: FixtureMode): PlayerSnapshot {
  const activeTrack = mode === "instrumental" ? tracks[4] : tracks[0];
  const queue = tracks.map((item, index) => ({
    queueId: `fixture:queue:${index}`,
    track: item,
  }));
  const currentIndex = tracks.indexOf(activeTrack);
  const currentTrack = queue[currentIndex < 0 ? 0 : currentIndex];
  return {
    status: "playing",
    queue,
    playOrder: queue.map((item) => item.queueId),
    currentIndex: currentIndex < 0 ? 0 : currentIndex,
    currentTrack,
    positionMs: 74_000,
    durationMs: activeTrack.durationMs,
    volume: 72,
    muted: false,
    shuffle: false,
    repeat: "off",
    error: null,
    outputDevice: "Fixture audio output",
  };
}

function lyricsFor(mode: FixtureMode): LyricsResolution {
  if (mode === "instrumental") {
    return {
      document: {
        source: "embedded",
        synced: false,
        instrumental: true,
        lines: [],
        plainText: null,
      },
      candidates: [],
      message: null,
      offsetMs: 0,
      selection: null,
    };
  }
  if (mode === "plain") {
    return {
      document: {
        source: "embedded",
        synced: false,
        instrumental: false,
        lines: [],
        plainText:
          "The city folds into a line of light\nWe follow every quiet frequency\nA signal blooms beyond the edge of night\nAnd carries all the distance back to me",
      },
      candidates: [],
      message: "Plain lyrics",
      offsetMs: 0,
      selection: null,
    };
  }
  return {
    document: {
      source: "lrclib",
      synced: true,
      instrumental: false,
      plainText: null,
      lines: [
        { timestampMs: 18_000, text: "The city folds into a line of light" },
        { timestampMs: 42_000, text: "We follow every quiet frequency" },
        {
          timestampMs: 68_000,
          text: "A signal blooms beyond the edge of night",
        },
        {
          timestampMs: 92_000,
          text: "And carries all the distance back to me",
        },
        {
          timestampMs: 118_000,
          text: "I can hear the last train crossing the river as the morning comes through the station windows",
        },
        { timestampMs: 146_000, text: "Stay near the sound" },
        { timestampMs: 172_000, text: "Stay near the sound" },
        { timestampMs: 198_000, text: "♪" },
      ],
    },
    candidates: [],
    message: null,
    offsetMs: 0,
    selection: null,
  };
}

function track(
  overrides: Partial<TrackDto> & Pick<TrackDto, "id" | "relPath">,
): TrackDto {
  return {
    id: overrides.id,
    relPath: overrides.relPath,
    title: overrides.title ?? null,
    artist: overrides.artist ?? "Northbound",
    artists: overrides.artists ?? [overrides.artist ?? "Northbound"],
    albumArtist: overrides.albumArtist ?? overrides.artist ?? "Northbound",
    album: overrides.album ?? "Glass Signals",
    year: overrides.year ?? 2026,
    trackNo: overrides.trackNo ?? 1,
    discNo: overrides.discNo ?? 1,
    genres: overrides.genres ?? ["Alternative"],
    composer: overrides.composer ?? null,
    durationMs: overrides.durationMs ?? 238_000,
    codec: overrides.codec ?? "FLAC",
    container: overrides.container ?? "FLAC",
    sampleRate: overrides.sampleRate ?? 48_000,
    bitDepth: overrides.bitDepth ?? 24,
    channels: overrides.channels ?? 2,
    bitrate: overrides.bitrate ?? 1_240,
    artworkKey: overrides.artworkKey ?? null,
    addedAt: overrides.addedAt ?? 1_788_201_600,
    lastPlayed: overrides.lastPlayed ?? null,
    lastRecent: overrides.lastRecent ?? overrides.lastPlayed ?? null,
    playCount: overrides.playCount ?? 0,
    favorite: overrides.favorite ?? false,
  };
}

function album(
  albumKey: string,
  title: string,
  albumArtist: string,
  year: number,
  trackCount: number,
): AlbumDto {
  return {
    albumKey,
    title,
    albumArtist,
    year,
    trackCount,
    durationMs: trackCount * 238_000,
    artworkKey: `artwork:${albumKey}`,
    unknown: false,
  };
}

function view(
  id: string,
  name: string,
  entity: ViewDefinition["entity"],
  kind: ViewDefinition["layout"]["kind"],
  pinned: boolean,
  sortField: ViewDefinition["sort"][number]["field"],
): ViewDefinition {
  return {
    schema_version: 1,
    id,
    name,
    icon: null,
    entity,
    query: { kind: "and", items: [] },
    group_by: [],
    sort: [{ field: sortField, direction: "asc" }],
    layout: {
      kind,
      density: "comfortable",
      cover_size: kind === "grid" ? 192 : null,
      visible_fields: ["title", "artist", "album", "year", "duration"],
    },
    pin_to_sidebar: pinned,
  };
}

function theme(id: string, name: string, appearance: ThemeAppearance) {
  return { id, name, appearance, basedOn: null, builtIn: true };
}

function librarySummary() {
  return {
    libraryId: "00000000-0000-0000-0000-000000000001",
    rootInstanceHash: fixtureRoot ? "fixture-" + fixtureRoot : "visual-fixture",
    rootPath: fixtureRoots[fixtureRoot],
    trackCount: tracks.length,
    status: "ready" as const,
  };
}

function updatePolicy() {
  return {
    automaticChecksEnabled: true,
    lastCheckAt: "2026-09-01T12:00:00Z",
    automaticCheckDue: false,
  };
}

function hintFor(item: TrackDto) {
  return {
    title: item.title,
    artist: item.artist,
    album: item.album,
    duration_ms: item.durationMs,
    disc_no: item.discNo,
    track_no: item.trackNo,
  };
}

function isFixtureMode(value: string): value is FixtureMode {
  return [
    "library",
    "synced",
    "plain",
    "instrumental",
    "lyrics-error",
  ].includes(value);
}

// These are registry defaults used directly by current CSS rather than through
// a compatibility alias. The Rust Theme Engine merges them before returning a
// resolved theme; the browser fixture mirrors that final DTO shape.
const fixtureThemeDefaults = {
  "color.background.titlebar": "#15171c",
  "color.background.menu": "#1c1f26",
  "color.background.tooltip": "#24262d",
  "color.background.scrim": "#00000099",
  "color.interaction.pressed": "#123734",
  "color.interaction.dragInsertion": "#49d9c7",
  "color.windowControl.hover": "#24262d",
  "color.windowControl.closeHover": "#c42b1c",
  "color.windowControl.closeForeground": "#ffffff",
  "color.border.menu": "#3a3d46",
  "color.accent.hover": "#5de1d0",
  "color.accent.active": "#20afc8",
  "color.accent.muted": "#123734",
  "color.player.progress": "#49d9c7",
  "color.player.progressTrack": "#3a3d46",
  "color.player.buffered": "#666b78",
  "color.lyrics.active": "#f4f5f7",
  "color.lyrics.past": "#747b8d",
  "color.lyrics.upcoming": "#a9afbd",
  "color.lyrics.translation": "#8b91a0",
  "motion.duration.slow": 320,
  "motion.duration.route": 240,
  "motion.duration.overlay": 180,
  "motion.duration.sharedArtwork": 320,
  "motion.duration.dragSettlement": 180,
  "motion.delay.staggerStep": 24,
  "motion.easing.springSoft": "cubic-bezier(0.22, 1, 0.36, 1)",
  "motion.easing.springFirm": "cubic-bezier(0.16, 1, 0.3, 1)",
  "motion.distance.route": 18,
  "motion.distance.overlay": 8,
  "motion.distance.dragLift": 4,
  "motion.scale.pressed": 0.97,
  "motion.scale.popoverFrom": 0.98,
  "motion.scale.artworkHover": 1.025,
  "component.lyrics.activeScale": 1.04,
  "component.lyrics.inactiveOpacity": 0.62,
};
