import { useSceneEnabled } from "../theme/ThemeProvider";
import { tr } from "../lib/i18n";
import { LyricPreview } from "../components/listening/LyricSearch";
import {
  useMemo,
  type CSSProperties,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import {
  Fullscreen,
  Minimize,
  SlidersHorizontal,
  TextSearch,
  FilePenLine,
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
import { Link } from "react-router-dom";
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
  trackDestinations,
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

import {
  Ambient,
  Interlude,
  NextHint,
  Visualizer,
  Words,
  useImmersion,
} from "../components/listening/Stage";
import { Tools, TrackInfo, type Panel } from "../components/listening/Tools";
import {
  lineIndex,
  translationsFor,
  useOptions,
  usePreview,
  useSheet,
  useSecondary,
} from "../components/listening/model";

export function NowPlaying() {
  const scene = useSceneEnabled();
  const player = usePlayer();
  const mini = useDesktop()?.state.mini;
  const visible = useWindowVisible() && !mini;
  const { snapshot } = player;
  const track = snapshot?.currentTrack?.track;
  const options = useOptions();
  const [previous, setPrevious] = useState(track);
  const [leaving, setLeaving] = useState<typeof track>();
  if (previous?.id !== track?.id) {
    setPrevious(track);
    setLeaving(
      track &&
        previous &&
        document.documentElement.dataset.themeReducedMotion !== "true" &&
        !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
        ? previous
        : undefined,
    );
  }
  useEffect(() => {
    if (!leaving) return;
    const timer = window.setTimeout(() => setLeaving(undefined), 1500);
    return () => clearTimeout(timer);
  }, [leaving]);
  const sheet = useSheet(track?.id);
  const secondary = useSecondary(track?.id, sheet);
  const immersion = useImmersion(Boolean(track) && !mini);
  const [zoom, setZoom] = useState(false);
  const [panel, setPanel] = useState<Panel | null>(null);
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
              path === lrc.slice(0, -3) + "vtt" ||
              path === lrc.slice(0, -3) + "srt" ||
              path === ".musiclib/lyrics/" + lrc ||
              path ===
                ".musiclib/lyrics/preferences/" + track.relPath + ".json" ||
              path.startsWith(".musiclib/lyrics/listening/") ||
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

  const lines = resolution?.document?.lines;
  const offset =
    (resolution?.offsetMs ?? 0) -
    (snapshot?.currentTrack?.chapter?.startMs ?? 0);
  const translations = useMemo(
    () =>
      translationsFor(
        lines ?? [],
        options.placement === "hidden"
          ? []
          : (secondary.data?.translations ?? []),
      ),
    [lines, secondary.data?.translations, options.placement],
  );
  const activeLine = useProgress(visible && lyricsVisible, (ms) =>
    lineIndex(lines ?? [], ms - offset),
  );
  // Page very long transcripts. Keep the current line and its neighbours
  // mounted even when automatic follow crosses a page boundary.
  const page = 160;
  const [manualPage, setManualPage] = useState(0);
  const playingPage = Math.floor(Math.max(0, activeLine) / page);
  const pageNumber = following ? playingPage : manualPage;
  const start = Math.max(0, pageNumber * page - 20);
  const stop = (pageNumber + 1) * page + 20;
  const stopFollowing = () => {
    if (following) setManualPage(playingPage);
    setFollowing(false);
  };
  const browsePage = (index: number) => {
    setManualPage(index);
    setFollowing(false);
    if (lyricsScrollRef.current) lyricsScrollRef.current.scrollTop = 0;
  };
  const instrumental = resolution?.document?.instrumental === true;
  const showLyrics = lyricsVisible && !instrumental;
  const trackId = track?.id ?? null;
  const centered = showLyrics && options.layout === "focus";
  const alignment =
    options.align === "auto" ? (centered ? "center" : "left") : options.align;
  const seekLine = (i: number) => {
    const line = lines?.[i];
    if (!line) return;
    setFollowing(true);
    void player.seek(
      Math.max(
        0,
        Math.min(
          snapshot?.durationMs || track?.durationMs || Infinity,
          line.timestampMs + offset,
        ),
      ),
    );
  };
  useEffect(() => {
    setPanel(null);
    setZoom(false);
  }, [trackId]);
  useEffect(() => {
    usePreview.setState({
      trackId: trackId ?? undefined,
      lines: showLyrics ? (lines ?? []) : [],
      offset,
    });
  }, [trackId, showLyrics, lines, offset]);
  const lyricKeysRef = useRef({
    enabled: false,
    activeLine: -1,
    count: 0,
    seekLine,
  });
  useLayoutEffect(() => {
    lyricKeysRef.current = {
      enabled: Boolean(visible && showLyrics && lines?.length),
      activeLine,
      count: lines?.length ?? 0,
      seekLine,
    };
  });
  useLayoutEffect(() => {
    const keys = (event: KeyboardEvent) => {
      const current = lyricKeysRef.current;
      if (
        !current.enabled ||
        event.defaultPrevented ||
        !event.altKey ||
        event.ctrlKey ||
        event.metaKey ||
        document.querySelector('[role="dialog"],[role="menu"]') ||
        (event.target instanceof HTMLElement &&
          event.target.closest("input,textarea,select,[contenteditable]"))
      )
        return;
      if (event.key === "ArrowUp" || event.key === "ArrowDown") {
        event.preventDefault();
        current.seekLine(
          Math.min(
            current.count - 1,
            Math.max(
              0,
              current.activeLine + (event.key === "ArrowUp" ? -1 : 1),
            ),
          ),
        );
      }
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);
  useEffect(() => {
    const change = (e: StorageEvent) => {
      if (e.key === "basis.listening.changed") setRequestVersion((v) => v + 1);
    };
    window.addEventListener("storage", change);
    return () => window.removeEventListener("storage", change);
  }, []);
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
    options,
    centered,
    translations,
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
      const origin = usePreview.getState().origin;
      if (
        origin?.id === trackId &&
        performance.now() - origin.now < 1400 &&
        nextPosition.width &&
        artwork.animate &&
        document.documentElement.dataset.themeReducedMotion !== "true" &&
        !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
      ) {
        const root = getComputedStyle(document.documentElement);
        artwork.animate(
          [
            {
              transformOrigin: "0 0",
              transform:
                "translate(" +
                (origin.box.left - nextPosition.left) +
                "px," +
                (origin.box.top - nextPosition.top) +
                "px) scale(" +
                origin.box.width / nextPosition.width +
                ")",
            },
            { transformOrigin: "0 0", transform: "none" },
          ],
          {
            duration: cssDurationMs(
              root.getPropertyValue("--mv-motion-shared-artwork"),
              320,
            ),
            easing:
              root.getPropertyValue("--mv-motion-easing-spring-soft").trim() ||
              "ease",
          },
        );
        usePreview.setState({ origin: undefined });
      }
      return;
    }
    if (
      !previousPosition?.width ||
      !nextPosition.width ||
      typeof section.animate !== "function"
    )
      return;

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
  }, [showLyrics, trackId, centered, options.layout]);

  if (!snapshot || !track) {
    return (
      <section className="page quiet-state">
        <h1>{tr("Nothing playing")}</h1>
        <p>{tr("Start a track from an album, search result, or View.")}</p>
        <Link to="/home">{tr("Home")}</Link>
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
    <article
      className="page now-playing-view"
      data-centered={centered || undefined}
      data-placement={options.placement}
      data-align={alignment}
      data-soft={(options.blur && following) || undefined}
      style={
        {
          "--lyric-scale": options.scale,
          "--secondary-scale": options.secondaryScale,
          "--lyric-font": "var(--mv-font-" + options.font + ")",
          "--lyric-spacing": options.spacing,
          "--lyric-weight": "var(--mv-font-weight-" + options.weight + ")",
        } as CSSProperties
      }
    >
      {!scene && (
        <Ambient
          art={track.artworkKey}
          playing={visible && snapshot.status === "playing"}
          backdrop={centered}
        />
      )}
      {zoom && (
        <Dialog
          className="stage-dialog cover-zoom"
          ariaLabel={tr("Album artwork")}
          origin="center"
          onClose={() => setZoom(false)}
        >
          <button
            aria-label={tr("Close artwork")}
            onClick={() => setZoom(false)}
          >
            <ArtworkPlaceholder
              priority
              title={title}
              dimension={512}
              artworkKey={track.artworkKey}
            />
          </button>
        </Dialog>
      )}
      {panel && (
        <Tools
          key={track.id}
          initial={panel}
          close={() => {
            if (requestTrack.current === track.id) setPanel(null);
          }}
          sheet={sheet}
          secondary={secondary}
          resolution={resolution}
          index={activeLine}
          seek={seekLine}
          show={(value) => {
            if (requestTrack.current === track.id)
              setManualLyricsVisibility(value);
          }}
          showLyrics={showLyrics}
          refresh={() => {
            if (requestTrack.current === track.id)
              setRequestVersion((v) => v + 1);
          }}
        />
      )}

      <div className="now-playing-toolbar">
        <NextHint />
        {immersion.error && (
          <InlineStatus tone="error">{immersion.error}</InlineStatus>
        )}
        {(player.error || snapshot.error) && (
          <InlineStatus tone="error">
            {player.error ?? snapshot.error}
          </InlineStatus>
        )}
        {!player.error && !snapshot.error && snapshot.status === "loading" && (
          <InlineStatus>{tr("Loading track…")}</InlineStatus>
        )}
        <div className="stage-actions">
          {instrumental ? (
            <Button
              className="lyrics-visibility-toggle"
              disabled
              aria-label={tr("Lyrics unavailable for instrumental track")}
            >
              <Music2 aria-hidden="true" size={16} /> {tr("Instrumental")}
            </Button>
          ) : (
            !showLyrics && (
              <IconButton
                className="lyrics-visibility-toggle"
                variant="text"
                ref={visibilityControl}
                title={tr("Show lyrics")}
                aria-label={tr("Show lyrics")}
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
          <TrackInfo track={track} device={snapshot.outputDevice} />
          <IconButton
            variant="text"
            aria-label={tr("Now Playing options")}
            title={tr("Now Playing options")}
            onClick={() => setPanel("View")}
          >
            <SlidersHorizontal size={18} />
          </IconButton>
          <IconButton
            variant="text"
            aria-label={
              immersion.full ? tr("Exit full screen") : tr("Full screen")
            }
            title={immersion.full ? tr("Exit full screen") : tr("Full screen")}
            onClick={() => void immersion.toggle()}
          >
            {immersion.full ? <Minimize size={19} /> : <Fullscreen size={19} />}
          </IconButton>
        </div>
      </div>
      <div
        className="now-playing-layout"
        data-artwork-only={!showLyrics || undefined}
        data-reverse={(showLyrics && options.layout === "reverse") || undefined}
      >
        {[leaving, track].map((item, i) => {
          if (!item) return null;
          const outgoing = i === 0;
          const caption = displayTrackTitle(item.title, item.relPath);
          return (
            <section
              key={item.id}
              ref={outgoing ? undefined : trackSectionRef}
              aria-hidden={outgoing || undefined}
              inert={outgoing || undefined}
              data-leaving={outgoing || undefined}
              data-entering={(!outgoing && !!leaving) || undefined}
              onAnimationEnd={(e) => {
                if (outgoing && e.target === e.currentTarget)
                  setLeaving(undefined);
              }}
              className="now-playing-track"
              aria-labelledby={outgoing ? undefined : "now-playing-title"}
            >
              <button
                className="stage-cover"
                aria-label={tr("Enlarge artwork")}
                onClick={() => setZoom(true)}
                disabled={!item.artworkKey}
              >
                <ArtworkPlaceholder
                  priority
                  className="now-playing-artwork"
                  dimension={512}
                  title={caption}
                  artworkKey={item.artworkKey}
                  seed={item.relPath}
                />
              </button>
              <div
                className="now-playing-metadata"
                title={snapshot.outputDevice ?? undefined}
              >
                <h1
                  id={outgoing ? undefined : "now-playing-title"}
                  title={caption}
                >
                  {caption}
                </h1>
                <Credits
                  key={JSON.stringify([
                    item.id,
                    item.artist,
                    item.artists,
                    item.album,
                    item.albumArtist,
                    item.year,
                    outgoing,
                  ])}
                  id={outgoing ? null : item.id}
                  artist={item.artist}
                  album={item.album}
                />
                {!outgoing && visible && !centered && <Visualizer />}
              </div>
            </section>
          );
        })}
        {visible && centered && <Visualizer />}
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
              {tr("Lyrics")}
            </h2>
            <div className="lyrics-tools">
              <IconButton
                aria-label={tr("Hide lyrics")}
                aria-expanded={true}
                aria-controls="now-playing-lyrics"
                ref={visibilityControl}
                title={tr("Hide lyrics")}
                onClick={() => setManualLyricsVisibility(false)}
              >
                <EyeOff size={18} />
              </IconButton>
              {resolution?.document && !instrumental && (
                <IconButton
                  aria-label={tr("Search within lyrics")}
                  title={tr("Search within lyrics")}
                  onClick={() => setPanel("Search")}
                >
                  <TextSearch size={18} />
                </IconButton>
              )}
              <IconButton
                aria-label={tr("Sync lyrics")}
                title={tr("Sync lyrics")}
                disabled={!sheet.data || loadingLyrics}
                onClick={() => setPanel("Editor")}
              >
                <FilePenLine size={17} />
              </IconButton>
              {!sheet.data?.notes.edited && (
                <IconButton
                  aria-label={tr("Find lyrics")}
                  title={tr("Find lyrics")}
                  aria-haspopup="dialog"
                  onClick={() => {
                    setSearchOpen(true);
                    setManualResults(null);
                    setLyricsActionError(null);
                  }}
                >
                  <Search size={18} />
                </IconButton>
              )}
              {!following && resolution?.document?.synced && (
                <IconButton
                  aria-label={tr("Resume follow")}
                  title={tr("Resume follow")}
                  onClick={() => setFollowing(true)}
                >
                  <LocateFixed size={18} />
                </IconButton>
              )}
              {resolution?.selection && !sheet.data?.notes.edited && (
                <IconButton
                  aria-label={tr("Use automatic match")}
                  title={tr("Use automatic match")}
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
            {resolution?.selection && !sheet.data?.notes.edited && (
              <span className="sr-only">
                {tr("Selected LRCLIB match:")} {resolution.selection.trackName}{" "}
                · {resolution.selection.artistName}
              </span>
            )}
            {searchOpen && (
              <Dialog
                ariaLabel={tr("Find lyrics")}
                className="lyrics-search-dialog"
                origin="center"
                onClose={() => {
                  setSearchOpen(false);
                  setLyricsActionError(null);
                }}
              >
                <div className="section-heading">
                  <h2>{tr("Find lyrics")}</h2>
                  <IconButton
                    aria-label={tr("Close lyrics search")}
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
                        message={
                          manualResults.message ?? tr("No results found")
                        }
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
                if (event.deltaY) stopFollowing();
              }}
              onTouchMove={stopFollowing}
              onPointerDown={(event) => {
                if (event.target === event.currentTarget) stopFollowing();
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
                  stopFollowing();
              }}
            >
              {loadingLyrics ? (
                <LyricsQuietState message={tr("Fetching lyrics...")} />
              ) : lyricsError ? (
                <LyricsQuietState
                  message={lyricsError}
                  retry={() => setRequestVersion((current) => current + 1)}
                />
              ) : resolution?.document?.synced ? (
                <div className="synced-lyrics" aria-live="off">
                  {start > 0 && (
                    <Button
                      variant="text"
                      onClick={() => browsePage(pageNumber - 1)}
                    >
                      {tr("Earlier lines")}
                    </Button>
                  )}
                  {resolution.document.lines
                    .slice(start, stop)
                    .map((line, local) => {
                      const index = start + local;
                      return (
                        <button
                          className="lyrics-line"
                          data-distance={Math.min(
                            4,
                            Math.abs(index - activeLine),
                          )}
                          data-state={
                            index === activeLine
                              ? "active"
                              : index < activeLine
                                ? "past"
                                : "upcoming"
                          }
                          aria-current={
                            index === activeLine ? "true" : undefined
                          }
                          key={`${line.timestampMs}-${index}`}
                          ref={(element) => {
                            if (element) lineRefs.current.set(index, element);
                            else lineRefs.current.delete(index);
                          }}
                          type="button"
                          onClick={() => seekLine(index)}
                        >
                          <span dir="auto">
                            {index === activeLine && line.words?.length ? (
                              <Words line={line} offset={offset} />
                            ) : (
                              line.text || "♪"
                            )}
                            {visible &&
                              following &&
                              snapshot.status === "playing" &&
                              index === Math.max(0, activeLine) && (
                                <Interlude
                                  lines={lines!}
                                  index={activeLine}
                                  offset={offset}
                                />
                              )}
                          </span>
                          {translations.has(index) && (
                            <small dir="auto">
                              {index === activeLine &&
                              translations.get(index)?.words?.length ? (
                                <Words
                                  line={translations.get(index)!}
                                  offset={offset}
                                />
                              ) : (
                                translations.get(index)?.text
                              )}
                            </small>
                          )}
                        </button>
                      );
                    })}
                  {stop < resolution.document.lines.length && (
                    <Button
                      variant="text"
                      onClick={() => browsePage(pageNumber + 1)}
                    >
                      {tr("Later lines")}
                    </Button>
                  )}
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
                  message={resolution?.message ?? tr("Lyrics unavailable")}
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
        {tr("Timing:")} {formatOffset(offsetMs)}
      </span>
      <div role="group" aria-label={tr("Lyrics synchronization timing")}>
        <button
          type="button"
          title={tr("Earlier (−0.5 s)")}
          aria-label={tr("Show lyrics half a second earlier")}
          disabled={busy || offsetMs <= -15_000}
          onClick={() => onChange(Math.max(-15_000, offsetMs - 500))}
        >
          <Minus aria-hidden="true" size={16} />
        </button>
        <button
          type="button"
          aria-label={tr("Reset lyrics timing")}
          title={offsetMs ? tr("Reset timing") : tr("On time")}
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
          title={tr("Later (+0.5 s)")}
          aria-label={tr("Show lyrics half a second later")}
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
        {tr("Track title")}
        <input
          value={title}
          maxLength={256}
          required
          onChange={(event) => setTitle(event.target.value)}
        />
      </label>
      <label>
        {tr("Artist")}
        <input
          value={artist}
          maxLength={256}
          required
          onChange={(event) => setArtist(event.target.value)}
        />
      </label>
      <label>
        {tr("Album (optional)")}
        <input
          value={album}
          maxLength={256}
          onChange={(event) => setAlbum(event.target.value)}
        />
      </label>
      <label>
        {tr("Duration (seconds)")}
        <input
          type="number"
          min={0}
          max={86_400}
          step="0.1"
          value={duration}
          onChange={(event) => setDuration(event.target.value)}
        />
      </label>
      <button
        className="primary-action"
        type="submit"
        disabled={busy || !title.trim() || !artist.trim()}
      >
        <Search aria-hidden="true" size={16} />
        {busy ? tr("Searching…") : tr("Search LRCLIB")}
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
      <strong>LRCLIB</strong>
      {candidates.map((candidate) => (
        <div
          className="lyric-match"
          key={candidate.id}
          role="group"
          aria-label={[
            candidate.trackName,
            candidate.artistName,
            candidate.albumName,
          ]
            .filter(Boolean)
            .join(" · ")}
        >
          <span className="lyrics-candidate-heading">
            <strong>{candidate.trackName}</strong>
            <span data-confidence={candidate.confidence}>
              {candidate.confidence === "high"
                ? tr("High confidence")
                : tr("Review match")}
            </span>
          </span>
          <span>
            {candidate.artistName} · {candidate.albumName}
            {candidate.instrumental
              ? " · Instrumental"
              : candidate.hasSyncedLyrics
                ? " · " + tr("Synced")
                : " · " + tr("Plain")}
            {Number.isFinite(candidate.durationSeconds) && (
              <> · {formatDuration(candidate.durationSeconds ?? 0)}</>
            )}
          </span>
          <span className="lyrics-candidate-reasons">
            {candidate.reasons.join(" · ")}
          </span>
          <div className="lyric-match-actions">
            <button
              className="primary-action"
              type="button"
              disabled={disabled}
              onClick={() => onChoose(candidate.id)}
            >
              {tr("Use these lyrics")}
            </button>
            <LyricPreview id={candidate.id} />
          </div>
        </div>
      ))}
    </div>
  );
}

function formatOffset(offsetMs: number) {
  if (offsetMs === 0) return tr("On time");
  const seconds = Math.abs(offsetMs / 1000).toFixed(1);
  return offsetMs > 0
    ? `+${seconds} s (${tr("later")})`
    : `-${seconds} s (${tr("earlier")})`;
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
      <p>{tr(message)}</p>
      {retry && (
        <button type="button" onClick={retry}>
          <RefreshCw aria-hidden="true" size={16} /> {tr("Retry")}
        </button>
      )}
    </div>
  );
}

function messageFrom(cause: unknown) {
  return cause instanceof Error ? cause.message : tr("Lyrics are unavailable.");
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

function Credits({
  id,
  artist,
  album,
}: {
  id: string | null;
  artist: string | null;
  album: string | null;
}) {
  const [links, setLinks] =
    useState<Awaited<ReturnType<typeof trackDestinations>>>();
  useEffect(() => {
    if (!id) return;
    let live = true;
    void trackDestinations(id)
      .then((result) => {
        if (live) setLinks(result);
      })
      .catch(() => {
        /* Offline or missing index. Retain the original credit. */
      });
    return () => {
      live = false;
    };
  }, [id]);
  // Link only indexed names, retaining the original separators and guest credits.
  const parts = [];
  let rest = artist ?? "";
  for (const [name, key] of links?.artists ?? []) {
    const start = rest.toLowerCase().indexOf(name.toLowerCase());
    if (start < 0 || !name) continue;
    parts.push(
      rest.slice(0, start),
      <Link key={parts.length} to={"/artists/" + key}>
        {rest.slice(start, start + name.length)}
      </Link>,
    );
    rest = rest.slice(start + name.length);
  }
  return (
    <>
      <p>
        {artist ? (
          <>
            {parts}
            {rest}
          </>
        ) : (
          tr("Unknown artist")
        )}
      </p>
      <p>
        {album && links?.albumKey ? (
          <Link to={"/albums/" + links.albumKey}>{album}</Link>
        ) : (
          (album ?? tr("Unknown album"))
        )}
      </p>
    </>
  );
}
