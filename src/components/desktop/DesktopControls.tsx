import { tr } from "../../lib/i18n";
import {
  ArrowUpRight,
  Clock3,
  FolderOpen,
  History,
  Maximize2,
  Minimize2,
  MoreHorizontal,
  Pause,
  Pin,
  Play,
  SkipBack,
  SkipForward,
  VolumeX,
  Volume2,
  X,
  Minus,
} from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { ArtworkPlaceholder } from "../library/ArtworkPlaceholder";
import { displayTrackTitle, formatDuration } from "../library/format";
import { usePlayer, useProgress } from "../player/PlayerContext";
import { useLibraryContext } from "../shell/LibraryContext";
import { currentWindowAdapter } from "../shell/windowAdapter";
import {
  Button,
  Dialog,
  DialogActions,
  IconButton,
  MenuItem,
  MenuSurface,
  RangeInput,
  TextInput,
} from "../ui";
import {
  openDropTarget,
  revealTrack,
  trackDestinations,
} from "../../lib/tauri";
import type { TrackDestinations } from "../../lib/types";
import { useDesktop } from "./DesktopContext";

export function DesktopPresentation({ children }: { children: ReactNode }) {
  const desktop = useDesktop();
  return (
    <>
      <div className="full-window" hidden={desktop?.state.mini}>
        {children}
      </div>
      {desktop?.state.mini && <MiniPlayer />}
      <DesktopOverlays />
    </>
  );
}
export function DesktopMenuItems({ close }: { close: () => void }) {
  const desktop = useDesktop();
  const navigate = useNavigate();
  if (!desktop) return null;
  return (
    <>
      <MenuItem
        onClick={() => {
          close();
          void desktop.openFiles();
        }}
      >
        <FolderOpen size={16} aria-hidden="true" />
        {tr("Open files…")}
      </MenuItem>
      <MenuItem
        onClick={() => {
          close();
          void openDropTarget().catch((e) => window.alert(String(e)));
        }}
      >
        <FolderOpen size={16} aria-hidden="true" />
        {tr("Drop files or folders…")}
      </MenuItem>
      <MenuItem
        onClick={() => {
          close();
          void desktop.mini(true);
        }}
      >
        <Minimize2 size={16} aria-hidden="true" />
        {tr("Mini-player")}
      </MenuItem>
      <MenuItem
        onClick={() => {
          close();
          desktop.setTimerOpen(true);
        }}
      >
        <Clock3 size={16} aria-hidden="true" />
        {tr("Sleep timer…")}
      </MenuItem>
      <MenuItem
        onClick={() => {
          close();
          navigate("/history");
        }}
      >
        <History size={16} aria-hidden="true" />
        {tr("Listening history")}
      </MenuItem>
    </>
  );
}
export function DesktopTransportTools() {
  const desktop = useDesktop();
  if (!desktop) return null;
  return (
    <>
      <IconButton
        data-desktop-mini
        aria-label={tr("Open mini-player")}
        title={tr("Mini-player")}
        onClick={() => void desktop.mini(true)}
      >
        <Minimize2 size={18} />
      </IconButton>
      <IconButton
        aria-label={tr("Sleep timer")}
        title={tr("Sleep timer")}
        data-active={!!desktop.state.sleepDeadlineMs || undefined}
        onClick={() => desktop.setTimerOpen(true)}
      >
        <Clock3 size={18} />
      </IconButton>
      <CurrentTrackMenu />
    </>
  );
}
function MiniPlayer() {
  const desktop = useDesktop()!;
  const player = usePlayer();
  const navigate = useNavigate();
  const s = player.snapshot;

  const t = s?.currentTrack?.track;
  const playing = s?.status === "playing";
  const title = t
    ? displayTrackTitle(t.title, t.relPath)
    : tr("No track selected");
  return (
    <main className="mini-player" aria-label={tr("Mini-player")}>
      <header className="mini-toolbar">
        <span
          className="mini-drag"
          onMouseDown={(e) => {
            if (e.button === 0) void currentWindowAdapter.startDragging();
          }}
          onDoubleClick={() => void desktop.mini(false)}
        >
          Basis
        </span>
        {t && <CurrentTrackMenu />}
        <IconButton
          aria-label={tr("Keep mini-player on top")}
          aria-pressed={desktop.state.preferences.miniAlwaysOnTop}
          onClick={() =>
            void desktop.preferences({
              ...desktop.state.preferences,
              miniAlwaysOnTop: !desktop.state.preferences.miniAlwaysOnTop,
            })
          }
        >
          <Pin size={15} />
        </IconButton>
        <IconButton
          data-mini-restore
          aria-label={tr("Restore full player")}
          onClick={() => void desktop.mini(false)}
        >
          <Maximize2 size={15} />
        </IconButton>
        <IconButton
          aria-label={tr("Minimize")}
          onClick={() => void currentWindowAdapter.minimize()}
        >
          <Minus size={15} />
        </IconButton>
        <IconButton
          aria-label={tr("Close")}
          onClick={() => void currentWindowAdapter.close()}
        >
          <X size={15} />
        </IconButton>
      </header>
      <div className="mini-track">
        <button
          className="mini-artwork-button"
          type="button"
          aria-label={tr("Open Now Playing")}
          onClick={() =>
            void desktop.mini(false).then((ok) => {
              if (ok) navigate("/now-playing");
            })
          }
        >
          <ArtworkPlaceholder
            priority
            title={title}
            artworkKey={t?.artworkKey ?? null}
            seed={t?.relPath ?? "basis"}
          />
        </button>
        <div className="mini-track-copy">
          <strong title={title}>{title}</strong>
          {t?.artist && <span>{t.artist}</span>}
          <div className="mini-transport">
            <IconButton
              aria-label={tr("Previous track")}
              disabled={!t}
              onClick={() => void player.previous()}
            >
              <SkipBack size={19} />
            </IconButton>
            <IconButton
              className="primary-transport"
              aria-label={playing ? tr("Pause") : tr("Play")}
              disabled={!t || s?.status === "loading"}
              onClick={() => void (playing ? player.pause() : player.resume())}
            >
              {playing ? <Pause size={20} /> : <Play size={20} />}
            </IconButton>
            <IconButton
              aria-label={tr("Next track")}
              disabled={!t}
              onClick={() => void player.next()}
            >
              <SkipForward size={19} />
            </IconButton>
            <IconButton
              aria-label={s?.muted ? tr("Unmute") : tr("Mute")}
              disabled={!t}
              onClick={() => void player.setMuted(!s?.muted)}
            >
              {s?.muted ? <VolumeX size={16} /> : <Volume2 size={16} />}
            </IconButton>
            <IconButton
              aria-label={tr("Sleep timer")}
              onClick={() => desktop.setTimerOpen(true)}
            >
              <Clock3 size={16} />
            </IconButton>
          </div>
        </div>
      </div>
      <MiniTimeline />
      {(player.error || s?.error) && (
        <p role="status" className="inline-error">
          {player.error ?? s?.error}
        </p>
      )}
    </main>
  );
}
function MiniTimeline() {
  const player = usePlayer();
  const s = player.snapshot;
  const t = s?.currentTrack?.track;
  const position = useProgress();
  const [seek, setSeek] = useState<number | null>(null);
  useEffect(() => setSeek(null), [s?.currentTrack?.queueId]);
  const commit = () => {
    if (seek !== null) {
      void player.seek(seek);
      setSeek(null);
    }
  };

  return (
    <div className="mini-timeline">
      <span>{formatDuration(seek ?? position)}</span>
      <RangeInput
        aria-label={tr("Playback position")}
        min={0}
        max={Math.max(s?.durationMs ?? 0, 1)}
        step={250}
        value={seek ?? Math.min(position, s?.durationMs ?? 0)}
        disabled={!t || !s?.durationMs}
        onChange={(e) => setSeek(Number(e.target.value))}
        onPointerUp={commit}
        onKeyUp={commit}
      />
      <span>{formatDuration(s?.durationMs ?? 0)}</span>
    </div>
  );
}
export function CurrentTrackMenu() {
  const player = usePlayer();
  const desktop = useDesktop();
  const navigate = useNavigate();
  const [position, setPosition] = useState<{ x: number; y: number } | null>(
    null,
  );
  const [dest, setDest] = useState<TrackDestinations | null>(null);
  const [error, setError] = useState<string | null>(null);
  const id = player.snapshot?.currentTrack?.track.id;
  useEffect(() => {
    setDest(null);
    setPosition(null);
  }, [id]);
  const go = async (path: string) => {
    setPosition(null);
    if (desktop?.state.mini && !(await desktop.mini(false))) return;
    navigate(path);
  };
  if (!id) return null;
  return (
    <>
      <IconButton
        aria-label={tr("Current track actions")}
        title={tr("Current track actions")}
        aria-haspopup="menu"
        aria-expanded={position !== null}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setPosition({ x: r.right, y: r.top });
          setError(null);
          void trackDestinations(id)
            .then(setDest)
            .catch((e) => setError(String(e)));
        }}
      >
        <MoreHorizontal size={18} />
      </IconButton>
      {position && (
        <MenuSurface
          ariaLabel={tr("Current track actions")}
          align="end"
          position={position}
          onClose={() => setPosition(null)}
        >
          <MenuItem
            disabled={!dest?.albumKey}
            onClick={() => void go(`/albums/${dest?.albumKey}`)}
          >
            {tr("Go to album")}
          </MenuItem>
          <MenuItem
            disabled={!dest?.artistKey}
            onClick={() => void go(`/artists/${dest?.artistKey}`)}
          >
            {tr("Go to artist")}
          </MenuItem>
          <MenuItem
            disabled={!dest}
            onClick={() =>
              void go(
                `/views/builtin%3Afolders?folder=${encodeURIComponent(dest?.folder ?? "")}`,
              )
            }
          >
            {tr("Go to folder")}
          </MenuItem>
          <MenuItem
            onClick={() => {
              setPosition(null);
              void revealTrack(id).catch((e) => setError(String(e)));
            }}
          >
            <ArrowUpRight size={16} />
            {tr("Show in file manager")}
          </MenuItem>
          {error && (
            <p role="alert" className="inline-error">
              {error}
            </p>
          )}
        </MenuSurface>
      )}
      {error && !position && (
        <span role="status" className="inline-error">
          {error}
        </span>
      )}
    </>
  );
}
export function DesktopOverlays() {
  const cancelReview = useRef<HTMLButtonElement>(null);
  const desktop = useDesktop();
  const player = usePlayer();
  const navigate = useNavigate();
  const library = useLibraryContext();
  const [minutes, setMinutes] = useState("30");
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!desktop?.state.sleepDeadlineMs) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [desktop?.state.sleepDeadlineMs]);
  if (!desktop) return null;
  const remaining = desktop.state.sleepDeadlineMs
    ? Math.max(0, desktop.state.sleepDeadlineMs - now)
    : 0;
  const r = desktop.review;
  async function play(mode: "replace" | "append") {
    if (!r?.tracks.length) return;
    const ok = await player.playCollection(
      r.tracks.map((t) => t.id),
      r.tracks[0].id,
      mode,
    );
    if (ok) {
      await desktop!.dismissFiles();
      if (mode === "replace" && !desktop!.state.mini) navigate("/now-playing");
    }
  }
  return (
    <>
      {desktop.error && (
        <div className="desktop-message" role="status">
          {desktop.error}
        </div>
      )}
      {desktop.timerOpen && (
        <Dialog
          ariaLabel={tr("Sleep timer")}
          onClose={() => desktop.setTimerOpen(false)}
        >
          <h2>{tr("Sleep timer")}</h2>
          {desktop.state.sleepDeadlineMs && (
            <p role="status">
              {tr("Pausing in")} {formatDuration(remaining)}
            </p>
          )}
          <div className="desktop-action-row">
            {[15, 30, 60, 90].map((n) => (
              <Button
                key={n}
                onClick={() => setMinutes(String(n))}
                aria-pressed={Number(minutes) === n}
              >
                {n} min
              </Button>
            ))}
          </div>
          <label className="desktop-field">
            {tr("Minutes")}
            <TextInput
              type="number"
              min={1}
              max={1440}
              value={minutes}
              onChange={(e) => setMinutes(e.target.value)}
            />
          </label>
          <DialogActions>
            {desktop.state.sleepDeadlineMs && (
              <Button
                disabled={desktop.busy}
                onClick={() => void desktop.timer(null)}
              >
                {tr("Cancel timer")}
              </Button>
            )}
            <Button onClick={() => desktop.setTimerOpen(false)}>
              {tr("Close")}
            </Button>
            <Button
              variant="primary"
              disabled={
                desktop.busy ||
                !Number.isInteger(Number(minutes)) ||
                Number(minutes) < 1 ||
                Number(minutes) > 1440
              }
              onClick={() =>
                void desktop.timer(Number(minutes)).then((ok) => {
                  if (ok) desktop.setTimerOpen(false);
                })
              }
            >
              {tr("Start timer")}
            </Button>
          </DialogActions>
        </Dialog>
      )}
      {r?.limitExceeded ? (
        <Dialog
          ariaLabel={tr("Open audio files")}
          onClose={() => void desktop.dismissFiles()}
        >
          <h2>{tr("Open audio files")}</h2>
          <p role="alert">{tr("Select up to 200 tracks at a time.")}</p>
          <DialogActions>
            <Button onClick={() => void desktop.dismissFiles()}>
              {tr("Cancel")}
            </Button>
            <Button variant="primary" onClick={() => void desktop.openFiles()}>
              {tr("Open files…")}
            </Button>
          </DialogActions>
        </Dialog>
      ) : (
        r && (
          <Dialog
            ariaLabel={tr("Open audio files")}
            initialFocusRef={cancelReview}
            onClose={() => void desktop.dismissFiles()}
          >
            <h2>{tr("Open audio files")}</h2>
            <div className="desktop-file-review">
              {r.tracks.map((t, i) => (
                <p key={`${t.id}-${i}`}>
                  {displayTrackTitle(t.title, t.relPath)}{" "}
                  <small>{t.artist}</small>
                </p>
              ))}
              {r.unavailable.length > 0 && (
                <>
                  <h3>{tr("Unavailable in this library")}</h3>
                  <div className="desktop-file-recovery">
                    <Button
                      disabled={library.choosingLibrary}
                      onClick={() => void library.chooseLibrary()}
                    >
                      {tr("Choose music folder…")}
                    </Button>
                    <Button onClick={() => void desktop.refreshFiles()}>
                      {tr("Refresh")}
                    </Button>
                  </div>
                  {r.unavailable.map((p, i) => (
                    <p key={i}>{p}</p>
                  ))}
                </>
              )}
            </div>
            <DialogActions>
              <Button
                ref={cancelReview}
                onClick={() => void desktop.dismissFiles()}
              >
                {tr("Cancel")}
              </Button>
              <Button
                disabled={!r.tracks.length}
                onClick={() => void play("append")}
              >
                {tr("Add to queue")}
              </Button>
              <Button
                variant="primary"
                disabled={!r.tracks.length}
                onClick={() => void play("replace")}
              >
                {tr("Play")}
              </Button>
            </DialogActions>
          </Dialog>
        )
      )}
    </>
  );
}
