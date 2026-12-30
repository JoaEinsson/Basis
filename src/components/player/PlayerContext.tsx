import { tr } from "../../lib/i18n";
import { changeQueue } from "../../lib/tauri";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import {
  getPlayerState,
  nextTrack,
  onPlayerError,
  onPlayerQueueChanged,
  onPlayerState,
  onPlayerTrackChanged,
  pausePlayback,
  playCollection as requestPlayCollection,
  previousTrack,
  reorderPlaybackQueue,
  resumePlayback,
  seekPlayback,
  setPlaybackRepeat,
  setPlaybackShuffle,
  setPlaybackVolume,
  setPlaybackMuted,
  clearUpcomingPlayback,
  getLyricsPrefetchPolicy,
  prefetchLyrics,
} from "../../lib/tauri";
import type {
  PlayerSnapshot,
  QueueInsertMode,
  RepeatMode,
} from "../../lib/types";

function playbackClock(initial: number) {
  let position = initial;
  const listeners = new Set<() => void>();
  return {
    read: () => position,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    update(value: number) {
      if (position === value) return;
      position = value;
      for (const listener of listeners) listener();
    },
  };
}

const inactive = () => () => {};
const visible = () => !document.hidden;
function onVisibility(listener: () => void) {
  document.addEventListener("visibilitychange", listener);
  return () => document.removeEventListener("visibilitychange", listener);
}

export function useWindowVisible() {
  return useSyncExternalStore(onVisibility, visible);
}

export function useProgress(
  enabled = true,
  select: (position: number) => number = identity,
) {
  const { clock } = usePlayer();
  const active = useWindowVisible() && enabled;
  return useSyncExternalStore(active ? clock.subscribe : inactive, () =>
    select(clock.read()),
  );
}

function identity(value: number) {
  return value;
}

type PlayerContextValue = {
  clock: ReturnType<typeof playbackClock>;
  snapshot: PlayerSnapshot | null;
  error: string | null;
  queueOpen: boolean;
  setQueueOpen: (open: boolean) => void;
  playCollection: (
    trackIds: string[],
    startTrackId: string,
    mode?: QueueInsertMode,
    startIndex?: number,
    chapters?: (import("../../lib/bindings").Chapter | null)[],
  ) => Promise<boolean>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  seek: (positionMs: number) => Promise<void>;
  next: () => Promise<void>;
  previous: () => Promise<void>;
  setVolume: (volume: number) => Promise<void>;
  setMuted: (muted: boolean) => Promise<void>;
  clearUpcoming: () => Promise<boolean>;
  setShuffle: (enabled: boolean) => Promise<void>;
  setRepeat: (repeat: RepeatMode) => Promise<void>;
  queueAction: (
    action: import("../../lib/bindings").QueueAction,
  ) => Promise<boolean>;
  reorderQueue: (queueId: string, targetIndex: number) => Promise<boolean>;
};

const PlayerContext = createContext<PlayerContextValue | null>(null);

export function PlayerProvider({
  children,
  connect = true,
  initialSnapshot = null,
  displayOnly = false,
}: {
  children: React.ReactNode;
  connect?: boolean;
  initialSnapshot?: PlayerSnapshot | null;
  displayOnly?: boolean;
}) {
  const [snapshot, setSnapshot] = useState<PlayerSnapshot | null>(
    initialSnapshot,
  );
  const [clock] = useState(() =>
    playbackClock(initialSnapshot?.positionMs ?? 0),
  );
  const [error, setError] = useState<string | null>(null);
  const [queueOpen, setQueueOpen] = useState(false);
  const [lyricsPrefetchEnabled, setLyricsPrefetchEnabled] = useState(false);

  useEffect(() => {
    if (!connect) return;
    let active = true;
    const unlisteners: Array<() => void> = [];

    void getPlayerState()
      .then((next) => {
        if (active) {
          clock.update(next.positionMs ?? 0);
          setSnapshot(next);
        }
      })
      .catch((cause: unknown) => {
        if (active) setError(messageFrom(cause));
      });

    subscribe(
      onPlayerState((event) => {
        if (!active) return;
        clock.update(event.positionMs ?? 0);
        setSnapshot((current) => {
          if (!current) return current;
          if (
            current.loopRange?.[0] === event.loopRange?.[0] &&
            current.loopRange?.[1] === event.loopRange?.[1] &&
            current.autoplay === event.autoplay &&
            current.stopAfter === event.stopAfter &&
            current.canUndo === event.canUndo &&
            current.status === event.status &&
            current.durationMs === event.durationMs &&
            current.volume === event.volume &&
            current.muted === event.muted &&
            current.shuffle === event.shuffle &&
            current.repeat === event.repeat &&
            current.error === event.error &&
            current.outputDevice === event.outputDevice
          )
            return current;
          return { ...current, ...event, loopRange: event.loopRange };
        });
        setError(event.error);
      }),
      () => active,
      unlisteners,
    );
    subscribe(
      onPlayerTrackChanged((event) => {
        if (!active) return;
        setSnapshot((current) =>
          current ? { ...current, currentTrack: event.currentTrack } : current,
        );
      }),
      () => active,
      unlisteners,
    );
    if (!displayOnly)
      subscribe(
        onPlayerQueueChanged((event) => {
          if (!active) return;
          setSnapshot((current) =>
            current
              ? {
                  ...current,
                  queue: event.queue,
                  playOrder: event.playOrder,
                  currentIndex: event.currentIndex,
                }
              : current,
          );
        }),
        () => active,
        unlisteners,
      );
    subscribe(
      onPlayerError((event) => {
        if (active) setError(event.message);
      }),
      () => active,
      unlisteners,
    );

    return () => {
      active = false;
      for (const unlisten of unlisteners) unlisten();
    };
  }, [connect, clock, displayOnly]);

  useEffect(() => {
    if (!connect || displayOnly) return;
    let active = true;
    void getLyricsPrefetchPolicy()
      .then((policy) => {
        if (active) setLyricsPrefetchEnabled(policy.enabled);
      })
      .catch(() => undefined);
    const policyChanged = (event: Event) => {
      const detail = (event as CustomEvent<{ enabled?: boolean }>).detail;
      if (typeof detail?.enabled === "boolean") {
        setLyricsPrefetchEnabled(detail.enabled);
      }
    };
    window.addEventListener(
      "basis:lyrics-prefetch-policy-changed",
      policyChanged,
    );
    return () => {
      active = false;
      window.removeEventListener(
        "basis:lyrics-prefetch-policy-changed",
        policyChanged,
      );
    };
  }, [connect, displayOnly]);

  const prefetchTarget = lyricsPrefetchEnabled
    ? nextLyricsPrefetchTrackId(snapshot)
    : null;
  useEffect(() => {
    if (!connect || displayOnly) return;
    if (!lyricsPrefetchEnabled || !prefetchTarget) {
      void prefetchLyrics(null).catch(() => undefined);
      return;
    }
    void prefetchLyrics(prefetchTarget).catch(() => undefined);
  }, [connect, displayOnly, lyricsPrefetchEnabled, prefetchTarget]);

  useEffect(() => {
    if (!connect || displayOnly) return;
    return () => {
      void prefetchLyrics(null).catch(() => undefined);
    };
  }, [connect, displayOnly]);

  const perform = useCallback(
    async (request: () => Promise<PlayerSnapshot>) => {
      try {
        const next = await request();
        clock.update(next.positionMs ?? 0);
        setSnapshot(next);
        setError(next.error);
        return true;
      } catch (cause) {
        setError(messageFrom(cause));
        return false;
      }
    },
    [clock],
  );

  const value = useMemo<PlayerContextValue>(
    () => ({
      snapshot,
      clock,
      error,
      queueOpen,
      setQueueOpen,
      playCollection: (
        trackIds,
        startTrackId,
        mode = "replace",
        startIndex,
        chapters,
      ) =>
        perform(() =>
          requestPlayCollection(
            trackIds,
            startTrackId,
            mode,
            startIndex,
            chapters,
          ),
        ),
      pause: async () => {
        await perform(pausePlayback);
      },
      resume: async () => {
        await perform(resumePlayback);
      },
      seek: async (positionMs) => {
        await perform(() => seekPlayback(positionMs));
      },
      next: async () => {
        await perform(nextTrack);
      },
      previous: async () => {
        await perform(previousTrack);
      },
      setVolume: async (volume) => {
        try {
          await setPlaybackVolume(volume);
          if (!connect)
            setSnapshot((current) =>
              current ? { ...current, volume } : current,
            );
        } catch (cause) {
          setError(messageFrom(cause));
        }
      },
      setMuted: async (muted) => {
        await perform(() => setPlaybackMuted(muted));
      },
      clearUpcoming: () => perform(clearUpcomingPlayback),
      setShuffle: async (enabled) => {
        await perform(() => setPlaybackShuffle(enabled));
      },
      setRepeat: async (repeat) => {
        await perform(() => setPlaybackRepeat(repeat));
      },
      queueAction: (action) => perform(() => changeQueue(action)),
      reorderQueue: (queueId, targetIndex) =>
        perform(() => reorderPlaybackQueue(queueId, targetIndex)),
    }),
    [clock, connect, error, perform, queueOpen, snapshot],
  );

  return (
    <PlayerContext.Provider value={value}>{children}</PlayerContext.Provider>
  );
}

export function nextLyricsPrefetchTrackId(snapshot: PlayerSnapshot | null) {
  if (
    !snapshot?.currentTrack ||
    snapshot.loopRange ||
    snapshot.status !== "playing"
  )
    return null;
  const current = snapshot.playOrder.indexOf(snapshot.currentTrack.queueId);
  if (current < 0) return null;
  let nextQueueId = snapshot.playOrder[current + 1];
  if (
    !nextQueueId &&
    snapshot.repeat === "queue" &&
    snapshot.playOrder.length > 1
  ) {
    nextQueueId = snapshot.playOrder[0];
  }
  if (!nextQueueId || nextQueueId === snapshot.currentTrack.queueId)
    return null;
  return (
    snapshot.queue.find((item) => item.queueId === nextQueueId)?.track.id ??
    null
  );
}

export function usePlayer() {
  const context = useContext(PlayerContext);
  if (!context) {
    throw new Error("Player components must be rendered within PlayerProvider");
  }
  return context;
}

export function PlayerKeyboardShortcuts() {
  const player = usePlayer();
  const playerRef = useRef(player);
  playerRef.current = player;

  useEffect(() => {
    function handleKey(event: KeyboardEvent) {
      const current = playerRef.current;
      if (
        event.defaultPrevented ||
        document.querySelector('[aria-modal="true"]') ||
        !current.snapshot?.currentTrack ||
        preservesPlaybackKey(event.target)
      ) {
        return;
      }
      // OS media keys are handled by the native bridge, including while focused.
      // Handling them here as well would dispatch a second toggle/skip.
      if (event.code === "Space") {
        event.preventDefault();
        void (current.snapshot.status === "playing"
          ? current.pause()
          : current.resume());
      }
    }
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  }, []);

  return null;
}

function subscribe(
  pending: Promise<() => void>,
  isActive: () => boolean,
  unlisteners: Array<() => void>,
) {
  void pending
    .then((unlisten) => {
      if (isActive()) unlisteners.push(unlisten);
      else unlisten();
    })
    .catch(() => undefined);
}

function messageFrom(cause: unknown) {
  return cause instanceof Error
    ? cause.message
    : tr("Playback is unavailable.");
}

function preservesPlaybackKey(target: EventTarget | null) {
  return (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement ||
    (target instanceof HTMLElement &&
      (target.isContentEditable ||
        Boolean(target.closest("button, a, summary, [role='menuitem']"))))
  );
}
