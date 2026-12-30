import { message } from "../../lib/i18n";
import { tr } from "../../lib/i18n";
import { useEffect, useState } from "react";
import { createPlaylist, listPlaylists, updatePlaylist } from "../../lib/tauri";
import type { Playlist, StaticPlaylistItem, TrackDto } from "../../lib/types";
import { Dialog, DialogActions } from "../ui";

type PlaylistPickerProps = {
  tracks: TrackDto[];
  chapters?: (import("../../lib/bindings").Chapter | null)[];
  onClose: () => void;
  createOnly?: boolean;
};

export function PlaylistPicker({
  tracks,
  chapters,
  onClose,
  createOnly = false,
}: PlaylistPickerProps) {
  const entries = () =>
    tracks.map((track, index) => {
      const chapter = chapters?.[index];
      const item = itemFromTrack(track);
      return chapter
        ? { ...item, cue_ms: chapter.startMs, cue_end_ms: chapter.endMs }
        : item;
    });
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  const [name, setName] = useState("");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (createOnly) {
      setLoading(false);
      return;
    }
    let active = true;
    void listPlaylists()
      .then((catalog) => {
        if (active) setPlaylists(catalog.playlists);
      })
      .catch((cause: unknown) => {
        if (active) {
          setError(
            cause instanceof Error
              ? cause.message
              : tr("Playlists could not be loaded."),
          );
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [createOnly]);

  async function addTo(playlist: Playlist) {
    if (playlist.type !== "static") return;
    setSaving(true);
    setError(null);
    try {
      await updatePlaylist({
        ...playlist,
        items: [...playlist.items, ...entries()],
      });
      onClose();
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tr("Tracks could not be added to the playlist."),
      );
    } finally {
      setSaving(false);
    }
  }

  async function createStatic() {
    const trimmed = name.trim();
    if (!trimmed) return;
    setSaving(true);
    setError(null);
    try {
      await createPlaylist({
        type: "static",
        name: trimmed,
        items: entries(),
      });
      window.dispatchEvent(new Event("basis:playlists-changed"));
      onClose();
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

  const staticPlaylists = playlists.filter(
    (playlist) => playlist.type === "static",
  );
  return (
    <Dialog
      className="small-dialog playlist-picker"
      ariaLabelledBy="playlist-picker-title"
      dismissible={!saving}
      onClose={onClose}
    >
      <h2 id="playlist-picker-title">
        {createOnly
          ? tr("Save queue as playlist")
          : message(
              "Add {0} to playlist",
              tracks.length === 1
                ? tr("track")
                : message("{0} tracks", tracks.length),
            )}
      </h2>
      {!createOnly &&
        (loading ? (
          <p className="loading-state">{tr("Loading playlists…")}</p>
        ) : (
          <div className="playlist-picker-list">
            {staticPlaylists.map((playlist) => (
              <button
                type="button"
                key={playlist.id}
                disabled={saving}
                onClick={() => void addTo(playlist)}
              >
                <span>{playlist.name}</span>
                <small>
                  {playlist.items.length} {tr("tracks")}
                </small>
              </button>
            ))}
            {staticPlaylists.length === 0 && (
              <p>
                {tr("No static playlists yet. Create the first one below.")}
              </p>
            )}
          </div>
        ))}
      <form
        className="playlist-create-inline"
        onSubmit={(event) => {
          event.preventDefault();
          void createStatic();
        }}
      >
        <label>
          {tr("New static playlist")}
          <input
            value={name}
            maxLength={512}
            onChange={(event) => setName(event.target.value)}
            placeholder={tr("Playlist name")}
          />
        </label>
        <button
          className="primary-action"
          type="submit"
          disabled={saving || !name.trim()}
        >
          {createOnly ? tr("Save playlist") : tr("Create and add")}
        </button>
      </form>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      <DialogActions>
        <button type="button" disabled={saving} onClick={onClose}>
          {tr("Cancel")}
        </button>
      </DialogActions>
    </Dialog>
  );
}

export function itemFromTrack(track: TrackDto): StaticPlaylistItem {
  return {
    path: track.relPath,
    hint: {
      title: track.title,
      artist: track.artist,
      album: track.album,
      duration_ms: track.durationMs,
      disc_no: track.discNo,
      track_no: track.trackNo,
    },
  };
}
