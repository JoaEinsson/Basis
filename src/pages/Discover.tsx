import { useEffect, useState } from "react";
import { ListPlus, Play, Plus } from "lucide-react";
import { message, tr } from "../lib/i18n";
import { getDiscovery, setFavorite } from "../lib/tauri";
import type { Mix } from "../lib/bindings";
import type { TrackDto } from "../lib/types";
import { PlaylistPicker } from "../components/playlists/PlaylistPicker";
import { TrackList } from "../components/library/TrackList";
import { AlbumGrid } from "../components/library/AlbumGrid";
import { usePlayer } from "../components/player/PlayerContext";
import {
  Button,
  IconButton,
  LocalErrorState,
  Skeleton,
} from "../components/ui";

export const mixNames: Record<Mix, string> = {
  daily: tr("Daily mix"),
  rediscover: tr("Rediscover"),
  bSide: tr("B-sides"),
  season: tr("Around this time"),
  albums: tr("Full albums"),
};
const empty: Record<Mix, string> = {
  daily: tr("No tracks for this mix yet."),
  rediscover: tr("No older favorites to revisit yet."),
  bSide: tr("No deep cuts from your favorite artists yet."),
  season: tr("No plays in this month of past years."),
  albums: tr("No albums with multiple tracks."),
};

export function Discover({ mix }: { mix: Mix }) {
  const player = usePlayer();
  const [data, setData] = useState<Awaited<ReturnType<typeof getDiscovery>>>();
  const [failure, setFailure] = useState(false);
  const [revision, refresh] = useState(0);
  const [saving, setSaving] = useState<TrackDto[]>();
  useEffect(() => {
    let active = true;
    const update = (e: Event) => {
      const kinds = (e as CustomEvent<{ kinds?: string[] }>).detail?.kinds;
      if (!kinds || kinds.some((k) => k !== "events")) refresh((r) => r + 1);
    };
    window.addEventListener("basis:library-projection-changed", update);
    setFailure(false);
    void getDiscovery(mix)
      .then((result) => {
        if (active) setData(result);
      })
      .catch(() => {
        if (active) setFailure(true);
      });
    return () => {
      active = false;
      window.removeEventListener("basis:library-projection-changed", update);
    };
  }, [mix, revision]);
  const tracks = data?.tracks ?? [];
  const ids = tracks.map((t) => t.id);
  const play = (track: TrackDto, append = false) =>
    player.playCollection(ids, track.id, append ? "append" : "replace");
  const favorite = async (track: TrackDto, value: boolean) => {
    try {
      await setFavorite(track.id, value);
      setData(
        (current) =>
          current && {
            ...current,
            tracks: current.tracks.map((t) =>
              t.id === track.id ? { ...t, favorite: value } : t,
            ),
          },
      );
    } catch {
      setFailure(true);
    }
  };
  return (
    <section className="home-section mix-result" aria-labelledby="mix-title">
      <div className="section-heading">
        <h2 className="sr-only" id="mix-title">
          {mixNames[mix]}
        </h2>
        {!!tracks.length && !failure && (
          <div className="page-actions">
            <Button variant="primary" onClick={() => void play(tracks[0])}>
              <Play size={16} />
              {tr("Play mix")}
            </Button>
            <IconButton
              aria-label={tr("Add to queue")}
              title={tr("Add to queue")}
              onClick={() => void play(tracks[0], true)}
            >
              <ListPlus size={18} />
            </IconButton>
            <IconButton
              aria-label={tr("Add to playlist")}
              title={tr("Add to playlist")}
              onClick={() => setSaving(tracks)}
            >
              <Plus size={18} />
            </IconButton>
          </div>
        )}
      </div>
      {failure ? (
        <LocalErrorState
          title={tr("Could not load this mix")}
          onRetry={() => refresh((r) => r + 1)}
        >
          {null}
        </LocalErrorState>
      ) : !data ? (
        <Skeleton label={message("Loading {0}", mixNames[mix])} />
      ) : data.albums.length ? (
        <AlbumGrid albums={data.albums} />
      ) : tracks.length ? (
        <TrackList
          tracks={tracks}
          playingTrackId={player.snapshot?.currentTrack?.track.id}
          playing={player.snapshot?.status === "playing"}
          onPlayTrack={(t) => void play(t)}
          onPlayNext={(t) => void player.playCollection([t.id], t.id, "next")}
          onAddToQueue={(t) =>
            void player.playCollection([t.id], t.id, "append")
          }
          onFavorite={(t, value) => void favorite(t, value)}
          onAddToPlaylist={(t) => setSaving([t])}
        />
      ) : (
        <p className="quiet-inline-state">{empty[mix]}</p>
      )}
      {saving && (
        <PlaylistPicker tracks={saving} onClose={() => setSaving(undefined)} />
      )}
    </section>
  );
}
