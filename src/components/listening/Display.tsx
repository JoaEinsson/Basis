import { tr } from "../../lib/i18n";
import { useEffect, useMemo, useState, type CSSProperties } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Fullscreen, X } from "lucide-react";
import { ThemeProvider } from "../../theme/ThemeProvider";
import {
  PlayerProvider,
  usePlayer,
  useProgress,
  useWindowVisible,
} from "../player/PlayerContext";
import { ArtworkPlaceholder } from "../library/ArtworkPlaceholder";
import { displayTrackTitle } from "../library/format";
import { IconButton } from "../ui";
import type { LyricsResolution } from "../../lib/types";
import { resolveLyrics, onLibraryChanged } from "../../lib/tauri";
import {
  useOptions,
  useSheet,
  lineIndex,
  translationsFor,
  errorText,
} from "./model";
import { Ambient, Words } from "./Stage";

export function Display({ floating }: { floating: boolean }) {
  return (
    <ThemeProvider enabled>
      <PlayerProvider displayOnly>
        <Canvas floating={floating} />
      </PlayerProvider>
    </ThemeProvider>
  );
}

function Canvas({ floating }: { floating: boolean }) {
  const { snapshot } = usePlayer();
  const visible = useWindowVisible();
  const track = snapshot?.currentTrack?.track;
  const id = track?.id;
  const options = useOptions();
  const { data } = useSheet(
    options.placement === "hidden" ? undefined : id,
    options.secondary === "translation" ? null : options.secondary,
  );
  const [lyrics, setLyrics] = useState<LyricsResolution | null>(null);
  const [message, setMessage] = useState("");
  const [version, reload] = useState(0);
  const [error, setError] = useState("");
  const lines = lyrics?.document?.lines;
  const translations = useMemo(
    () => translationsFor(lines ?? [], data?.translations ?? []),
    [lines, data],
  );
  const offset =
    (lyrics?.offsetMs ?? 0) - (snapshot?.currentTrack?.chapter?.startMs ?? 0);
  const index = useProgress(true, (ms) => lineIndex(lines ?? [], ms - offset));
  const title = track
    ? displayTrackTitle(track.title, track.relPath)
    : tr("Nothing playing");
  const toggle = async () => {
    const win = getCurrentWindow();
    try {
      await win.setFullscreen(!(await win.isFullscreen()));
    } catch (e) {
      setError(errorText(e));
    }
  };
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") void getCurrentWindow().close();
    };
    const change = (e: StorageEvent) => {
      if (e.key === "basis.listening.changed") reload((v) => v + 1);
      if (e.key === "basis.theme.manualAppearance") window.location.reload();
    };
    window.addEventListener("keydown", key);
    window.addEventListener("storage", change);
    const stop = onLibraryChanged((e) => {
      if (e.kinds.includes("lyrics")) {
        reload((v) => v + 1);
        window.dispatchEvent(
          new CustomEvent("basis:lyrics-changed", { detail: e }),
        );
      }
    });
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("storage", change);
      void stop.then((fn) => fn());
    };
  }, []);
  useEffect(() => {
    if (floating)
      void getCurrentWindow()
        .setAlwaysOnTop(options.top)
        .catch((e) => setError(errorText(e)));
  }, [floating, options.top]);
  useEffect(() => {
    setLyrics(null);
    setMessage("");
    if (!id || !visible) return;
    let active = true;
    const controller = new AbortController();
    void resolveLyrics(id, true, controller.signal)
      .then((result) => {
        if (active) setLyrics(result);
      })
      .catch((e) => {
        if (active) setMessage(errorText(e));
      });
    return () => {
      active = false;
      controller.abort();
    };
  }, [id, version, visible]);
  const active = lines?.[index];
  const next = lines?.[index + 1];
  const fallback = lyrics?.document?.instrumental
    ? title
    : message ||
      lyrics?.document?.plainText ||
      (lyrics ? tr("Lyrics unavailable") : title);
  return (
    <main
      className={floating ? "float-lyrics" : "presentation"}
      data-clear={(floating && options.transparent) || undefined}
      style={
        {
          "--lyric-scale": options.scale,
          "--secondary-scale": options.secondaryScale,
          "--lyric-font": "var(--mv-font-" + options.font + ")",
          "--lyric-weight": "var(--mv-font-weight-" + options.weight + ")",
        } as CSSProperties
      }
      onMouseDown={(e) => {
        if (
          floating &&
          e.button === 0 &&
          !(e.target as Element).closest("button")
        )
          void getCurrentWindow().startDragging();
      }}
    >
      {!floating && (
        <>
          <Ambient
            art={track?.artworkKey}
            playing={snapshot?.status === "playing"}
          />
          <section className="presentation-track" key={id}>
            <ArtworkPlaceholder
              className="now-playing-artwork"
              priority
              dimension={512}
              title={title}
              artworkKey={track?.artworkKey}
            />
            <h1 title={title}>{title}</h1>
            <p title={track?.artist ?? undefined}>{track?.artist}</p>
          </section>
        </>
      )}
      {(floating || !lyrics?.document?.instrumental) && (
        <section
          className="display-words"
          data-placement={
            translations.has(index) ? options.placement : undefined
          }
          key={id + "-" + index}
        >
          {lines?.length ? (
            <>
              <strong dir="auto">
                {active?.words?.length ? (
                  <Words line={active} offset={offset} />
                ) : (
                  active?.text || "···"
                )}
              </strong>
              {translations.get(index) && (
                <small dir="auto">
                  {translations.get(index)?.words?.length ? (
                    <Words line={translations.get(index)!} offset={offset} />
                  ) : (
                    translations.get(index)?.text
                  )}
                </small>
              )}
              {(!floating || options.twoLines) && next && <p>{next.text}</p>}
            </>
          ) : (
            <div>{fallback}</div>
          )}
        </section>
      )}
      {error && <small role="alert">{error}</small>}
      <div className="display-actions">
        {!floating && (
          <IconButton
            variant="text"
            aria-label={tr("Toggle full screen")}
            title={tr("Toggle full screen")}
            onClick={() => void toggle()}
          >
            <Fullscreen size={17} />
          </IconButton>
        )}
        <IconButton
          variant="text"
          aria-label={tr("Close window")}
          title={tr("Close window")}
          onClick={() => void getCurrentWindow().close()}
        >
          <X size={17} />
        </IconButton>
      </div>
    </main>
  );
}
