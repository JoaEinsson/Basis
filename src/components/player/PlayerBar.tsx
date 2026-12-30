import { message } from "../../lib/i18n";
import { tr } from "../../lib/i18n";
import {
  ListMusic,
  Pause,
  Play,
  LoaderCircle,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Volume1,
  Volume2,
  VolumeX,
} from "lucide-react";
import { IconSwap, RangeInput } from "../ui";
import { useEffect, useMemo, useState, type CSSProperties } from "react";
import { useNavigate } from "react-router-dom";
import { displayTrackTitle, formatDuration } from "../library/format";
import { ArtworkPlaceholder } from "../library/ArtworkPlaceholder";
import { useDesktop } from "../desktop/DesktopContext";
import { usePlayer, useProgress } from "./PlayerContext";
import { DesktopTransportTools } from "../desktop/DesktopControls";

import { lineIndex, useOptions, usePreview } from "../listening/model";
import { listening } from "../../lib/tauri";
import { useWindowVisible } from "./PlayerContext";

function Timeline({ duration }: { duration: number }) {
  const player = usePlayer();
  const shown = !useDesktop()?.state.mini;
  const current = useProgress(shown);
  const [scrubbing, setScrubbing] = useState<number | null>(null);
  const trackId = player.snapshot?.currentTrack?.track.id;
  const chapterId = player.snapshot?.currentTrack?.chapter
    ? player.snapshot.currentTrack.queueId
    : undefined;
  const wave = useOptions((o) => o.waveform);
  const visible = useWindowVisible();
  const [bins, setBins] = useState<number[]>([]);
  const [hover, setHover] = useState<number | null>(null);
  const preview = usePreview();
  useEffect(() => {
    setBins([]);
    if (!wave || !shown || !visible || !trackId) {
      return;
    }
    let current = true;
    const timer = window.setTimeout(() => {
      void listening
        .waveform(trackId)
        .then((result) => {
          if (current) setBins(result);
        })
        .catch(() => {
          if (current) setBins([]);
        });
    }, 450);
    return () => {
      clearTimeout(timer);
      current = false;
    };
  }, [wave, shown, visible, trackId, chapterId]);
  useEffect(() => {
    setHover(null);
    setScrubbing(null);
    const preview = usePreview.getState();
    if (preview.trackId && preview.trackId !== trackId)
      usePreview.setState({ trackId: undefined, lines: [], offset: 0 });
  }, [trackId, chapterId]);
  const path = useMemo(
    () =>
      bins
        .map((_, i) =>
          i % 2 === 0
            ? "M" +
              i +
              " " +
              (128 - Math.max(6, bins[i], bins[i + 1] ?? 0) / 2) +
              "v" +
              Math.max(6, bins[i], bins[i + 1] ?? 0)
            : "",
        )
        .join(" "),
    [bins],
  );
  const peek = scrubbing ?? hover;
  const line =
    peek !== null && trackId === preview.trackId
      ? preview.lines[lineIndex(preview.lines, peek - preview.offset)]?.text
      : null;
  const position = Math.min(scrubbing ?? current, duration);
  const commitSeek = () => {
    if (scrubbing === null) return;
    void player.seek(scrubbing);
    setScrubbing(null);
  };

  return (
    <div className="player-timeline">
      <span>{formatDuration(position)}</span>
      <div
        className="timeline-scrub"
        data-wave={path ? true : undefined}
        style={
          {
            "--progress": (position / Math.max(duration, 1)) * 100 + "%",
          } as CSSProperties
        }
        onPointerMove={(event) => {
          const box = event.currentTarget.getBoundingClientRect();
          setHover(
            Math.max(
              0,
              Math.min(1, (event.clientX - box.left) / Math.max(1, box.width)),
            ) * duration,
          );
        }}
        onPointerLeave={() => setHover(null)}
      >
        {path && (
          <>
            <svg
              viewBox="0 0 512 256"
              preserveAspectRatio="none"
              aria-hidden="true"
            >
              <path d={path} />
            </svg>
            <svg
              viewBox="0 0 512 256"
              preserveAspectRatio="none"
              aria-hidden="true"
            >
              <path d={path} />
            </svg>
          </>
        )}
        {peek !== null && duration > 0 && (
          <div
            className="timeline-hint"
            style={{
              left: (peek / duration) * 100 + "%",
              transform: "translateX(-" + (peek / duration) * 100 + "%)",
            }}
          >
            <time>{formatDuration(peek)}</time>
            {line && <strong>{line}</strong>}
          </div>
        )}
        <RangeInput
          aria-label={tr("Playback position")}
          min="0"
          max={Math.max(duration, 1)}
          step="250"
          value={position}
          aria-valuetext={message(
            "{0} of {1}",
            formatDuration(position),
            formatDuration(duration),
          )}
          disabled={duration <= 0}
          onChange={(event) => setScrubbing(Number(event.target.value))}
          onPointerUp={commitSeek}
          onKeyUp={commitSeek}
          onPointerCancel={() => setScrubbing(null)}
        />
      </div>
      <span>{formatDuration(duration)}</span>
    </div>
  );
}

export function PlayerBar() {
  const navigate = useNavigate();
  const player = usePlayer();
  const snapshot = player.snapshot;
  const current = snapshot?.currentTrack?.track;
  if (!snapshot || !current) return null;

  const title = displayTrackTitle(current.title, current.relPath);
  const duration = Math.max(snapshot.durationMs || current.durationMs || 0, 0);
  const playing = snapshot.status === "playing";
  const loading = snapshot.status === "loading";
  const VolumeIcon =
    snapshot.muted || snapshot.volume === 0
      ? VolumeX
      : snapshot.volume < 50
        ? Volume1
        : Volume2;

  return (
    <footer className="player-bar" aria-label={tr("Now playing controls")}>
      <button
        className="player-current-track"
        type="button"
        onClick={(e) => {
          const img = e.currentTarget.querySelector(".player-artwork");
          if (
            img &&
            current.artworkKey &&
            !document.querySelector(".now-playing-view")
          ) {
            const box = img.getBoundingClientRect();
            if (box.width > 0)
              usePreview.setState({
                origin: { box, id: current.id, now: performance.now() },
              });
          }
          navigate("/now-playing");
        }}
        aria-label={message("Open Now Playing for {0}", title)}
      >
        <span
          className="player-track-transition"
          key={snapshot.currentTrack?.queueId}
          aria-live="polite"
        >
          <ArtworkPlaceholder
            priority
            dimension={128}
            className="player-artwork"
            title={title}
            artworkKey={current.artworkKey}
            seed={current.relPath}
          />
          <span className="player-current-copy">
            <strong>{title}</strong>
            <span>{current.artist ?? tr("Unknown artist")}</span>
          </span>
        </span>
      </button>

      <div className="player-transport">
        <div className="transport-buttons">
          <button
            type="button"
            aria-label={
              snapshot.shuffle ? tr("Disable shuffle") : tr("Enable shuffle")
            }
            aria-pressed={snapshot.shuffle}
            data-active={snapshot.shuffle || undefined}
            onClick={() => void player.setShuffle(!snapshot.shuffle)}
          >
            <Shuffle aria-hidden="true" size={17} />
          </button>
          <button
            type="button"
            aria-label={tr("Previous track")}
            onClick={() => void player.previous()}
          >
            <SkipBack aria-hidden="true" size={18} />
          </button>
          <button
            className="primary-transport"
            type="button"
            aria-label={playing ? tr("Pause") : tr("Play")}
            aria-busy={loading}
            disabled={loading}
            onClick={() => void (playing ? player.pause() : player.resume())}
          >
            {loading ? (
              <LoaderCircle
                className="player-loading-icon"
                aria-hidden="true"
                size={19}
              />
            ) : (
              <IconSwap
                active={playing}
                activeIcon={<Pause size={19} />}
                inactiveIcon={<Play className="player-play-glyph" size={19} />}
              />
            )}
          </button>
          <button
            type="button"
            aria-label={tr("Next track")}
            onClick={() => void player.next()}
          >
            <SkipForward aria-hidden="true" size={18} />
          </button>
          <button
            type="button"
            aria-label={message("Repeat: {0}", tr(snapshot.repeat))}
            data-active={snapshot.repeat !== "off" || undefined}
            onClick={() => void player.setRepeat(nextRepeat(snapshot.repeat))}
          >
            <IconSwap
              active={snapshot.repeat === "track"}
              activeIcon={<Repeat1 size={17} />}
              inactiveIcon={<Repeat size={17} />}
            />
          </button>
        </div>
        <Timeline duration={duration} key={snapshot.currentTrack?.queueId} />
      </div>

      <div className="player-secondary-controls">
        <DesktopTransportTools />
        <div className="volume-control">
          <button
            type="button"
            aria-label={snapshot.muted ? tr("Unmute") : tr("Mute")}
            title={snapshot.muted ? tr("Unmute") : tr("Mute")}
            aria-pressed={snapshot.muted}
            onClick={() => void player.setMuted(!snapshot.muted)}
          >
            <VolumeIcon aria-hidden="true" size={18} />
          </button>
          <RangeInput
            aria-label={tr("Volume")}
            min="0"
            max="100"
            step="1"
            value={snapshot.volume}
            aria-valuetext={message("{0} percent", snapshot.volume)}
            onChange={(event) =>
              void player.setVolume(Number(event.target.value))
            }
          />
        </div>
        <button
          type="button"
          aria-label={player.queueOpen ? tr("Close queue") : tr("Open queue")}
          aria-expanded={player.queueOpen}
          data-active={player.queueOpen || undefined}
          onClick={() => player.setQueueOpen(!player.queueOpen)}
        >
          <ListMusic aria-hidden="true" size={19} />
        </button>
      </div>
      {(player.error || snapshot.error) && (
        <p className="player-error" role="status">
          {tr(player.error ?? snapshot.error ?? "")}
        </p>
      )}
    </footer>
  );
}

function nextRepeat(current: "off" | "track" | "queue") {
  if (current === "off") return "queue" as const;
  if (current === "queue") return "track" as const;
  return "off" as const;
}
