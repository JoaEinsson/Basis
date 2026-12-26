import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  Captions,
  X,
  EyeOff,
  LocateFixed,
  Minus,
  Music2,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
} from "lucide-react";
import { useNavigate } from "react-router-dom";
import { ArtworkPlaceholder } from "../components/library/ArtworkPlaceholder";
import { displayTrackTitle } from "../components/library/format";
import { useDesktop } from "../components/desktop/DesktopContext";
import {
  usePlayer,
  useProgress,
  useWindowVisible,
} from "../components/player/PlayerContext";
import { Button, Dialog, IconButton, InlineStatus } from "../components/ui";
import {
  chooseLyricsCandidate,
  clearLyricsSelection,
  resolveLyrics,
  searchLyrics,
  setLyricsOffset,
} from "../lib/tauri";
import type {
  LyricsCandidate,
  LyricsResolution,
  LyricsSearchQuery,
} from "../lib/types";

export function NowPlaying() {
  const navigate = useNavigate();
  const player = usePlayer();
  const mini = useDesktop()?.state.mini;
  const visible = useWindowVisible() && !mini;
  const { snapshot } = player;
  const track = snapshot?.currentTrack?.track;
  const [resolution, setResolution] = useState<LyricsResolution | null>(null);
  const [lyricsError, setLyricsError] = useState<string | null>(null);
  const [loadingLyrics, setLoadingLyrics] = useState(false);
  const [requestVersion, setRequestVersion] = useState(0);
  const [manualResults, setManualResults] = useState<LyricsResolution | null>(
    null,
  );
  const [searchOpen, setSearchOpen] = useState(false);
  const [lyricsActionBusy, setLyricsActionBusy] = useState(false);
  const [lyricsActionError, setLyricsActionError] = useState<string | null>(
    null,
  );
  const [following, setFollowing] = useState(true);
  const [lyricsVisible, setLyricsVisible] = useState(readLyricsPreference);
  const lineRefs = useRef(new Map<number, HTMLButtonElement>());
  const lyricsPane = useRef<HTMLElement>(null);
  useEffect(() => {
    const dismiss = (event: Event) => {
      const pane = lyricsPane.current;
      if (
        pane?.dataset.toolsVisible === "touch" &&
        !pane.contains(event.target as Node)
      ) {
        pane.removeAttribute("data-tools-visible");
      }
    };
    document.addEventListener("pointerdown", dismiss, true);
    document.addEventListener("focusin", dismiss, true);
    return () => {
      document.removeEventListener("pointerdown", dismiss, true);
      document.removeEventListener("focusin", dismiss, true);
    };
  }, []);
  const visibilityControl = useRef<HTMLButtonElement>(null);
  const restoreVisibilityFocus = useRef(false);
  const lyricsScrollRef = useRef<HTMLDivElement>(null);
  const trackSectionRef = useRef<HTMLElement>(null);
  const artworkPositionRef = useRef<DOMRect | null>(null);
  const artworkTrackIdRef = useRef<string | null>(null);
  const artworkAnimationRef = useRef<Animation | null>(null);

  useEffect(() => {
    const reload = (event: Event) => {
      const paths = (event as CustomEvent<{ changedPaths?: string[] }>).detail
        ?.changedPaths;
      if (paths?.length && track) {
        const lrc = track.relPath.replace(/\.[^./]+$/, ".lrc");
        if (
          !paths.some(
            (path) =>
              path === lrc ||
              path === ".musiclib/lyrics/" + lrc ||
              path ===
                ".musiclib/lyrics/preferences/" + track.relPath + ".json" ||
              path === ".musiclib/lyrics",
          )
        )
          return;
      }
      setRequestVersion((version) => version + 1);
    };
    window.addEventListener("basis:lyrics-changed", reload);
    return () => window.removeEventListener("basis:lyrics-changed", reload);
  }, [track]);

  const resolvedKey = useRef<string | null>(null);
  useEffect(() => {
    if (!track) {
      resolvedKey.current = null;
      setResolution(null);
      setLyricsError(null);
      setLoadingLyrics(false);
      return;
    }
    const key = track.id + ":" + requestVersion;
    if (resolvedKey.current === key) return;
    resolvedKey.current = null;
    if (!visible || !lyricsVisible) {
      setResolution(null);
      setLoadingLyrics(false);
      setLyricsError(null);
      setManualResults(null);
      setSearchOpen(false);
      return;
    }
    let active = true;
    setLoadingLyrics(true);
    setLyricsError(null);
    setResolution(null);
    setManualResults(null);
    setSearchOpen(false);
    setLyricsActionError(null);
    setFollowing(true);
    const request = new AbortController();
    void resolveLyrics(track.id, true, request.signal)
      .then((next) => {
        if (active) {
          resolvedKey.current = key;
          setResolution(next);
        }
      })
      .catch((cause: unknown) => {
        if (active) setLyricsError(messageFrom(cause));
      })
      .finally(() => {
        if (active) setLoadingLyrics(false);
      });
    return () => {
      active = false;
      request.abort();
    };
  }, [requestVersion, track?.id, visible, lyricsVisible]);

  const activeLine = useProgress(visible && lyricsVisible, (ms) => {
    const lines = resolution?.document?.lines ?? [];
    const position = ms - (resolution?.offsetMs ?? 0);
    let low = 0,
      high = lines.length;
    while (low < high) {
      const mid = (low + high) >>> 1;
      if (lines[mid].timestampMs <= position) low = mid + 1;
      else high = mid;
    }
    return low - 1;
  });

  const instrumental = resolution?.document?.instrumental === true;
  const showLyrics = lyricsVisible && !instrumental;
  const trackId = track?.id ?? null;
  const requestTrack = useRef(trackId);
  useLayoutEffect(() => {
    requestTrack.current = trackId;
    setLyricsActionBusy(false);
    return () => {
      requestTrack.current = null;
    };
  }, [trackId]);

  useLayoutEffect(() => {
    if (restoreVisibilityFocus.current) {
      restoreVisibilityFocus.current = false;
      visibilityControl.current?.focus({ preventScroll: true });
    }
  }, [showLyrics]);

  useLayoutEffect(() => {
    if (!visible) return;
    const viewport = lyricsScrollRef.current;
    if (
      loadingLyrics ||
      !following ||
      !showLyrics ||
      !viewport ||
      !resolution?.document?.synced
    )
      return;
    const line = lineRefs.current.get(Math.max(0, activeLine));
    if (!line) return;
    // Only move the lyric viewport. The line's offset parent can be a different container.
    const center = (smooth: boolean) => {
      if (!viewport.clientHeight) return;
      const bounds = line.getBoundingClientRect();
      const top =
        viewport.scrollTop +
        bounds.top -
        viewport.getBoundingClientRect().top -
        Math.max(0, (viewport.clientHeight - bounds.height) / 2);
      const reduced =
        document.documentElement.dataset.themeReducedMotion === "true" ||
        window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
      viewport.scrollTo?.({
        top: Math.max(0, top),
        behavior: smooth && !reduced ? "smooth" : "auto",
      });
    };
    // Avoid traversing the whole song on mount, a long seek or a layout change.
    const bounds = line.getBoundingClientRect();
    const region = viewport.getBoundingClientRect();
    center(bounds.bottom >= region.top && bounds.top <= region.bottom);
    if (typeof ResizeObserver === "undefined") return;
    let width = viewport.clientWidth,
      height = viewport.clientHeight,
      offset = line.offsetTop,
      lineHeight = line.offsetHeight;
    const observer = new ResizeObserver(() => {
      if (
        width === viewport.clientWidth &&
        height === viewport.clientHeight &&
        offset === line.offsetTop &&
        lineHeight === line.offsetHeight
      )
        return;
      width = viewport.clientWidth;
      height = viewport.clientHeight;
      offset = line.offsetTop;
      lineHeight = line.offsetHeight;
      center(false);
    });
    observer.observe(viewport);
    observer.observe(line);
    if (line.parentElement) observer.observe(line.parentElement);
    return () => observer.disconnect();
  }, [
    visible,
    activeLine,
    following,
    loadingLyrics,
    showLyrics,
    resolution?.document,
    resolution?.offsetMs,
  ]);

  useLayoutEffect(() => {
    const section = trackSectionRef.current;
    const artwork = section?.querySelector<HTMLElement>(".now-playing-artwork");
    if (!section || !artwork || !trackId) return;

    const nextPosition = artwork.getBoundingClientRect();
    const previousPosition = artworkPositionRef.current;
    artworkPositionRef.current = nextPosition;

    if (artworkTrackIdRef.current !== trackId) {
      artworkTrackIdRef.current = trackId;
      return;
    }
    if (!previousPosition || typeof section.animate !== "function") return;

    const deltaX = previousPosition.left - nextPosition.left;
    const deltaY = previousPosition.top - nextPosition.top;
    if (Math.abs(deltaX) < 0.5 && Math.abs(deltaY) < 0.5) return;
    if (
      document.documentElement.dataset.themeReducedMotion === "true" ||
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
    ) {
      return;
    }

    artworkAnimationRef.current?.cancel();
    const rootStyle = getComputedStyle(document.documentElement);
    const animation = section.animate(
      [
        { transform: `translate(${deltaX}px, ${deltaY}px)` },
        { transform: "translate(0, 0)" },
      ],
      {
        duration: cssDurationMs(
          rootStyle.getPropertyValue("--mv-motion-shared-artwork"),
          320,
        ),
        easing:
          rootStyle.getPropertyValue("--mv-motion-easing-spring-soft").trim() ||
          "ease",
      },
    );
    artworkAnimationRef.current = animation;
    animation.addEventListener(
      "finish",
      () => {
        if (artworkAnimationRef.current === animation) {
          artworkAnimationRef.current = null;
        }
      },
      { once: true },
    );
  }, [showLyrics, trackId]);

  if (!snapshot || !track) {
    return (
      <section className="page quiet-state">
        <h1>Nothing playing</h1>
        <p>Start a track from an album, search result, or View.</p>
        <button type="button" onClick={() => navigate(-1)}>
          <ArrowLeft aria-hidden="true" size={17} /> Back
        </button>
      </section>
    );
  }

  const title = displayTrackTitle(track.title, track.relPath);
  const setManualLyricsVisibility = (visible: boolean) => {
    restoreVisibilityFocus.current =
      visibilityControl.current?.matches(":focus-visible") ?? false;
    setLyricsVisible(visible);
    writeLyricsPreference(visible);
  };
  const chooseCandidate = async (candidateId: number) => {
    setLyricsActionBusy(true);
    setLyricsActionError(null);
    try {
      const next = await chooseLyricsCandidate(track.id, candidateId);
      if (requestTrack.current !== track.id) return;
      setResolution(next);
      setManualResults(null);
      setSearchOpen(false);
      setFollowing(true);
    } catch (cause) {
      if (requestTrack.current === track.id)
        setLyricsActionError(messageFrom(cause));
    } finally {
      if (requestTrack.current === track.id) setLyricsActionBusy(false);
    }
  };
  const changeOffset = async (offsetMs: number) => {
    setLyricsActionBusy(true);
    setLyricsActionError(null);
    try {
      const preference = await setLyricsOffset(track.id, offsetMs);
      if (requestTrack.current !== track.id) return;
      setResolution((current) =>
        current
          ? {
              ...current,
              offsetMs: preference.offsetMs,
              selection: preference.selection,
            }
          : current,
      );
      setFollowing(true);
    } catch (cause) {
      if (requestTrack.current === track.id)
        setLyricsActionError(messageFrom(cause));
    } finally {
      if (requestTrack.current === track.id) setLyricsActionBusy(false);
    }
  };
  const resetSelection = async () => {
    setLyricsActionBusy(true);
    setLyricsActionError(null);
    try {
      const next = await clearLyricsSelection(track.id);
      if (requestTrack.current !== track.id) return;
      setResolution(next);
      setManualResults(null);
      setFollowing(true);
    } catch (cause) {
      if (requestTrack.current === track.id)
        setLyricsActionError(messageFrom(cause));
    } finally {
      if (requestTrack.current === track.id) setLyricsActionBusy(false);
    }
  };

  return (
    <article className="page now-playing-view">
      <div className="now-playing-toolbar">
        <Button
          className="back-context"
          variant="text"
          onClick={() => navigate(-1)}
        >
          <ArrowLeft aria-hidden="true" size={17} /> Back
        </Button>
        {(player.error || snapshot.error) && (
          <InlineStatus tone="error">
            {player.error ?? snapshot.error}
          </InlineStatus>
        )}
        {!player.error && !snapshot.error && snapshot.status === "loading" && (
          <InlineStatus>Loading track…</InlineStatus>
        )}
        {instrumental ? (
          <Button
            className="lyrics-visibility-toggle"
            disabled
            aria-label="Lyrics unavailable for instrumental track"
          >
            <Music2 aria-hidden="true" size={16} /> Instrumental
          </Button>
        ) : (
          !showLyrics && (
            <IconButton
              className="lyrics-visibility-toggle"
              variant="text"
              ref={visibilityControl}
              title="Show lyrics"
              aria-label="Show lyrics"
              aria-expanded={false}
              onClick={() => {
                setFollowing(true);
                setManualLyricsVisibility(true);
              }}
            >
              <Captions aria-hidden="true" size={22} />
            </IconButton>
          )
        )}
      </div>
      <div
        className="now-playing-layout"
        data-artwork-only={!showLyrics || undefined}
      >
        <section
          key={track.id}
          ref={trackSectionRef}
          className="now-playing-track"
          aria-labelledby="now-playing-title"
        >
          <ArtworkPlaceholder
            priority
            className="now-playing-artwork"
            dimension={512}
            title={title}
            artworkKey={track.artworkKey}
            seed={track.relPath}
          />
          <div
            className="now-playing-metadata"
            title={snapshot.outputDevice ?? undefined}
          >
            <h1 id="now-playing-title" title={title}>
              {title}
            </h1>
            <p>{track.artist ?? "Unknown artist"}</p>
            <p>{track.album ?? "Unknown album"}</p>
            {snapshot.outputDevice && <small>{snapshot.outputDevice}</small>}
          </div>
        </section>
        {showLyrics && (
          <section
            id="now-playing-lyrics"
            className="lyrics-pane"
            ref={lyricsPane}
            onPointerEnter={(e) =>
              e.currentTarget.setAttribute("data-tools-visible", e.pointerType)
            }
            onPointerDown={(e) =>
              e.currentTarget.setAttribute("data-tools-visible", e.pointerType)
            }
            onPointerLeave={(e) => {
              if (e.pointerType !== "touch")
                e.currentTarget.removeAttribute("data-tools-visible");
            }}
            onPointerCancel={(e) =>
              e.currentTarget.removeAttribute("data-tools-visible")
            }
            aria-labelledby="lyrics-title"
          >
            <h2 className="sr-only" id="lyrics-title">
              Lyrics
            </h2>
            <div className="lyrics-tools">
              <IconButton
                aria-label="Hide lyrics"
                aria-expanded={true}
                aria-controls="now-playing-lyrics"
                ref={visibilityControl}
                title="Hide lyrics"
                onClick={() => setManualLyricsVisibility(false)}
              >
                <EyeOff size={18} />
              </IconButton>
              <IconButton
                aria-label="Find lyrics"
                title="Find lyrics"
                aria-haspopup="dialog"
                onClick={() => {
                  setSearchOpen(true);
                  setManualResults(null);
                  setLyricsActionError(null);
                }}
              >
                <Search size={18} />
              </IconButton>
              {!following && resolution?.document?.synced && (
                <IconButton
                  aria-label="Resume follow"
                  title="Resume follow"
                  onClick={() => setFollowing(true)}
                >
                  <LocateFixed size={18} />
                </IconButton>
              )}
              {resolution?.selection && (
                <IconButton
                  aria-label="Use automatic match"
                  title="Use automatic match"
                  disabled={lyricsActionBusy}
                  onClick={() => void resetSelection()}
                >
                  <RotateCcw size={18} />
                </IconButton>
              )}
              {resolution?.document?.synced && (
                <LyricsOffsetControls
                  offsetMs={resolution.offsetMs ?? 0}
                  busy={lyricsActionBusy}
                  onChange={(offset) => void changeOffset(offset)}
                />
              )}
            </div>
            {resolution?.selection && (
              <span className="sr-only">
                Selected LRCLIB match: {resolution.selection.trackName} ·{" "}
                {resolution.selection.artistName}
              </span>
            )}
            {searchOpen && (
              <Dialog
                ariaLabel="Find lyrics"
                className="lyrics-search-dialog"
                origin="center"
                onClose={() => {
                  setSearchOpen(false);
                  setLyricsActionError(null);
                }}
              >
                <div className="section-heading">
                  <h2>Find lyrics</h2>
                  <IconButton
                    aria-label="Close lyrics search"
                    onClick={() => {
                      setSearchOpen(false);
                      setLyricsActionError(null);
                    }}
                  >
                    <X size={18} />
                  </IconButton>
                </div>
                <LyricsSearchForm
                  trackName={track.title ?? title}
                  artistName={track.artist ?? ""}
                  albumName={track.album ?? ""}
                  durationSeconds={
                    track.durationMs ? track.durationMs / 1000 : null
                  }
                  busy={lyricsActionBusy}
                  onSearch={async (query) => {
                    setLyricsActionBusy(true);
                    setLyricsActionError(null);
                    try {
                      const result = await searchLyrics(track.id, query);
                      if (requestTrack.current === track.id)
                        setManualResults(result);
                    } catch (cause) {
                      if (requestTrack.current === track.id)
                        setLyricsActionError(messageFrom(cause));
                    } finally {
                      if (requestTrack.current === track.id)
                        setLyricsActionBusy(false);
                    }
                  }}
                />
                {manualResults && (
                  <div className="lyrics-manual-results">
                    {manualResults.candidates.length ? (
                      <LyricsCandidates
                        candidates={manualResults.candidates}
                        message={manualResults.message}
                        disabled={lyricsActionBusy}
                        onChoose={(candidateId) =>
                          void chooseCandidate(candidateId)
                        }
                      />
                    ) : (
                      <LyricsQuietState
                        message={manualResults.message ?? "No results found"}
                      />
                    )}
                  </div>
                )}

                {lyricsActionError && (
                  <p className="inline-error" role="alert">
                    {lyricsActionError}
                  </p>
                )}
              </Dialog>
            )}
            {!searchOpen && lyricsActionError && (
              <p className="inline-error lyrics-action-error" role="alert">
                {lyricsActionError}
              </p>
            )}
            <div
              className="lyrics-scroll"
              ref={lyricsScrollRef}
              onWheel={(event) => {
                if (event.deltaY) setFollowing(false);
              }}
              onTouchMove={() => setFollowing(false)}
              onPointerDown={(event) => {
                if (event.target === event.currentTarget) setFollowing(false);
              }}
              onKeyDown={(event) => {
                if (
                  [
                    "ArrowDown",
                    "ArrowUp",
                    "PageUp",
                    "PageDown",
                    "Home",
                    "End",
                  ].includes(event.key)
                )
                  setFollowing(false);
              }}
            >
              {loadingLyrics ? (
                <LyricsQuietState message="Fetching lyrics..." />
              ) : lyricsError ? (
                <LyricsQuietState
                  message={lyricsError}
                  retry={() => setRequestVersion((current) => current + 1)}
                />
              ) : resolution?.document?.synced ? (
                <div className="synced-lyrics" aria-live="off">
                  {resolution.document.lines.map((line, index) => (
                    <button
                      className="lyrics-line"
                      data-state={
                        index === activeLine
                          ? "active"
                          : index < activeLine
                            ? "past"
                            : "upcoming"
                      }
                      aria-current={index === activeLine ? "true" : undefined}
                      key={`${line.timestampMs}-${index}`}
                      ref={(element) => {
                        if (element) lineRefs.current.set(index, element);
                        else lineRefs.current.delete(index);
                      }}
                      type="button"
                      onClick={() => {
                        setFollowing(true);
                        void player.seek(
                          Math.max(
                            0,
                            Math.min(
                              snapshot.durationMs ?? track.durationMs ?? 0,
                              line.timestampMs + (resolution.offsetMs ?? 0),
                            ),
                          ),
                        );
                      }}
                    >
                      {line.text || "♪"}
                    </button>
                  ))}
                </div>
              ) : resolution?.document?.plainText ? (
                <div className="plain-lyrics-stack">
                  <pre className="plain-lyrics">
                    {resolution.document.plainText}
                  </pre>
                  {!!resolution.candidates.length && (
                    <LyricsCandidates
                      candidates={resolution.candidates}
                      message={resolution.message}
                      disabled={lyricsActionBusy}
                      onChoose={(candidateId) =>
                        void chooseCandidate(candidateId)
                      }
                    />
                  )}
                </div>
              ) : resolution?.candidates.length ? (
                <LyricsCandidates
                  candidates={resolution.candidates}
                  message={resolution.message}
                  disabled={lyricsActionBusy}
                  onChoose={(candidateId) => void chooseCandidate(candidateId)}
                />
              ) : (
                <LyricsQuietState
                  message={resolution?.message ?? "Lyrics unavailable"}
                  retry={() => setRequestVersion((current) => current + 1)}
                />
              )}
            </div>
            {resolution?.document &&
              resolution.message &&
              !resolution.candidates.length && (
                <p className="lyrics-notice" role="status">
                  {resolution.message}
                </p>
              )}
          </section>
        )}
      </div>
    </article>
  );
}

function LyricsOffsetControls({
  offsetMs,
  busy,
  onChange,
}: {
  offsetMs: number;
  busy: boolean;
  onChange: (offsetMs: number) => void;
}) {
  return (
    <div className="lyrics-offset-controls">
      <span className="sr-only" role="status">
        Timing: {formatOffset(offsetMs)}
      </span>
      <div role="group" aria-label="Lyrics synchronization timing">
        <button
          type="button"
          title="Earlier (−0.5 s)"
          aria-label="Show lyrics half a second earlier"
          disabled={busy || offsetMs <= -15_000}
          onClick={() => onChange(Math.max(-15_000, offsetMs - 500))}
        >
          <Minus aria-hidden="true" size={16} />
        </button>
        <button
          type="button"
          aria-label="Reset lyrics timing"
          title={offsetMs ? "Reset timing" : "On time"}
          disabled={busy || offsetMs === 0}
          onClick={() => onChange(0)}
        >
          {offsetMs ? (
            <span>
              {offsetMs > 0 ? "+" : ""}
              {(offsetMs / 1000).toFixed(1)}s
            </span>
          ) : (
            <RotateCcw aria-hidden="true" size={15} />
          )}
        </button>
        <button
          type="button"
          title="Later (+0.5 s)"
          aria-label="Show lyrics half a second later"
          disabled={busy || offsetMs >= 15_000}
          onClick={() => onChange(Math.min(15_000, offsetMs + 500))}
        >
          <Plus aria-hidden="true" size={16} />
        </button>
      </div>
    </div>
  );
}

function LyricsSearchForm({
  trackName,
  artistName,
  albumName,
  durationSeconds,
  busy,
  onSearch,
}: {
  trackName: string;
  artistName: string;
  albumName: string;
  durationSeconds: number | null;
  busy: boolean;
  onSearch: (query: LyricsSearchQuery) => void;
}) {
  const [title, setTitle] = useState(trackName);
  const [artist, setArtist] = useState(artistName);
  const [album, setAlbum] = useState(albumName);
  const [duration, setDuration] = useState(
    durationSeconds === null ? "" : String(Math.round(durationSeconds)),
  );
  return (
    <form
      className="lyrics-search-form"
      onSubmit={(event) => {
        event.preventDefault();
        const parsedDuration = duration.trim() ? Number(duration) : null;
        onSearch({
          trackName: title,
          artistName: artist,
          albumName: album.trim() || null,
          durationSeconds:
            parsedDuration !== null && Number.isFinite(parsedDuration)
              ? parsedDuration
              : null,
        });
      }}
    >
      <label>
        Track title
        <input
          value={title}
          maxLength={256}
          required
          onChange={(event) => setTitle(event.target.value)}
        />
      </label>
      <label>
        Artist
        <input
          value={artist}
          maxLength={256}
          required
          onChange={(event) => setArtist(event.target.value)}
        />
      </label>
      <label>
        Album (optional)
        <input
          value={album}
          maxLength={256}
          onChange={(event) => setAlbum(event.target.value)}
        />
      </label>
      <label>
        Duration (seconds)
        <input
          type="number"
          min={0}
          max={86_400}
          step="0.1"
          value={duration}
          onChange={(event) => setDuration(event.target.value)}
        />
      </label>
      <button type="submit" disabled={busy || !title.trim() || !artist.trim()}>
        <Search aria-hidden="true" size={16} />
        {busy ? "Searching…" : "Search LRCLIB"}
      </button>
    </form>
  );
}

function LyricsCandidates({
  candidates,
  message,
  onChoose,
  disabled = false,
}: {
  candidates: LyricsCandidate[];
  message: string | null;
  onChoose: (candidateId: number) => void;
  disabled?: boolean;
}) {
  return (
    <div className="lyrics-candidates">
      {message && <p>{message}</p>}
      {candidates.map((candidate) => (
        <button
          type="button"
          key={candidate.id}
          disabled={disabled}
          onClick={() => onChoose(candidate.id)}
        >
          <span className="lyrics-candidate-heading">
            <strong>{candidate.trackName}</strong>
            <span data-confidence={candidate.confidence}>
              {candidate.confidence === "high"
                ? "High confidence"
                : "Review match"}
            </span>
          </span>
          <span>
            {candidate.artistName} · {candidate.albumName}
            {candidate.instrumental
              ? " · Instrumental"
              : candidate.hasSyncedLyrics
                ? " · Synced"
                : " · Plain"}
            {Number.isFinite(candidate.durationSeconds) && (
              <> · {formatDuration(candidate.durationSeconds ?? 0)}</>
            )}
          </span>
          <span className="lyrics-candidate-reasons">
            {candidate.reasons.join(" · ")}
          </span>
        </button>
      ))}
    </div>
  );
}

function formatOffset(offsetMs: number) {
  if (offsetMs === 0) return "On time";
  const seconds = Math.abs(offsetMs / 1000).toFixed(1);
  return offsetMs > 0 ? `+${seconds} s (later)` : `-${seconds} s (earlier)`;
}

function formatDuration(seconds: number) {
  const minutes = Math.floor(seconds / 60);
  const remainder = Math.round(seconds % 60);
  return `${minutes}:${String(remainder).padStart(2, "0")}`;
}

function LyricsQuietState({
  message,
  retry,
}: {
  message: string;
  retry?: () => void;
}) {
  return (
    <div className="lyrics-unavailable">
      <p>{message}</p>
      {retry && (
        <button type="button" onClick={retry}>
          <RefreshCw aria-hidden="true" size={16} /> Retry
        </button>
      )}
    </div>
  );
}

function messageFrom(cause: unknown) {
  return cause instanceof Error ? cause.message : "Lyrics are unavailable.";
}

const LYRICS_VISIBILITY_KEY = "basis.now-playing.lyrics-visible";

function readLyricsPreference() {
  try {
    return window.localStorage.getItem(LYRICS_VISIBILITY_KEY) !== "false";
  } catch {
    return true;
  }
}

function cssDurationMs(value: string, fallback: number) {
  const normalized = value.trim();
  const amount = Number.parseFloat(normalized);
  if (!Number.isFinite(amount)) return fallback;
  return normalized.endsWith("ms") ? amount : amount * 1_000;
}

function writeLyricsPreference(visible: boolean) {
  try {
    window.localStorage.setItem(LYRICS_VISIBILITY_KEY, String(visible));
  } catch {
    // A privacy-restricted WebView may deny storage; the in-memory preference
    // remains valid for this session.
  }
}
