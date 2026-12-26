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
import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { displayTrackTitle, formatDuration } from "../library/format";
import { ArtworkPlaceholder } from "../library/ArtworkPlaceholder";
import { useDesktop } from "../desktop/DesktopContext";
import { usePlayer, useProgress } from "./PlayerContext";
import { DesktopTransportTools } from "../desktop/DesktopControls";

function Timeline({ duration }: { duration: number }) {
  const player = usePlayer();
  const shown = !useDesktop()?.state.mini;
  const current = useProgress(shown);
  const [scrubbing, setScrubbing] = useState<number | null>(null);
  const position = Math.min(scrubbing ?? current, duration);
  const commitSeek = () => {
    if (scrubbing === null) return;
    void player.seek(scrubbing);
    setScrubbing(null);
  };

  return (
    <div className="player-timeline">
      <span>{formatDuration(position)}</span>
      <RangeInput
        aria-label="Playback position"
        min="0"
        max={Math.max(duration, 1)}
        step="250"
        value={position}
        aria-valuetext={`${formatDuration(position)} of ${formatDuration(duration)}`}
        disabled={duration <= 0}
        onChange={(event) => setScrubbing(Number(event.target.value))}
        onPointerUp={commitSeek}
        onKeyUp={commitSeek}
      />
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
  const duration = Math.max(snapshot.durationMs ?? current.durationMs ?? 0, 0);
  const playing = snapshot.status === "playing";
  const loading = snapshot.status === "loading";
  const VolumeIcon =
    snapshot.muted || snapshot.volume === 0
      ? VolumeX
      : snapshot.volume < 50
        ? Volume1
        : Volume2;

  return (
    <footer className="player-bar" aria-label="Now playing controls">
      <button
        className="player-current-track"
        type="button"
        onClick={() => navigate("/now-playing")}
        aria-label={`Open Now Playing for ${title}`}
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
            <span>{current.artist ?? "Unknown artist"}</span>
          </span>
        </span>
      </button>

      <div className="player-transport">
        <div className="transport-buttons">
          <button
            type="button"
            aria-label={snapshot.shuffle ? "Disable shuffle" : "Enable shuffle"}
            aria-pressed={snapshot.shuffle}
            data-active={snapshot.shuffle || undefined}
            onClick={() => void player.setShuffle(!snapshot.shuffle)}
          >
            <Shuffle aria-hidden="true" size={17} />
          </button>
          <button
            type="button"
            aria-label="Previous track"
            onClick={() => void player.previous()}
          >
            <SkipBack aria-hidden="true" size={18} />
          </button>
          <button
            className="primary-transport"
            type="button"
            aria-label={playing ? "Pause" : "Play"}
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
            aria-label="Next track"
            onClick={() => void player.next()}
          >
            <SkipForward aria-hidden="true" size={18} />
          </button>
          <button
            type="button"
            aria-label={`Repeat: ${snapshot.repeat}`}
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
            aria-label={snapshot.muted ? "Unmute" : "Mute"}
            title={snapshot.muted ? "Unmute" : "Mute"}
            aria-pressed={snapshot.muted}
            onClick={() => void player.setMuted(!snapshot.muted)}
          >
            <VolumeIcon aria-hidden="true" size={18} />
          </button>
          <RangeInput
            aria-label="Volume"
            min="0"
            max="100"
            step="1"
            value={snapshot.volume}
            aria-valuetext={`${snapshot.volume} percent`}
            onChange={(event) =>
              void player.setVolume(Number(event.target.value))
            }
          />
        </div>
        <button
          type="button"
          aria-label={player.queueOpen ? "Close queue" : "Open queue"}
          aria-expanded={player.queueOpen}
          data-active={player.queueOpen || undefined}
          onClick={() => player.setQueueOpen(!player.queueOpen)}
        >
          <ListMusic aria-hidden="true" size={19} />
        </button>
      </div>
      {(player.error || snapshot.error) && (
        <p className="player-error" role="status">
          {player.error ?? snapshot.error}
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
