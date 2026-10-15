import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useNavigate } from "react-router-dom";
import {
  getDesktopState,
  onDesktopState,
  setDesktopPreferences,
  setMiniPlayer,
  setSleepTimer,
  openAudioFiles,
  dismissOpenFiles,
} from "../../lib/tauri";
import type {
  DesktopPreferences,
  DesktopState,
  OpenFilesReview,
  ShortcutAction,
} from "../../lib/types";
import { usePlayer } from "../player/PlayerContext";
import { useNavigationStore } from "../../stores/navigation";
import { DEFAULT_DESKTOP_PREFERENCES, shortcutChord } from "./shortcuts";

type Context = {
  ready: boolean;
  reload: () => Promise<void>;
  state: DesktopState;
  error: string | null;
  busy: boolean;
  preferences: (next: DesktopPreferences) => Promise<boolean>;
  mini: (mini: boolean) => Promise<boolean>;
  timer: (minutes: number | null) => Promise<boolean>;
  openFiles: () => Promise<void>;
  review: OpenFilesReview | null;
  refreshFiles: () => Promise<void>;
  dismissFiles: () => Promise<void>;
  timerOpen: boolean;
  setTimerOpen: (open: boolean) => void;
};
const DesktopContext = createContext<Context | null>(null);
export function DesktopProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<DesktopState>({
    systemControlsAvailable: false,
    preferences: DEFAULT_DESKTOP_PREFERENCES,
    mini: false,
    sleepDeadlineMs: null,
    pendingOpen: false,
    openRequestVersion: 0,
    error: null,
  });
  const [error, setError] = useState<string | null>(null);
  const [ready, setReady] = useState(false);
  const [busy, setBusy] = useState(false);
  const [review, setReview] = useState<OpenFilesReview | null>(null);
  const [timerOpen, setTimerOpen] = useState(false);
  const navigate = useNavigate();
  const player = usePlayer();
  const miniFocus = useRef(false);
  const reviewGeneration = useRef(0);
  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    let revision = 0;
    void onDesktopState((s) => {
      if (active) {
        revision++;
        setState(s);
        setReady(true);
      }
    })
      .then((s) => {
        if (!active) {
          s();
          return;
        }
        stop = s;
        const before = revision;
        void getDesktopState()
          .then((next) => {
            if (active && revision === before) {
              setState(next);
              setReady(true);
            }
          })
          .catch((e: unknown) => {
            if (active) setError(message(e));
          });
      })
      .catch((e: unknown) => {
        if (active) setError(message(e));
      });
    return () => {
      active = false;
      stop?.();
    };
  }, []);
  const perform = useCallback(
    async (action: () => Promise<DesktopState>) => {
      if (!ready) {
        setError("Desktop settings are still loading.");
        return false;
      }
      setBusy(true);
      setError(null);
      try {
        setState(await action());
        return true;
      } catch (e) {
        setError(message(e));
        return false;
      } finally {
        setBusy(false);
      }
    },
    [ready],
  );
  const refreshFiles = useCallback(async () => {
    const generation = ++reviewGeneration.current;
    try {
      const next = await openAudioFiles(false);
      if (generation === reviewGeneration.current) setReview(next);
    } catch (e) {
      setError(message(e));
    }
  }, []);
  useEffect(() => {
    if (state.pendingOpen) void refreshFiles();
  }, [state.pendingOpen, state.openRequestVersion, refreshFiles]);
  const openFiles = useCallback(async () => {
    setError(null);
    const generation = ++reviewGeneration.current;
    try {
      const r = await openAudioFiles(true);
      if (
        generation === reviewGeneration.current &&
        (r.tracks.length || r.unavailable.length)
      )
        setReview(r);
    } catch (e) {
      setError(message(e));
    }
  }, []);
  const dismissFiles = useCallback(async () => {
    ++reviewGeneration.current;
    try {
      await dismissOpenFiles();
      setReview(null);
    } catch (e) {
      setError(message(e));
    }
  }, []);
  const mini = useCallback(
    async (next: boolean) => {
      miniFocus.current = true;
      return perform(() => setMiniPlayer(next));
    },
    [perform],
  );
  useEffect(() => {
    if (!miniFocus.current) return;
    miniFocus.current = false;
    const frame = requestAnimationFrame(() =>
      (
        (document.querySelector(
          state.mini ? "[data-mini-restore]" : "[data-desktop-mini]",
        ) ?? document.querySelector(".main-canvas")) as HTMLElement | null
      )?.focus(),
    );
    return () => cancelAnimationFrame(frame);
  }, [state.mini]);
  const dispatchRef = useRef<(action: ShortcutAction) => void>(() => undefined);
  dispatchRef.current = (action) => {
    const s = player.snapshot;
    if (action === "toggleMini") {
      void mini(!state.mini);
      return;
    }
    if (action === "openFiles") {
      void openFiles();
      return;
    }
    if (action === "history" || action === "settings") {
      void (async () => {
        if (state.mini && !(await mini(false))) return;
        navigate(
          action === "history"
            ? "/views/builtin%3Arecently-played"
            : "/settings",
        );
      })();
      return;
    }
    if (!s?.currentTrack) return;
    switch (action) {
      case "playPause":
        void (s.status === "playing" ? player.pause() : player.resume());
        break;
      case "next":
        void player.next();
        break;
      case "previous":
        void player.previous();
        break;
      case "mute":
        void player.setMuted(!s.muted);
        break;
      case "volumeUp":
        void player.setVolume(Math.min(s.volume + 5, 100));
        break;
      case "volumeDown":
        void player.setVolume(Math.max(s.volume - 5, 0));
        break;
      case "seekForward":
        void player.seek(
          Math.min((s.positionMs ?? 0) + 10_000, s.durationMs ?? 0),
        );
        break;
      case "seekBackward":
        void player.seek(Math.max((s.positionMs ?? 0) - 10_000, 0));
        break;
    }
  };
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || event.repeat) return;
      const t = event.target;
      if (
        t instanceof HTMLElement &&
        (t.closest(
          "input,textarea,select,[contenteditable='true'],[role='dialog'],[role='menu']",
        ) ||
          (event.code === "Space" && t.closest("button,a,summary")))
      )
        return;
      if (
        state.mini &&
        (((event.ctrlKey || event.metaKey) &&
          ["f", "k"].includes(event.key.toLowerCase())) ||
          event.key === "/")
      ) {
        event.preventDefault();
        void mini(false).then((ok) => {
          if (ok) {
            if (event.key.toLowerCase() === "k")
              useNavigationStore.getState().setPaletteOpen(true);
            else navigate("/search");
          }
        });
        return;
      }
      const binding = state.preferences.shortcuts.find(
        (b) => b.chord && b.chord === shortcutChord(event),
      );
      if (binding) {
        event.preventDefault();
        dispatchRef.current(binding.action);
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [state.preferences.shortcuts, state.mini, mini, navigate]);
  // Mini mode does not unmount the canvas, queue, theme, or player providers.
  useEffect(() => {
    if (state.mini) useNavigationStore.getState().setPaletteOpen(false);
  }, [state.mini]);
  return (
    <DesktopContext.Provider
      value={{
        ready,
        reload: async () => {
          try {
            setState(await getDesktopState());
            setReady(true);
            setError(null);
          } catch (e) {
            setError(message(e));
          }
        },
        state,
        error: error ?? state.error,
        busy,
        preferences: (p) => perform(() => setDesktopPreferences(p)),
        mini,
        timer: (n) => perform(() => setSleepTimer(n)),
        openFiles,
        review,
        refreshFiles,
        dismissFiles,
        timerOpen,
        setTimerOpen,
      }}
    >
      {children}
    </DesktopContext.Provider>
  );
}
export function useDesktop() {
  return useContext(DesktopContext);
}
function message(e: unknown) {
  return e instanceof Error
    ? e.message
    : "Desktop action could not be completed.";
}
