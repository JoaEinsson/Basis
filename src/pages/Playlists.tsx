import { AddTracksDialog } from "../components/playlists/AddTracksDialog";
import {
  ImportPlaylist,
  ExportPlaylist,
} from "../components/playlists/Transfer";
import { message } from "../lib/i18n";
import { fieldKeys, customLabel } from "../lib/customFields";
import { useCustomFields } from "../components/shell/LibraryContext";
import { tr } from "../lib/i18n";
import { playlistWindow, queueLimit } from "../lib/playlistPlayback";
import {
  PlaylistRules,
  rulesFrom,
  type Rules,
} from "../components/library/RuleBuilder";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowDown,
  SlidersHorizontal,
  ArrowUp,
  CircleAlert,
  GripVertical,
  Pencil,
  Plus,
  Trash2,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import {
  displayTrackTitle,
  formatDuration,
} from "../components/library/format";
import { PlayingWave } from "../components/player/PlayingWave";
import type { PlayerQueueItem } from "../lib/bindings";
import { TrackList } from "../components/library/TrackList";
import {
  itemFromTrack,
  PlaylistPicker,
} from "../components/playlists/PlaylistPicker";
import { usePlayer } from "../components/player/PlayerContext";
import {
  Button,
  Dialog,
  DialogActions,
  DragHandle,
  EmptyState,
  EntityRow,
  InlineStatus,
} from "../components/ui";
import {
  createPlaylist,
  choosePlaylistTrack,
  listPlaylists,
  parseLibraryQuery,
  removePlaylist,
  resolvePlaylist,
  smartPlaylistIds,
  setFavorite,
  updatePlaylist,
} from "../lib/tauri";
import type {
  Playlist,
  QueryField,
  ResolvedPlaylist,
  ResolvedPlaylistItem,
  TrackDto,
} from "../lib/types";

export function Playlists() {
  const { playlistId } = useParams();
  return playlistId ? (
    <PlaylistDetail key={playlistId} id={playlistId} />
  ) : (
    <PlaylistIndex />
  );
}

function PlaylistIndex() {
  const [folder, setFolder] = useState("");
  const [notice, setNotice] = useState("");
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  const [warnings, setWarnings] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [portableRevision, setPortableRevision] = useState(0);

  useEffect(() => {
    const reload = () => setPortableRevision((revision) => revision + 1);
    window.addEventListener("basis:playlists-changed", reload);
    return () => window.removeEventListener("basis:playlists-changed", reload);
  }, []);

  async function refresh() {
    const catalog = await listPlaylists();
    setPlaylists(catalog.playlists);
    setWarnings(catalog.warnings);
  }

  useEffect(() => {
    let active = true;
    void listPlaylists()
      .then((catalog) => {
        if (!active) return;
        setPlaylists(catalog.playlists);
        setWarnings(catalog.warnings);
      })
      .catch((cause: unknown) => {
        if (active) {
          setError(
            cause instanceof Error
              ? cause.message
              : tr("Playlists could not load."),
          );
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [portableRevision]);

  return (
    <section className="page playlists-page" aria-labelledby="playlists-title">
      <div className="page-heading">
        <div>
          <h1 id="playlists-title">{tr("Playlists")}</h1>
        </div>
        <div className="page-actions">
          <ImportPlaylist
            onError={(e) => {
              setNotice("");
              setError(e);
            }}
            onImport={async (skipped) => {
              await refresh();
              setFolder("");
              setNotice(
                skipped
                  ? message("Imported · {0} unavailable", skipped)
                  : tr("Imported"),
              );
            }}
          />
          <Button variant="primary" onClick={() => setCreating(true)}>
            <Plus aria-hidden="true" size={16} /> {tr("New playlist")}
          </Button>
        </div>
      </div>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {warnings.length > 0 && (
        <details className="portable-warnings">
          <summary>
            {warnings.length}{" "}
            {tr(
              warnings.length === 1
                ? "unavailable playlist file"
                : "unavailable playlist files",
            )}
          </summary>
          <ul>
            {warnings.map((warning) => (
              <li key={warning}>{warning}</li>
            ))}
          </ul>
        </details>
      )}
      {loading && <p className="loading-state">{tr("Loading playlists…")}</p>}
      {!loading && playlists.length === 0 && (
        <EmptyState title={tr("No playlists yet")} />
      )}
      {notice && <p role="status">{notice}</p>}
      {playlists.some((p) => p.folder) && (
        <select
          aria-label={tr("Playlist folder")}
          value={folder}
          onChange={(e) => setFolder(e.target.value)}
        >
          <option value="">{tr("All folders")}</option>
          {[
            ...new Set(
              playlists.map((p) => p.folder).filter((f): f is string => !!f),
            ),
          ]
            .sort()
            .map((f) => (
              <option value={f} key={f}>
                {f}
              </option>
            ))}
        </select>
      )}
      <div className="playlist-index-list">
        {playlists
          .filter((p) => !folder || p.folder === folder)
          .map((playlist) => (
            <Link key={playlist.id} to={`/playlists/${playlist.id}`}>
              <span>
                <span className="entity-title">{playlist.name}</span>
                <span className="entity-subtitle">
                  {playlist.type === "static"
                    ? message("{0} tracks", playlist.items.length)
                    : tr("Smart playlist")}
                </span>
              </span>
              <span className="playlist-type-badge">
                {playlist.folder ??
                  (playlist.type === "static" ? tr("Static") : tr("Smart"))}
              </span>
            </Link>
          ))}
      </div>
      {creating && (
        <CreatePlaylistDialog
          onClose={() => setCreating(false)}
          onCreated={() => {
            setCreating(false);
            void refresh();
          }}
        />
      )}
    </section>
  );
}

function CreatePlaylistDialog({
  onClose,
  onCreated,
}: {
  onClose: () => void;
  onCreated: () => void;
}) {
  const [name, setName] = useState("");
  const [type, setType] = useState<"static" | "smart">("static");
  const [advanced, setAdvanced] = useState(false);
  const [query, setQuery] = useState("");
  const [rules, setRules] = useState<Rules>(rulesFrom());
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function save() {
    const trimmed = name.trim();
    if (!trimmed) return;
    setSaving(true);
    setError(null);
    try {
      if (type === "static") {
        await createPlaylist({ type, name: trimmed, items: [] });
      } else {
        await createPlaylist({
          type,
          name: trimmed,
          query: advanced ? await parseLibraryQuery(query) : rules,
          sort: [{ field: "title", direction: "asc" }],
        });
      }
      onCreated();
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tr("The playlist could not be created."),
      );
    } finally {
      setSaving(false);
    }
  }

  return (
    <Dialog
      className="small-dialog playlist-form"
      step={type === "smart" && advanced ? "advanced" : type}
      ariaLabelledBy="new-playlist-title"
      dismissible={!saving}
      onClose={onClose}
    >
      <form
        className="ui-dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <div data-dialog-content className="dialog-fields">
          <h2 id="new-playlist-title">{tr("New playlist")}</h2>
          <label>
            {tr("Name")}
            <input
              autoFocus
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
          <label>
            {tr("Type")}
            <select
              value={type}
              onChange={(event) =>
                setType(event.target.value as "static" | "smart")
              }
            >
              <option value="static">{tr("Static")}</option>
              <option value="smart">{tr("Smart")}</option>
            </select>
          </label>
          {type === "smart" && (
            <RuleMode advanced={advanced} change={setAdvanced} />
          )}
          {type === "smart" && !advanced && (
            <PlaylistRules rules={rules} change={setRules} />
          )}
          {type === "smart" && advanced && (
            <label>
              {tr("Query")}
              <input
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="genre:Country favorite:true"
              />
            </label>
          )}
          {error && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
        </div>
        <DialogActions>
          <button type="button" onClick={onClose} disabled={saving}>
            {tr("Cancel")}
          </button>
          <button
            className="primary-action"
            type="submit"
            disabled={
              saving ||
              !name.trim() ||
              (type === "smart" &&
                (advanced ? !query.trim() : !rules.items.length))
            }
          >
            {saving ? tr("Creating…") : tr("Create")}
          </button>
        </DialogActions>
      </form>
    </Dialog>
  );
}

function RuleMode({
  advanced,
  change,
}: {
  advanced: boolean;
  change: (advanced: boolean) => void;
}) {
  return (
    <div
      className="rule-mode"
      role="group"
      aria-label={tr("Playlist criteria")}
    >
      {[false, true].map((mode) => (
        <Button
          key={String(mode)}
          size="compact"
          variant="text"
          aria-pressed={mode === advanced}
          onClick={() => change(mode)}
        >
          {mode ? tr("Advanced query") : tr("Rules")}
        </Button>
      ))}
    </div>
  );
}

function PlaylistDetail({ id }: { id: string }) {
  const defs = useCustomFields();
  const navigate = useNavigate();
  const player = usePlayer();
  const [page, setPage] = useState(0);
  const [resolved, setResolved] = useState<ResolvedPlaylist | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState<Rules | null>(null);
  const [advanced, setAdvanced] = useState(false);
  const [queryText, setQueryText] = useState("");
  const [renaming, setRenaming] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [portableRevision, setPortableRevision] = useState(0);

  useEffect(() => {
    const reload = () => setPortableRevision((revision) => revision + 1);
    window.addEventListener("basis:playlists-changed", reload);
    return () => window.removeEventListener("basis:playlists-changed", reload);
  }, []);

  const smart = resolved?.playlist.type === "smart";
  useEffect(() => {
    if (!smart) return;
    const reload = () => setPortableRevision((rev) => rev + 1);
    window.addEventListener("basis:library-projection-changed", reload);
    return () =>
      window.removeEventListener("basis:library-projection-changed", reload);
  }, [smart]);

  useEffect(() => {
    let active = true;
    void resolvePlaylist(id, page)
      .then((next) => {
        if (!active) return;
        if (page > 0 && !next.items.length) {
          setPage(0);
          return;
        }
        setResolved(next);
      })
      .catch((cause: unknown) => {
        if (active) {
          setResolved(null);
          setError(
            cause instanceof Error
              ? cause.message
              : tr("Playlist could not load."),
          );
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [id, portableRevision, page]);

  async function savePlaylist(playlist: Playlist) {
    setSaving(true);
    setError(null);
    try {
      const saved = await updatePlaylist(playlist);
      setResolved((current) =>
        current ? { ...current, playlist: saved } : null,
      );
      setPage(0);
      setPortableRevision((rev) => rev + 1);
      return true;
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tr("Playlist could not be saved."),
      );
      return false;
    } finally {
      setSaving(false);
    }
  }

  async function deleteCurrent() {
    if (!resolved) return;
    setSaving(true);
    setError(null);
    try {
      await removePlaylist(resolved.playlist.id);
      navigate("/playlists", { replace: true });
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tr("Playlist could not be deleted."),
      );
      setDeleting(false);
    } finally {
      setSaving(false);
    }
  }

  async function playAll(start?: string, row?: number) {
    if (!resolved) return;
    try {
      if (resolved.playlist.type === "static") {
        const window = playlistWindow(resolved.items, row);
        if (!window) return;
        const played = await player.playCollection(
          window.ids,
          window.ids[window.startIndex],
          "replace",
          window.startIndex,
          window.chapters,
        );
        if (played && row === undefined) navigate("/now-playing");
        return;
      }
      const ids =
        !resolved.page_only && (page > 0 || resolved.has_more)
          ? await smartPlaylistIds(id)
          : resolved.items.flatMap((item) =>
              item.track ? [item.track.id] : [],
            );
      if (!ids.length || (start && !ids.includes(start))) {
        setPortableRevision((r) => r + 1);
        return;
      }
      if (await player.playCollection(ids, start ?? ids[0]))
        navigate("/now-playing");
    } catch (cause) {
      setError(
        cause instanceof Error ? cause.message : tr("Could not play playlist."),
      );
    }
  }

  if (loading) {
    return <p className="page loading-state">{tr("Loading playlist…")}</p>;
  }
  if (!resolved) {
    return (
      <section className="page quiet-state" role="alert">
        <h1>{tr("Playlist unavailable")}</h1>
        <p>{error ?? tr("This playlist is missing or invalid.")}</p>
      </section>
    );
  }
  const playlist = resolved.playlist;
  const largeStatic =
    playlist.type === "static" &&
    resolved.items.filter((item) => item.track).length > queueLimit;
  return (
    <section className="page playlist-detail" aria-labelledby="playlist-title">
      <div className="page-heading">
        <div>
          <p className="sr-only">
            {playlist.type === "static"
              ? tr("Static playlist")
              : tr("Smart playlist")}
          </p>
          <h1 id="playlist-title">{playlist.name}</h1>
        </div>
        <div className="page-actions">
          {(playlist.type === "smart" ||
            !playlist.items.some((i) => i.cue_ms != null)) && (
            <ExportPlaylist key={id} id={id} />
          )}
          <Button onClick={() => setRenaming(true)}>
            <Pencil aria-hidden="true" size={16} /> {tr("Rename")}
          </Button>
          <Button
            variant="primary"
            disabled={!resolved.items.some((item) => item.track)}
            onClick={() => void playAll()}
          >
            {largeStatic
              ? tr("Play first 10,000")
              : resolved.page_only
                ? tr("Play page")
                : tr("Play")}
          </Button>
          <Button
            variant="destructive"
            className="danger-action"
            onClick={() => setDeleting(true)}
          >
            <Trash2 aria-hidden="true" size={16} /> {tr("Delete")}
          </Button>
        </div>
      </div>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {playlist.type === "static" ? (
        <StaticPlaylistEditor
          current={player.snapshot?.currentTrack}
          playing={player.snapshot?.status === "playing"}
          resolved={resolved}
          saving={saving}
          onSave={savePlaylist}
          onPlay={(row) => void playAll(undefined, row)}
        />
      ) : (
        <>
          <details className="rule-options">
            <summary>
              <SlidersHorizontal size={15} />
              {tr("Rules and sorting")}
            </summary>
            <form
              className="smart-playlist-editor"
              onSubmit={(event) => {
                event.preventDefault();
                void (
                  advanced
                    ? parseLibraryQuery(queryText)
                    : Promise.resolve(draft ?? playlist.query)
                )
                  .then(async (query) => {
                    if (await savePlaylist({ ...playlist, query })) {
                      setDraft(null);
                      setQueryText("");
                      setAdvanced(false);
                    }
                  })
                  .catch((cause: unknown) =>
                    setError(
                      cause instanceof Error
                        ? cause.message
                        : tr("Query is invalid."),
                    ),
                  );
              }}
            >
              <RuleMode advanced={advanced} change={setAdvanced} />
              {!advanced && (
                <PlaylistRules
                  rules={draft ?? rulesFrom(playlist.query)}
                  change={setDraft}
                />
              )}
              {draft && !advanced && (
                <button type="button" onClick={() => setDraft(null)}>
                  {tr("Cancel changes")}
                </button>
              )}
              {advanced && (
                <label>
                  {tr("Replace query")}
                  <input
                    value={queryText}
                    onChange={(event) => setQueryText(event.target.value)}
                    placeholder="artist:Name year:>=2020"
                  />
                </label>
              )}
              <label>
                {tr("Sort")}
                <select
                  value={playlist.sort[0]?.field ?? "title"}
                  onChange={(event) =>
                    void savePlaylist({
                      ...playlist,
                      sort: [
                        {
                          field: event.target.value as QueryField,
                          direction: playlist.sort[0]?.direction ?? "asc",
                        },
                      ],
                    })
                  }
                >
                  <option value="title">{tr("title")}</option>
                  <option value="artist">{tr("artist")}</option>
                  <option value="album">{tr("album")}</option>
                  <option value="lastPlayed">{tr("last played")}</option>
                  <option value="playCount">{tr("play count")}</option>
                  {fieldKeys(defs).map((f) => (
                    <option key={f} value={f}>
                      {customLabel(f, defs)}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="submit"
                className="primary-action"
                disabled={
                  saving ||
                  (advanced ? !queryText.trim() : !draft?.items.length)
                }
              >
                {tr("Apply query")}
              </button>
            </form>
          </details>
          {(page > 0 || resolved.has_more) && (
            <div className="page-actions">
              <Button
                disabled={!page}
                onClick={() => {
                  setLoading(true);
                  setPage(page - 1);
                }}
              >
                {tr("Previous")}
              </Button>
              <span>
                {tr("Page")} {page + 1}
              </span>
              <Button
                disabled={!resolved.has_more}
                onClick={() => {
                  setLoading(true);
                  setPage(page + 1);
                }}
              >
                {tr("Next")}
              </Button>
            </div>
          )}
          <SmartPlaylistTracks
            key={page}
            items={resolved.items}
            onPlay={(track) => void playAll(track.id)}
          />
        </>
      )}
      {renaming && (
        <RenamePlaylistDialog
          name={playlist.name}
          folder={playlist.folder ?? ""}
          saving={saving}
          onClose={() => setRenaming(false)}
          onSave={async (name, folder) => {
            const saved = await savePlaylist({
              ...playlist,
              name,
              folder: folder || undefined,
            });
            if (saved) setRenaming(false);
          }}
        />
      )}
      {deleting && (
        <Dialog
          className="small-dialog"
          ariaLabelledBy="delete-playlist-title"
          dismissible={!saving}
          onClose={() => setDeleting(false)}
        >
          <div className="ui-dialog-form">
            <h2 id="delete-playlist-title">{tr("Delete playlist?")}</h2>
            <p>
              “{playlist.name}
              {tr(
                "” will be removed from this library. Music files are never deleted.",
              )}
            </p>
            <DialogActions>
              <Button disabled={saving} onClick={() => setDeleting(false)}>
                {tr("Cancel")}
              </Button>
              <Button
                variant="destructive"
                disabled={saving}
                onClick={() => void deleteCurrent()}
              >
                {saving ? tr("Deleting…") : tr("Delete playlist")}
              </Button>
            </DialogActions>
          </div>
        </Dialog>
      )}
    </section>
  );
}

function RenamePlaylistDialog({
  name: initialName,
  folder: initialFolder,
  saving,
  onClose,
  onSave,
}: {
  name: string;
  saving: boolean;
  onClose: () => void;
  folder: string;
  onSave: (name: string, folder: string) => Promise<void>;
}) {
  const [name, setName] = useState(initialName);
  const [folder, setFolder] = useState(initialFolder);
  const changed =
    folder.trim() !== initialFolder || name.trim() !== initialName;
  const trimmed = name.trim();
  return (
    <Dialog
      className="small-dialog"
      ariaLabelledBy="rename-playlist-title"
      dismissible={!saving}
      onClose={onClose}
    >
      <form
        className="ui-dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (trimmed && changed) void onSave(trimmed, folder.trim());
        }}
      >
        <h2 id="rename-playlist-title">{tr("Rename playlist")}</h2>
        <label>
          {tr("Name")}
          <input
            autoFocus
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        <label>
          {tr("Folder")}
          <input
            value={folder}
            maxLength={128}
            onChange={(e) => setFolder(e.target.value)}
          />
        </label>
        <DialogActions>
          <Button onClick={onClose} disabled={saving}>
            {tr("Cancel")}
          </Button>
          <Button
            variant="primary"
            type="submit"
            disabled={saving || !trimmed || !changed}
          >
            {saving ? tr("Saving…") : tr("Save")}
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
}

export function StaticPlaylistEditor({
  current,
  playing = false,
  resolved,
  saving,
  onSave,
  onPlay,
}: {
  current?: PlayerQueueItem | null;
  playing?: boolean;
  resolved: ResolvedPlaylist;
  saving: boolean;
  onSave: (playlist: Playlist) => Promise<boolean | void>;
  onPlay: (row: number) => void;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const dragIndexRef = useRef<number | null>(null);
  const [draggingIndex, setDraggingIndex] = useState<number | null>(null);
  const [dropIndex, setDropIndex] = useState<number | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const [adding, setAdding] = useState(false);
  const [linkIndex, setLinkIndex] = useState<number | null>(null);
  const [relinkError, setRelinkError] = useState("");
  const [removingIndex, setRemovingIndex] = useState<number | null>(null);
  const virtualizer = useVirtualizer({
    count: resolved.items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 62,
    overscan: 10,
  });
  const candidate = resolved.playlist;
  if (candidate.type !== "static") return null;
  const playlist = candidate;

  function reorder(from: number, to: number) {
    if (from === to || to < 0 || to >= playlist.items.length) return;
    const moved = staticPlaylistItemPresentation(resolved.items[from]).title;
    setAnnouncement(
      message("Moved {0} to playlist position {1}.", moved, to + 1),
    );
    void onSave({
      ...playlist,
      items: reorderPlaylistItems(playlist.items, from, to),
    });
  }

  function addDroppedTrack(event: React.DragEvent) {
    event.preventDefault();
    const source = event.dataTransfer.getData("application/x-basis-track");
    if (!source) return;
    try {
      const track = JSON.parse(source) as Partial<TrackDto>;
      if (typeof track.id !== "string" || typeof track.relPath !== "string")
        return;
      void onSave({
        ...playlist,
        items: [...playlist.items, itemFromTrack(track as TrackDto)],
      });
    } catch {
      return;
    }
  }

  return (
    <>
      {relinkError && <p role="alert">{relinkError}</p>}
      <div className="playlist-add">
        {!playlist.items.length && <h2>{tr("This playlist is empty")}</h2>}
        <Button
          variant={playlist.items.length ? "default" : "primary"}
          onClick={() => setAdding(true)}
          disabled={saving}
        >
          <Plus size={16} />
          {tr("Add tracks")}
        </Button>
      </div>
      {adding && (
        <AddTracksDialog
          onClose={() => setAdding(false)}
          onAdd={(tracks) =>
            onSave({
              ...playlist,
              items: [...playlist.items, ...tracks.map(itemFromTrack)],
            })
          }
        />
      )}
      <p className="sr-only" aria-live="polite">
        {announcement}
      </p>
      <div
        className="playlist-track-viewport"
        ref={scrollRef}
        onDragOver={(event) => event.preventDefault()}
        onDrop={addDroppedTrack}
      >
        <div
          className="playlist-track-virtual"
          style={{ height: virtualizer.getTotalSize() }}
        >
          {virtualizer.getVirtualItems().map((row) => {
            const resolvedItem = resolved.items[row.index];
            const presentation = staticPlaylistItemPresentation(resolvedItem);
            const active =
              current &&
              current.track.id === resolvedItem.track?.id &&
              (resolvedItem.item.cue_ms == null ||
                resolvedItem.item.cue_ms === current.chapter?.startMs);
            return (
              <EntityRow
                className="playlist-track-row"
                key={`${resolvedItem.item.path}:${row.index}`}
                data-missing={!resolvedItem.track || undefined}
                data-drop-target={dropIndex === row.index || undefined}
                data-dragging={draggingIndex === row.index || undefined}
                onDragOver={(event) => {
                  event.preventDefault();
                  const sourceIndex =
                    dragIndexRef.current ??
                    readPlaylistDragIndex(event.dataTransfer);
                  event.dataTransfer.dropEffect =
                    sourceIndex === null ? "copy" : "move";
                  setDropIndex(row.index);
                }}
                onDrop={(event) => {
                  event.preventDefault();
                  event.stopPropagation();
                  const sourceIndex =
                    readPlaylistDragIndex(event.dataTransfer) ??
                    dragIndexRef.current;
                  if (sourceIndex !== null) {
                    reorder(sourceIndex, row.index);
                    dragIndexRef.current = null;
                    setDraggingIndex(null);
                  } else {
                    addDroppedTrack(event);
                  }
                  setDropIndex(null);
                }}
                style={{
                  height: row.size,
                  transform: `translateY(${row.start}px)`,
                }}
              >
                <DragHandle
                  className="playlist-drag-handle"
                  draggable={!saving}
                  aria-label={message(
                    "Drag {0} to reorder",
                    presentation.title,
                  )}
                  disabled={saving}
                  onDragStart={(event) => {
                    dragIndexRef.current = row.index;
                    setDraggingIndex(row.index);
                    event.dataTransfer.effectAllowed = "move";
                    event.dataTransfer.setData(
                      "application/x-basis-playlist-index",
                      String(row.index),
                    );
                    event.dataTransfer.setData(
                      "text/plain",
                      presentation.title,
                    );
                  }}
                  onDragEnd={() => {
                    dragIndexRef.current = null;
                    setDraggingIndex(null);
                    setDropIndex(null);
                  }}
                >
                  <GripVertical aria-hidden="true" size={16} />
                </DragHandle>
                <button
                  type="button"
                  className="playlist-track-main"
                  disabled={!resolvedItem.track}
                  onClick={() => resolvedItem.track && onPlay(row.index)}
                >
                  <span className="entity-title">
                    {active && <PlayingWave active={playing} />}
                    {presentation.title}
                  </span>
                  <span className="entity-subtitle">
                    {presentation.subtitle}
                  </span>
                </button>
                <div className="playlist-row-actions">
                  {!resolvedItem.track && (
                    <button
                      disabled={saving}
                      onClick={() => {
                        setRelinkError("");
                        void choosePlaylistTrack()
                          .then((next) => {
                            if (!next) return;
                            const items = [...playlist.items];
                            items[row.index] = {
                              ...next,
                              cue_ms: items[row.index].cue_ms,
                              cue_end_ms: items[row.index].cue_end_ms,
                              hint:
                                items[row.index].cue_ms != null
                                  ? {
                                      ...next.hint,
                                      title: items[row.index].hint.title,
                                    }
                                  : next.hint,
                            };
                            return onSave({ ...playlist, items });
                          })
                          .catch((e) => setRelinkError(String(e)));
                      }}
                    >
                      {tr("Locate")}
                    </button>
                  )}
                  {!resolvedItem.track && resolvedItem.suggested_path && (
                    <button
                      type="button"
                      disabled={saving}
                      onClick={() => setLinkIndex(row.index)}
                    >
                      {tr("Relink")}
                    </button>
                  )}
                  {!resolvedItem.track && !resolvedItem.suggested_path && (
                    <InlineStatus tone="error">
                      <CircleAlert aria-hidden="true" size={14} />{" "}
                      {tr("Missing")}
                    </InlineStatus>
                  )}
                  <button
                    type="button"
                    aria-label={tr("Move up")}
                    disabled={row.index === 0 || saving}
                    onClick={() => reorder(row.index, row.index - 1)}
                  >
                    <ArrowUp aria-hidden="true" size={15} />
                  </button>
                  <button
                    type="button"
                    aria-label={tr("Move down")}
                    disabled={row.index + 1 === playlist.items.length || saving}
                    onClick={() => reorder(row.index, row.index + 1)}
                  >
                    <ArrowDown aria-hidden="true" size={15} />
                  </button>
                  <button
                    type="button"
                    aria-label={tr("Remove from playlist")}
                    disabled={saving}
                    onClick={() => setRemovingIndex(row.index)}
                  >
                    <Trash2 aria-hidden="true" size={15} />
                  </button>
                </div>
              </EntityRow>
            );
          })}
        </div>
      </div>
      {linkIndex !== null && resolved.items[linkIndex]?.suggested_path && (
        <Dialog
          ariaLabel={tr("Relink")}
          className="small-dialog"
          onClose={() => setLinkIndex(null)}
          dismissible={!saving}
        >
          <h2>{tr("Relink")}</h2>
          <p>{playlist.items[linkIndex].path}</p>
          <strong>{resolved.items[linkIndex].suggested_path}</strong>
          <DialogActions>
            <Button
              variant="text"
              disabled={saving}
              onClick={() => setLinkIndex(null)}
            >
              {tr("Cancel")}
            </Button>
            <Button
              variant="primary"
              disabled={saving}
              onClick={async () => {
                const path = resolved.items[linkIndex].suggested_path;
                if (!path) return;
                const items = [...playlist.items];
                items[linkIndex] = { ...items[linkIndex], path };
                setLinkIndex(null);
                await onSave({ ...playlist, items });
              }}
            >
              {tr("Relink")}
            </Button>
          </DialogActions>
        </Dialog>
      )}
      {removingIndex !== null && playlist.items[removingIndex] && (
        <Dialog
          className="small-dialog"
          ariaLabelledBy="remove-playlist-track-title"
          dismissible={!saving}
          onClose={() => setRemovingIndex(null)}
        >
          <div className="ui-dialog-form">
            <h2 id="remove-playlist-track-title">
              {tr("Remove from playlist?")}
            </h2>
            <p>
              “
              {
                staticPlaylistItemPresentation(resolved.items[removingIndex])
                  .title
              }
              {tr(
                "” will leave this playlist. The music file stays untouched.",
              )}
            </p>
            <DialogActions>
              <Button disabled={saving} onClick={() => setRemovingIndex(null)}>
                {tr("Cancel")}
              </Button>
              <Button
                variant="destructive"
                disabled={saving}
                onClick={() => {
                  const index = removingIndex;
                  setRemovingIndex(null);
                  void onSave({
                    ...playlist,
                    items: playlist.items.filter(
                      (_, itemIndex) => itemIndex !== index,
                    ),
                  });
                }}
              >
                {tr("Remove track")}
              </Button>
            </DialogActions>
          </div>
        </Dialog>
      )}
    </>
  );
}

export function staticPlaylistItemPresentation(
  resolvedItem: ResolvedPlaylistItem,
): { title: string; subtitle: string } {
  if (resolvedItem.track) {
    return {
      title:
        resolvedItem.item.cue_ms != null && resolvedItem.item.hint.title
          ? resolvedItem.item.hint.title
          : displayTrackTitle(
              resolvedItem.track.title,
              resolvedItem.track.relPath,
            ),
      subtitle:
        (resolvedItem.item.cue_ms != null
          ? formatDuration(resolvedItem.item.cue_ms) +
            " – " +
            formatDuration(
              resolvedItem.item.cue_end_ms ?? resolvedItem.track.durationMs,
            ) +
            " · "
          : "") + (resolvedItem.track.artist ?? tr("Unknown artist")),
    };
  }

  return {
    title: resolvedItem.item.hint.title?.trim() || tr("Missing track"),
    subtitle: resolvedItem.item.hint.artist?.trim() || resolvedItem.item.path,
  };
}

export function reorderPlaylistItems<T>(items: T[], from: number, to: number) {
  const reordered = [...items];
  const [moved] = reordered.splice(from, 1);
  reordered.splice(to, 0, moved);
  return reordered;
}

export function readPlaylistDragIndex(
  dataTransfer: Pick<DataTransfer, "getData">,
): number | null {
  const source = dataTransfer.getData("application/x-basis-playlist-index");
  if (!/^\d+$/.test(source)) return null;
  const index = Number(source);
  return Number.isSafeInteger(index) ? index : null;
}

function SmartPlaylistTracks({
  items,
  onPlay,
}: {
  items: ResolvedPlaylistItem[];
  onPlay: (track: TrackDto) => void;
}) {
  const player = usePlayer();
  const [playlistTracks, setPlaylistTracks] = useState<TrackDto[] | null>(null);
  const tracks = items.flatMap((item) => (item.track ? [item.track] : []));
  if (tracks.length === 0) {
    return (
      <EmptyState title={tr("No matches")}>
        {tr("This smart playlist does not match any indexed tracks.")}
      </EmptyState>
    );
  }
  return (
    <>
      <TrackList
        tracks={tracks}
        playingTrackId={player.snapshot?.currentTrack?.track.id}
        playing={player.snapshot?.status === "playing"}
        onPlayTrack={onPlay}
        onPlayNext={(track) =>
          void player.playCollection([track.id], track.id, "next")
        }
        onAddToQueue={(track) =>
          void player.playCollection([track.id], track.id, "append")
        }
        onAddToPlaylist={(track) => setPlaylistTracks([track])}
        onFavorite={(track, value) => void setFavorite(track.id, value)}
      />
      {playlistTracks && (
        <PlaylistPicker
          tracks={playlistTracks}
          onClose={() => setPlaylistTracks(null)}
        />
      )}
    </>
  );
}
