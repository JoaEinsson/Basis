import { SelectionActions } from "../components/library/SelectionActions";
import { message } from "../lib/i18n";
import { tr } from "../lib/i18n";
import { openEditor } from "../lib/metadata";
import { ArrowLeft, Pencil, Play, Shuffle } from "lucide-react";
import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { ArtworkPlaceholder } from "../components/library/ArtworkPlaceholder";
import { formatDuration } from "../components/library/format";
import { TrackList } from "../components/library/TrackList";
import { PlaylistPicker } from "../components/playlists/PlaylistPicker";
import { usePlayer } from "../components/player/PlayerContext";
import { EmptyState, LocalErrorState, Skeleton } from "../components/ui";
import { getAlbumDetail, setFavorite } from "../lib/tauri";
import type { AlbumDetailDto, TrackDto } from "../lib/types";

export function AlbumDetail() {
  const { albumKey = "" } = useParams();
  const navigate = useNavigate();
  const player = usePlayer();
  const [detail, setDetail] = useState<AlbumDetailDto | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [playlistTracks, setPlaylistTracks] = useState<TrackDto[] | null>(null);
  const [selection, setSelection] = useState<string[]>([]);
  const [actionError, setActionError] = useState("");
  const [libraryRevision, setLibraryRevision] = useState(0);

  useEffect(() => {
    setActionError("");
    setSelection([]);
  }, [albumKey]);
  useEffect(() => {
    const reload = () => setLibraryRevision((revision) => revision + 1);
    window.addEventListener("basis:library-projection-changed", reload);
    return () =>
      window.removeEventListener("basis:library-projection-changed", reload);
  }, []);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(null);
    void getAlbumDetail(albumKey)
      .then((next) => {
        if (active) {
          setDetail(next);
          const available = new Set(next?.tracks.map((t) => t.id));
          setSelection((prev) => prev.filter((id) => available.has(id)));
        }
      })
      .catch((cause: unknown) => {
        if (active) {
          setError(
            cause instanceof Error
              ? cause.message
              : tr("Album could not be loaded."),
          );
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [albumKey, libraryRevision]);

  if (loading && detail?.album.albumKey !== albumKey) {
    return (
      <section
        className="page detail-loading-state"
        aria-label={tr("Loading album")}
      >
        <Skeleton label={tr("Loading album artwork")} />
        <Skeleton label={tr("Loading album details")} />
        <Skeleton label={tr("Loading album tracks")} />
      </section>
    );
  }
  if (error || detail === null) {
    return (
      <section className="page">
        <LocalErrorState
          title={tr("Album unavailable")}
          onRetry={() => setLibraryRevision((revision) => revision + 1)}
        >
          <p>{error ?? tr("This album is no longer in the index.")}</p>
        </LocalErrorState>
      </section>
    );
  }

  const selected = new Set(selection);
  return (
    <article className="page detail-page">
      <button
        className="back-context"
        type="button"
        onClick={() => navigate(-1)}
      >
        <ArrowLeft aria-hidden="true" size={17} /> {tr("Back")}
      </button>
      <header className="album-header">
        <ArtworkPlaceholder
          className="detail-artwork"
          dimension={512}
          title={detail.album.title}
          artworkKey={detail.album.artworkKey}
          seed={detail.album.albumKey}
        />
        <div>
          <h1>{detail.album.title}</h1>
          <p className="detail-artist">{detail.album.albumArtist}</p>
          <p className="detail-metadata">
            {[
              detail.album.year,
              message(
                detail.album.trackCount === 1 ? "{0} track" : "{0} tracks",
                detail.album.trackCount,
              ),
              formatDuration(detail.album.durationMs),
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
          <div className="detail-actions">
            <button
              className="primary-action"
              type="button"
              disabled={detail.tracks.length === 0}
              onClick={() => void startAlbum(detail.tracks[0]?.id)}
            >
              <Play aria-hidden="true" size={17} /> {tr("Play")}
            </button>
            <button
              type="button"
              disabled={detail.tracks.length === 0}
              onClick={() => void startAlbum(detail.tracks[0]?.id, true)}
            >
              <Shuffle aria-hidden="true" size={17} /> {tr("Shuffle")}
            </button>
            <button
              type="button"
              disabled={!detail.tracks.length}
              onClick={() => openEditor(detail.tracks.map((t) => t.id))}
            >
              <Pencil aria-hidden="true" size={16} /> {tr("Edit album")}
            </button>
          </div>
          {actionError && (
            <p role="alert" className="inline-error">
              {actionError}
            </p>
          )}
          {player.error && (
            <p className="inline-error" role="status">
              {player.error}
            </p>
          )}
        </div>
      </header>
      <section className="detail-section" aria-labelledby="album-tracks">
        <h2 id="album-tracks">{tr("Tracks")}</h2>
        {detail.tracks.length > 0 ? (
          <>
            <SelectionActions
              tracks={detail.tracks.filter((t) => selected.has(t.id))}
              clear={() => setSelection([])}
              addToPlaylist={setPlaylistTracks}
              favorite={async (targets, value) => {
                setActionError("");
                try {
                  for (const t of targets)
                    if (t.favorite !== value) await setFavorite(t.id, value);
                } catch (e) {
                  setActionError(String(e));
                }
              }}
            />
            <TrackList
              key={albumKey}
              selectedIds={selection}
              onSelectionChange={setSelection}
              showDiscs
              albumArtist={detail.album.albumArtist}
              tracks={detail.tracks}
              playingTrackId={player.snapshot?.currentTrack?.track.id}
              onPlayTrack={(track) => void startAlbum(track.id)}
              onPlayNext={(track) =>
                void player.playCollection([track.id], track.id, "next")
              }
              onAddToQueue={(track) =>
                void player.playCollection([track.id], track.id, "append")
              }
              onAddToPlaylist={(track) => setPlaylistTracks([track])}
              onFavorite={(track, value) => void setFavorite(track.id, value)}
            />
          </>
        ) : (
          <EmptyState title={tr("No tracks")}>
            <p>{tr("This album has no indexed tracks.")}</p>
          </EmptyState>
        )}
      </section>
      {playlistTracks && (
        <PlaylistPicker
          tracks={playlistTracks}
          onClose={() => setPlaylistTracks(null)}
        />
      )}
    </article>
  );

  async function startAlbum(startTrackId?: string, shuffle = false) {
    if (!startTrackId || !detail) return;
    if (shuffle) await player.setShuffle(true);
    const started = await player.playCollection(
      detail.tracks.map((track) => track.id),
      startTrackId,
      "replace",
    );
    if (started) navigate("/now-playing");
  }
}
