import { message } from "../lib/i18n";
import { tr, viewTitle } from "../lib/i18n";
import { useEffect, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { Discover, mixNames } from "./Discover";
import type { Mix } from "../lib/bindings";
import { AlbumGrid } from "../components/library/AlbumGrid";
import { RecentFolders } from "../components/library/RecentFolders";
import { TrackList } from "../components/library/TrackList";
import { PlaylistPicker } from "../components/playlists/PlaylistPicker";
import { usePlayer } from "../components/player/PlayerContext";
import { useLibraryContext } from "../components/shell/LibraryContext";
import { LocalErrorState, Skeleton } from "../components/ui";
import { executeLibraryQuery, setFavorite } from "../lib/tauri";
import type { AlbumDto, TrackDto, ViewDefinition } from "../lib/types";

const HOME_SECTION_IDS = [
  "builtin:recently-added",
  "builtin:recently-played",
  "builtin:favorites",
];

export function Home() {
  const { library, views, chooseLibrary, choosingLibrary, recentLibraries } =
    useLibraryContext();
  const [revision, setRevision] = useState(0);
  const [params, setParams] = useSearchParams();
  const mix = params.get("mix") as Mix | null;
  const selected = mix && Object.hasOwn(mixNames, mix) ? mix : null;

  useEffect(() => {
    const refresh = () => setRevision((value) => value + 1);
    window.addEventListener("basis:library-projection-changed", refresh);
    return () =>
      window.removeEventListener("basis:library-projection-changed", refresh);
  }, []);

  if (library === null) {
    return (
      <section className="page quiet-state">
        <p className="page-kicker">{tr("Home")}</p>
        <h1>
          {recentLibraries?.length
            ? tr("Music folder unavailable")
            : tr("Your library starts with a folder.")}
        </h1>
        <RecentFolders />
        <button
          type="button"
          disabled={choosingLibrary}
          onClick={() => void chooseLibrary()}
        >
          {choosingLibrary ? tr("Opening…") : tr("Add music folder")}
        </button>
      </section>
    );
  }

  const sections = HOME_SECTION_IDS.map((id) =>
    views.find((view) => view.id === id),
  ).filter((view): view is ViewDefinition => view !== undefined);

  return (
    <section className="page home-page" aria-labelledby="home-title">
      <h1 id="home-title" className="sr-only">
        {tr("Home")}
      </h1>
      <nav className="mix-nav" aria-label={tr("Discover")}>
        <button aria-pressed={!selected} onClick={() => setParams({})}>
          {tr("Overview")}
        </button>
        <select
          aria-label={tr("Discover")}
          value={selected ?? ""}
          onChange={(e) =>
            setParams(e.target.value ? { mix: e.target.value } : {})
          }
        >
          <option value="" disabled>
            {tr("Discover")}
          </option>
          {(Object.keys(mixNames) as Mix[]).map((key) => (
            <option key={key} value={key}>
              {mixNames[key]}
            </option>
          ))}
        </select>
      </nav>
      {selected ? (
        <Discover key={library.rootInstanceHash + selected} mix={selected} />
      ) : (
        sections.map((view) => (
          <HomeSection
            key={library.rootInstanceHash + view.id}
            view={view}
            revision={revision}
          />
        ))
      )}
    </section>
  );
}

function HomeSection({
  view,
  revision,
}: {
  view: ViewDefinition;
  revision: number;
}) {
  const player = usePlayer();
  const navigate = useNavigate();
  const recentAlbums = view.id === "builtin:recently-added";
  const [albums, setAlbums] = useState<AlbumDto[]>([]);
  const [tracks, setTracks] = useState<TrackDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [playlistTracks, setPlaylistTracks] = useState<TrackDto[] | null>(null);
  const [retryRevision, setRetryRevision] = useState(0);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(null);
    void executeLibraryQuery({
      entity: recentAlbums ? "album" : view.entity,
      query: view.query,
      sort: view.sort,
      page: 0,
      pageSize: recentAlbums ? 6 : 5,
    })
      .then((page) => {
        if (!active) return;
        const { items } = page;
        setAlbums(items.kind === "albums" ? items.items : []);
        setTracks(items.kind === "tracks" ? items.items : []);
      })
      .catch((cause: unknown) => {
        if (active) {
          setError(
            cause instanceof Error
              ? cause.message
              : message("{0} could not load.", viewTitle(view)),
          );
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [retryRevision, revision, view, recentAlbums]);

  async function play(track: TrackDto) {
    const started = await player.playCollection(
      tracks.map((item) => item.id),
      track.id,
    );
    if (started) navigate("/now-playing");
  }

  return (
    <section className="home-section" aria-labelledby={`home-${view.id}`}>
      <div className="section-heading">
        <h2 id={`home-${view.id}`}>{viewTitle(view)}</h2>
        <button
          type="button"
          className="text-action"
          onClick={() => navigate(`/views/${encodeURIComponent(view.id)}`)}
        >
          {tr("View all")}
        </button>
      </div>
      {loading && tracks.length === 0 && albums.length === 0 && (
        <div className="home-section-loading">
          <Skeleton label={message("Loading {0}", viewTitle(view))} />
          <Skeleton label={message("Loading {0}", viewTitle(view))} />
          <Skeleton label={message("Loading {0}", viewTitle(view))} />
        </div>
      )}
      {error && (
        <LocalErrorState
          title={message("{0} could not be loaded", viewTitle(view))}
          onRetry={() => setRetryRevision((value) => value + 1)}
        >
          <p>{error}</p>
        </LocalErrorState>
      )}
      {!loading && !error && tracks.length === 0 && albums.length === 0 && (
        <p className="quiet-inline-state">
          {recentAlbums
            ? tr("No albums yet")
            : view.id === "builtin:favorites"
              ? tr("No favorites yet")
              : tr("No recent plays")}
        </p>
      )}
      {albums.length > 0 && <AlbumGrid albums={albums} />}
      {tracks.length > 0 && (
        <TrackList
          tracks={tracks}
          density="comfortable"
          playingTrackId={player.snapshot?.currentTrack?.track.id}
          playing={player.snapshot?.status === "playing"}
          onPlayTrack={(track) => void play(track)}
          onPlayNext={(track) =>
            void player.playCollection([track.id], track.id, "next")
          }
          onAddToQueue={(track) =>
            void player.playCollection([track.id], track.id, "append")
          }
          onAddToPlaylist={(track) => setPlaylistTracks([track])}
          onFavorite={(track, value) => void setFavorite(track.id, value)}
        />
      )}
      {playlistTracks && (
        <PlaylistPicker
          tracks={playlistTracks}
          onClose={() => setPlaylistTracks(null)}
        />
      )}
    </section>
  );
}
