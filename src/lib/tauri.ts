import { locale, tr as translateError } from "./i18n";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { libraryCache, queryGroup } from "./libraryCache";
import { commands, events } from "./bindings";
import type {
  ListeningNotes,
  Reading,
  DisplayAction,
  DesktopState,
  DesktopPreferences,
  OpenFilesReview,
  FileRegistration,
  TrackDestinations,
  AlbumDetailDto,
  AppHealth,
  ArtistDetailDto,
  Expr,
  GlobalSearchResults,
  LibraryScanEvent,
  LibraryChangedEvent,
  LibrarySummary,
  LinuxDesktopIntegration,
  PlayerErrorEvent,
  PlayerQueueChangedEvent,
  PlayerSnapshot,
  PlayerStateEvent,
  PlayerTrackChangedEvent,
  Playlist,
  PlaylistCatalog,
  PlaylistDraft,
  QueryPage,
  QueryRequest,
  QueueInsertMode,
  RepeatMode,
  ResolvedPlaylist,
  SearchRequest,
  ThemeAppearance,
  ThemeCatalog,
  ThemeSelectionDto,
  ThemeSummary,
  ThemeTokenDescriptor,
  ThemeTokenValue,
  EditableTheme,
  ResolvedTheme,
  ViewDefinition,
  HistoryEvent,
  LyricsResolution,
  LyricsSearchQuery,
  LyricsPreferenceState,
  LyricsPrefetchPolicy,
  UpdateCheckPermit,
  UpdatePolicy,
} from "./types";

const portugueseDialogs = locale === "pt-BR";

export function getAppHealth(): Promise<AppHealth> {
  return commands.appHealth();
}

export async function getDiscovery(mix: import("./bindings").Mix) {
  return unwrapResult(await commands.libraryDiscovery(mix));
}

export async function getLibraryReport(
  kind: import("./types").ReportKind,
  from: number | null,
  until: number,
  page: number,
  cursor: import("./types").LibraryReport["cursor"] = null,
) {
  return unwrapResult(
    await commands.libraryInsights(kind, from, until, page, cursor),
  );
}
export async function getDesktopState(): Promise<DesktopState> {
  return unwrapResult(await commands.desktopState());
}
export async function setDesktopPreferences(
  preferences: DesktopPreferences,
): Promise<DesktopState> {
  return unwrapResult(await commands.desktopSetPreferences(preferences));
}
export async function setMiniPlayer(mini: boolean): Promise<DesktopState> {
  return unwrapResult(await commands.desktopSetMini(mini));
}
export async function setSleepTimer(
  minutes: number | null,
): Promise<DesktopState> {
  return unwrapResult(await commands.desktopSleepTimer(minutes));
}
export async function openAudioFiles(
  choose: boolean,
): Promise<OpenFilesReview> {
  return unwrapResult(
    await commands.desktopOpenFiles(choose, portugueseDialogs),
  );
}
export async function dismissOpenFiles(): Promise<void> {
  unwrapResult(await commands.desktopDismissFiles());
}
export async function phoneRemote(request: import("./bindings").RemoteAction) {
  return unwrapResult(await commands.phoneRemote(request));
}
export async function globalShortcuts(
  keys: import("./bindings").Keys | null = null,
  configure = false,
) {
  return unwrapResult(await commands.desktopGlobalShortcuts(keys, configure));
}
export async function startupRegistration(
  enabled: boolean | null = null,
): Promise<boolean | null> {
  return unwrapResult(await commands.desktopStartup(enabled));
}
export async function minimizeDesktop(): Promise<void> {
  unwrapResult(await commands.desktopMinimize());
}
export async function fileRegistration(
  enabled: boolean | null = null,
): Promise<FileRegistration> {
  return unwrapResult(await commands.desktopFileRegistration(enabled));
}
export async function revealTrack(trackId: string): Promise<void> {
  unwrapResult(await commands.desktopRevealTrack(trackId));
}
export async function trackDestinations(
  trackId: string,
): Promise<TrackDestinations> {
  return unwrapResult(await commands.desktopTrackDestinations(trackId));
}
export function onDesktopState(
  handler: (state: DesktopState) => void,
): Promise<UnlistenFn> {
  return events.desktopChanged.listen((event) => handler(event.payload));
}

export async function getUpdatePolicy(): Promise<UpdatePolicy> {
  return unwrapResult(await commands.updaterPolicy());
}

export async function beginUpdateCheck(
  manual: boolean,
): Promise<UpdateCheckPermit> {
  return unwrapResult(await commands.updaterBeginCheck(manual));
}

export async function setAutomaticUpdateChecks(
  enabled: boolean,
): Promise<UpdatePolicy> {
  return unwrapResult(await commands.updaterSetAutomaticChecks(enabled));
}

export async function getLinuxDesktopIntegration(): Promise<LinuxDesktopIntegration> {
  return unwrapResult(await commands.linuxDesktopIntegrationStatus());
}

export async function installLinuxDesktopIntegration(): Promise<LinuxDesktopIntegration> {
  return unwrapResult(await commands.linuxDesktopIntegrationInstall());
}

export async function removeLinuxDesktopIntegration(): Promise<LinuxDesktopIntegration> {
  return unwrapResult(await commands.linuxDesktopIntegrationRemove());
}

export async function getRecentLibraries() {
  return unwrapResult(await commands.libraryRecentRoots());
}

export async function chooseLibraryRoot(
  recent?: string,
): Promise<LibrarySummary | null> {
  const result = unwrapResult(
    await commands.libraryChooseRoot(recent ?? null, portugueseDialogs),
  );
  if (result) libraryCache.invalidate();
  return result;
}

export const libraryData = {
  missing: async (library: LibrarySummary, after: string | null) =>
    unwrapResult(
      await commands.libraryMissingTracks(
        library.libraryId,
        library.rootInstanceHash,
        after,
      ),
    ),
  reconnect: async (
    library: LibrarySummary,
    pairs: import("./types").TrackMatch[],
  ) => {
    const saved = unwrapResult(
      await commands.libraryReconnect(
        library.libraryId,
        library.rootInstanceHash,
        pairs,
      ),
    );
    libraryCache.invalidate();
    return saved;
  },
  check: async () => unwrapResult(await commands.libraryIntegrity()),
  backup: async (library: LibrarySummary) =>
    unwrapResult(
      await commands.libraryBackup(
        portugueseDialogs,
        library.libraryId,
        library.rootInstanceHash,
      ),
    ),
  select: async (library: LibrarySummary) =>
    unwrapResult(
      await commands.librarySelectBackup(
        portugueseDialogs,
        library.libraryId,
        library.rootInstanceHash,
      ),
    ),
  restore: async (token: string, confirm: boolean) => {
    const path = unwrapResult(
      await commands.libraryRestoreBackup(token, confirm),
    );
    if (path) libraryCache.invalidate();
    return path;
  },
};

export async function rebuildLibrary() {
  unwrapResult(await commands.libraryRebuild());
}

export async function getLibraryStatus(): Promise<LibrarySummary | null> {
  return unwrapResult(await commands.libraryStatus());
}

export async function getArtworkThumbnail(
  artworkKey: string,
  dimension: 64 | 128 | 256 | 512,
): Promise<string | null> {
  return unwrapResult(await commands.artworkThumbnail(artworkKey, dimension));
}

let lyricsRequestId = 0;

export async function resolveLyrics(
  trackId: string,
  allowNetwork = true,
  signal?: AbortSignal,
): Promise<LyricsResolution> {
  const id = (lyricsRequestId = (lyricsRequestId % 0xffffffff) + 1);
  const cancel = () => void commands.lyricsCancel(id).catch(() => undefined);
  signal?.throwIfAborted();
  signal?.addEventListener("abort", cancel, { once: true });
  try {
    return unwrapResult(
      await commands.lyricsResolve(trackId, allowNetwork, id),
    );
  } finally {
    signal?.removeEventListener("abort", cancel);
  }
}

export async function chooseLyricsCandidate(
  trackId: string,
  candidateId: number,
): Promise<LyricsResolution> {
  return unwrapResult(
    await commands.lyricsChooseCandidate(trackId, candidateId),
  );
}

export async function searchLyrics(
  trackId: string,
  query: LyricsSearchQuery,
): Promise<LyricsResolution> {
  return unwrapResult(await commands.lyricsSearch(trackId, query));
}

export async function setLyricsOffset(
  trackId: string,
  offsetMs: number,
): Promise<LyricsPreferenceState> {
  return unwrapResult(await commands.lyricsSetOffset(trackId, offsetMs));
}

export async function clearLyricsSelection(
  trackId: string,
): Promise<LyricsResolution> {
  return unwrapResult(await commands.lyricsClearSelection(trackId));
}

export async function getLyricsPrefetchPolicy(): Promise<LyricsPrefetchPolicy> {
  return unwrapResult(await commands.lyricsPrefetchPolicy());
}

export async function setLyricsPrefetchEnabled(
  enabled: boolean,
): Promise<LyricsPrefetchPolicy> {
  return unwrapResult(await commands.lyricsSetPrefetch(enabled));
}

export async function prefetchLyrics(trackId: string | null): Promise<boolean> {
  return unwrapResult(await commands.lyricsPrefetch(trackId));
}

export async function parseLibraryQuery(input: string): Promise<Expr> {
  return unwrapResult(await commands.queryParse(input));
}

export async function executeLibraryQuery(
  request: QueryRequest,
): Promise<QueryPage> {
  return libraryCache.read(
    queryGroup(request),
    "queryExecute:" + JSON.stringify(request),
    async () => unwrapResult(await commands.queryExecute(request)),
  );
}

export async function searchLibrary(
  request: SearchRequest,
  palette = false,
): Promise<GlobalSearchResults> {
  return libraryCache.search(palette, JSON.stringify(request), async () =>
    unwrapResult(await commands.searchGlobal(request, palette)),
  );
}

export async function listViews() {
  return unwrapResult(await commands.viewsList());
}

export async function saveView(view: ViewDefinition): Promise<ViewDefinition> {
  const next = unwrapResult(await commands.viewsSave(view));
  libraryCache.invalidate(["search"]);
  return next;
}

export async function duplicateView(
  sourceId: string,
  name: string,
): Promise<ViewDefinition> {
  const next = unwrapResult(await commands.viewsDuplicate(sourceId, name));
  libraryCache.invalidate(["search"]);
  return next;
}

export async function deleteView(id: string): Promise<void> {
  unwrapResult(await commands.viewsDelete(id));
  libraryCache.invalidate(["search"]);
}

export async function setPinnedViews(ids: string[]): Promise<string[]> {
  return unwrapResult(await commands.viewsSetPinned(ids));
}

export async function getAlbumDetail(
  albumKey: string,
): Promise<AlbumDetailDto | null> {
  return libraryCache.read(
    "tracks",
    "albumDetail:" + JSON.stringify(albumKey),
    async () => unwrapResult(await commands.albumDetail(albumKey)),
  );
}

export async function getArtistDetail(
  artistKey: string,
): Promise<ArtistDetailDto | null> {
  return libraryCache.read(
    "tracks",
    "artistDetail:" + JSON.stringify(artistKey),
    async () => unwrapResult(await commands.artistDetail(artistKey)),
  );
}

export async function listThemes(): Promise<ThemeCatalog> {
  return unwrapResult(await commands.themesList());
}

export async function getEditableTheme(id: string): Promise<EditableTheme> {
  return unwrapResult(await commands.themeGetEditable(id));
}

export async function resolveTheme(
  id: string,
  artworkKey: string | null = null,
): Promise<ResolvedTheme> {
  return unwrapResult(await commands.themeResolve(id, artworkKey));
}

export async function duplicateTheme(
  sourceId: string,
  name: string,
): Promise<ThemeSummary> {
  return unwrapResult(await commands.themeDuplicate(sourceId, name));
}

export async function saveThemeEdits(
  id: string,
  name: string,
  tokens: Record<string, ThemeTokenValue>,
): Promise<ThemeSummary> {
  return unwrapResult(await commands.themeSaveEdits(id, name, tokens));
}

export async function importTheme(
  json: string,
  replace = false,
): Promise<ThemeSummary> {
  return unwrapResult(await commands.themeImport(json, replace));
}

export async function exportTheme(id: string): Promise<string> {
  return unwrapResult(await commands.themeExport(id));
}

export async function deleteTheme(id: string): Promise<ThemeSelectionDto> {
  return unwrapResult(await commands.themeDelete(id));
}

export async function getThemeSelection(): Promise<ThemeSelectionDto> {
  return unwrapResult(await commands.themeSelection());
}

export async function setThemeSelection(
  appearance: ThemeAppearance,
  id: string,
  followSystemAppearance: boolean,
): Promise<ThemeSelectionDto> {
  return unwrapResult(
    await commands.themeSetSelection(appearance, id, followSystemAppearance),
  );
}

export function getThemeTokenRegistry(): Promise<ThemeTokenDescriptor[]> {
  return commands.themeTokenRegistry();
}

export function onLibraryScanProgress(
  handler: (event: LibraryScanEvent) => void,
): Promise<UnlistenFn> {
  return events.libraryScanProgress.listen((event) => {
    if (event.payload.progress.complete || event.payload.error)
      libraryCache.invalidate();
    handler(event.payload);
  });
}

export function onLibraryChanged(
  handler: (event: LibraryChangedEvent) => void,
): Promise<UnlistenFn> {
  return events.libraryChanged.listen((event) => {
    const { kinds } = event.payload;
    if (kinds.includes("audio")) libraryCache.invalidate();
    else if (kinds.includes("events"))
      libraryCache.invalidate(["tracks", "search"]);
    else if (
      kinds.some((k) => k === "views" || k === "playlists" || k === "workspace")
    )
      libraryCache.invalidate(["search"]);
    handler(event.payload);
  });
}

export async function getPlayerState(): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerGetState());
}

export async function playCollection(
  trackIds: string[],
  startTrackId: string,
  mode: QueueInsertMode = "replace",
  startIndex: number | null = null,
  chapters: (import("./bindings").Chapter | null)[] | null = null,
): Promise<PlayerSnapshot> {
  return unwrapResult(
    await commands.playerPlayCollection(
      trackIds,
      { trackId: startTrackId, index: startIndex, chapters },
      mode,
    ),
  );
}

export async function pausePlayback(): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerPause());
}

export async function resumePlayback(): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerResume());
}

export async function seekPlayback(
  positionMs: number,
): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerSeek(positionMs));
}

export async function nextTrack(): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerNext());
}

export async function previousTrack(): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerPrevious());
}

export async function setPlaybackVolume(volume: number): Promise<void> {
  unwrapResult(await commands.playerSetVolume(volume));
}

export async function setPlaybackShuffle(
  enabled: boolean,
): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerSetShuffle(enabled));
}

export async function setPlaybackMuted(
  muted: boolean,
): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerSetMuted(muted));
}

export async function clearUpcomingPlayback(): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerClearUpcoming());
}

export async function setPlaybackRepeat(
  repeat: RepeatMode,
): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerSetRepeat(repeat));
}

export async function reorderPlaybackQueue(
  queueId: string,
  targetIndex: number,
): Promise<PlayerSnapshot> {
  return unwrapResult(await commands.playerReorderQueue(queueId, targetIndex));
}

export async function listPlaylists(): Promise<PlaylistCatalog> {
  return unwrapResult(await commands.playlistsList());
}

export async function createPlaylist(draft: PlaylistDraft): Promise<Playlist> {
  const next = unwrapResult(await commands.playlistsCreate(draft));
  libraryCache.invalidate(["search"]);
  return next;
}

export async function updatePlaylist(playlist: Playlist): Promise<Playlist> {
  const next = unwrapResult(await commands.playlistsUpdate(playlist));
  libraryCache.invalidate(["search"]);
  return next;
}

export async function removePlaylist(id: string): Promise<void> {
  unwrapResult(await commands.playlistsDelete(id));
  libraryCache.invalidate(["search"]);
}

export async function smartPlaylistIds(id: string) {
  return unwrapResult(await commands.smartPlaylistIds(id));
}
export async function resolvePlaylist(
  id: string,
  page = 0,
): Promise<ResolvedPlaylist> {
  return unwrapResult(await commands.playlistsResolve(id, page));
}

export async function setFavorite(
  trackId: string,
  value: boolean,
): Promise<HistoryEvent> {
  const event = unwrapResult(await commands.favoriteSet(trackId, value));
  libraryCache.invalidate(["tracks", "search"]);
  window.dispatchEvent(
    new CustomEvent("basis:library-projection-changed", {
      detail: { kinds: ["events"] },
    }),
  );
  return event;
}

export function onOutputChanged(handler: () => void): Promise<UnlistenFn> {
  return events.playerOutputChanged.listen(handler);
}

export function onPlayerState(
  handler: (event: PlayerStateEvent) => void,
): Promise<UnlistenFn> {
  return events.playerState.listen((event) => handler(event.payload));
}

export function onPlayerTrackChanged(
  handler: (event: PlayerTrackChangedEvent) => void,
): Promise<UnlistenFn> {
  return events.playerTrackChanged.listen((event) => handler(event.payload));
}

export function onPlayerQueueChanged(
  handler: (event: PlayerQueueChangedEvent) => void,
): Promise<UnlistenFn> {
  return events.playerQueueChanged.listen((event) => handler(event.payload));
}

export function onPlayerError(
  handler: (event: PlayerErrorEvent) => void,
): Promise<UnlistenFn> {
  return events.playerError.listen((event) => handler(event.payload));
}

export const listening = {
  notes: async (
    trackId: string,
    changes: ListeningNotes | null = null,
    reading: Reading | null = null,
  ) => unwrapResult(await commands.listeningNotes(trackId, changes, reading)),
  lrc: async (contents: string | null = null) =>
    unwrapResult(await commands.listeningLrc(contents, portugueseDialogs)),
  parse: async (text: string) =>
    unwrapResult(await commands.listeningParse(text)),
  loop: async (queueId: string, range: [number, number] | null) =>
    unwrapResult(await commands.listeningLoop(queueId, range)),
  waveform: async (trackId: string) =>
    unwrapResult(await commands.listeningWaveform(trackId)),
  levels: async () => unwrapResult(await commands.listeningLevels()),
  display: async (floating: boolean, action: DisplayAction, top = true) =>
    unwrapResult(await commands.listeningDisplay(floating, action, top)),
};

function unwrapResult<T>(
  result:
    | {
        status: "ok";
        data: T;
      }
    | {
        status: "error";
        error: string;
      },
): T {
  if (result.status === "error") {
    throw new Error(translateError(result.error));
  }
  return result.data;
}

export const profileApi = {
  read: async (libraryId: string, rootHash: string, key: string) =>
    unwrapResult(await commands.artistProfile(libraryId, rootHash, key)),
  save: async (
    libraryId: string,
    rootHash: string,
    name: string,
    revision: string | null,
    edit: import("./bindings").ProfileEdit,
  ) =>
    unwrapResult(
      await commands.artistProfileSave(
        libraryId,
        rootHash,
        name,
        revision,
        edit,
      ),
    ),
  search: async (language: import("./bindings").WikiLanguage, name: string) =>
    unwrapResult(await commands.artistBiographies(language, name)),
  photo: async (picture: string) =>
    unwrapResult(await commands.artistPhoto(picture)),
  source: async (source: import("./bindings").ArtistSource) =>
    unwrapResult(await commands.artistSource(source)),
};

export const acousticApi = {
  settings: async (action: import("./bindings").AcoustAction) =>
    unwrapResult(await commands.acoustSettings(action)),
  identify: async (
    library: LibrarySummary,
    id: string,
    path: string,
    requestId: string,
  ) =>
    unwrapResult(
      await commands.identifyTrack(
        library.libraryId,
        library.rootInstanceHash,
        id,
        path,
        requestId,
      ),
    ),
  cancel: (requestId: string) => commands.cancelIdentification(requestId),
};

export const creditApi = {
  read: async (libraryId: string, rootHash: string, id: string) =>
    unwrapResult(await commands.creditsRead(libraryId, rootHash, id)),
  apply: async (
    library: LibrarySummary,
    id: string,
    sheet: import("./bindings").CreditSheet,
    action: import("./bindings").CreditAction,
  ) =>
    unwrapResult(
      await commands.creditsApply(
        library.libraryId,
        library.rootInstanceHash,
        id,
        sheet.path,
        sheet.revision,
        action,
      ),
    ),
  lookup: async (recording: string) =>
    unwrapResult(await commands.metadataCredits(recording)),
};

export const fieldApi = {
  list: async () => unwrapResult(await commands.fieldsList()),
  read: async (ids: string[]) => unwrapResult(await commands.fieldsRead(ids)),
  apply: async (
    library: import("./types").LibrarySummary,
    ids: string[],
    revision: string | null,
    action: import("./bindings").FieldAction,
  ) => {
    const next = unwrapResult(
      await commands.fieldsApply(
        library.libraryId,
        library.rootInstanceHash,
        ids,
        revision,
        action,
      ),
    );
    libraryCache.invalidate();
    return next;
  },
};

export const metadataApi = {
  editions: async (album: string, artist: string) =>
    unwrapResult(await commands.metadataEditions(album, artist)),
  edition: async (release: string) =>
    unwrapResult(await commands.metadataEdition(release)),
  artwork: async (release: string) =>
    unwrapResult(await commands.metadataArtwork(release)),
  picture: async (release: string, image: string, size: number) =>
    unwrapResult(await commands.metadataPicture(release, image, size)),
  lookup: async (query: import("./bindings").MetadataQuery, refresh = false) =>
    unwrapResult(await commands.metadataLookup(query, refresh)),
  lookupCover: async (release: string) =>
    unwrapResult(await commands.metadataLookupCover(release)),
  read: async (ids: string[]) => unwrapResult(await commands.metadataRead(ids)),
  cover: async () =>
    unwrapResult(await commands.metadataCover(portugueseDialogs)),
  save: async (
    rows: import("./bindings").EditedTrack[],
    revision: string | null,
    undo = false,
  ) => {
    const result = unwrapResult(
      await commands.metadataApply(
        rows.map(({ id, changes }) => ({ id, changes })),
        revision,
        undo,
      ),
    );
    libraryCache.invalidate();
    return result;
  },
};

export async function setLyricSources(
  sources: import("./bindings").LyricSources,
) {
  return unwrapResult(await commands.lyricsSources(sources));
}
export async function findLocalLyrics(
  query: string,
  after: string | null,
  embedded: boolean,
) {
  return unwrapResult(await commands.lyricsFindLocal(query, after, embedded));
}
export async function previewLyrics(id: number) {
  return unwrapResult(await commands.lyricsPreview(id));
}

export async function integrationAction(
  request: import("./bindings").IntegrationAction,
) {
  return unwrapResult(await commands.integrationsAction(request));
}

export async function playbackDetails(id: string) {
  return unwrapResult(await commands.playerAudioDetails(id));
}

export async function playerAnalyzeGain(
  libraryId: string,
  rootHash: string,
  action: import("./bindings").GainAction,
) {
  return unwrapResult(
    await commands.playerAnalyzeGain(libraryId, rootHash, action),
  );
}

export async function playerSound(settings: import("./bindings").Sound | null) {
  return unwrapResult(await commands.playerSound(settings));
}

export async function exchangePlaylist(id: string) {
  return unwrapResult(await commands.playlistExchange(id, portugueseDialogs));
}
export async function previewImport() {
  return unwrapResult(await commands.previewImport(portugueseDialogs));
}
export async function finishImport(token: string, index: number | null) {
  const id = unwrapResult(await commands.finishImport(token, index));
  if (id) libraryCache.invalidate(["search"]);
  return id;
}
export async function copyPlaylist(
  id: string,
  action: import("./bindings").CopyAction,
) {
  return unwrapResult(
    await commands.playlistCopy(id, action, portugueseDialogs),
  );
}
export async function choosePlaylistTrack() {
  return unwrapResult(await commands.playlistRelink(portugueseDialogs));
}
export async function changeQueue(action: import("./bindings").QueueAction) {
  return unwrapResult(await commands.playerQueueAction(action));
}

export async function openDropTarget() {
  return unwrapResult(await commands.desktopDropTarget());
}
