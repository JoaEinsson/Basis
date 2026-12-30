import { tr } from "../../lib/i18n";
import {
  useEffect,
  useLayoutEffect,
  useState,
  useRef,
  type CSSProperties,
} from "react";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { requestThumbnail } from "../library/thumbnailQueue";
import {
  usePlayer,
  useProgress,
  useWindowVisible,
} from "../player/PlayerContext";
import { listening } from "../../lib/tauri";
import type { LyricsLine } from "../../lib/types";
import { lineIndex, useOptions, errorText } from "./model";

const colors = new Map<string, string[]>();
function sample(key: string, image: HTMLImageElement) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 12;
  const context = canvas.getContext("2d");
  if (!context) return [];
  context.drawImage(image, 0, 0, 12, 12);
  const pixels = context.getImageData(0, 0, 12, 12).data;
  const bins = new Map<
    number,
    { n: number; r: number; g: number; b: number; score: number }
  >();
  for (let i = 0; i < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    const r = pixels[i],
      g = pixels[i + 1],
      b = pixels[i + 2];
    const code = (r >> 6) * 16 + (g >> 6) * 4 + (b >> 6);
    const group = bins.get(code) ?? { n: 0, r: 0, g: 0, b: 0, score: 0 };
    group.n++;
    group.r += r;
    group.g += g;
    group.b += b;
    group.score += 30 + Math.max(r, g, b) - Math.min(r, g, b);
    bins.set(code, group);
  }
  const palette = [...bins.values()]
    .sort((a, b) => b.score - a.score)
    .slice(0, 2)
    .map(
      (c) =>
        "rgb(" +
        [c.r, c.g, c.b].map((v) => Math.round(v / c.n)).join(" ") +
        ")",
    );
  if (colors.size >= 96) colors.delete(colors.keys().next().value!);
  colors.set(key, palette);
  return palette;
}
type Light = { id: string; palette: string[]; src?: string };
export function Ambient({
  art,
  playing,
  backdrop = false,
}: {
  art?: string | null;
  playing: boolean;
  backdrop?: boolean;
}) {
  const enabled = useOptions((o) => o.ambient);
  const [layers, setLayers] = useState<Light[]>([]);
  const visible = useWindowVisible();
  useEffect(() => {
    let current = true;
    const show = (palette: string[], src?: string) => {
      if (current)
        setLayers((old) => [...old.slice(-1), { id: art ?? "", palette, src }]);
    };
    if (!art || !visible || (!enabled && !backdrop)) {
      setLayers([]);
      return;
    }
    const palette = colors.get(art);
    if (palette && !backdrop) {
      show(palette);
      return;
    }
    const stop = requestThumbnail(art, backdrop ? 256 : 64, true, (source) => {
      if (!source) {
        setLayers([]);
        return;
      }
      const image = new Image();
      image.onload = () => {
        if (!current) return;
        try {
          show(palette ?? sample(art, image), source);
        } catch {
          setLayers([]);
        }
      };
      image.onerror = () => {
        if (current) setLayers([]);
      };
      image.src = source;
    });
    return () => {
      current = false;
      stop?.();
    };
  }, [art, enabled, backdrop, visible]);
  if (!visible) return null;
  return (
    <div aria-hidden="true" className="stage-light" data-playing={playing}>
      {layers.map((layer, i) => (
        <div
          className="stage-tint"
          key={layer.id + "-" + i}
          data-old={i < layers.length - 1 || undefined}
          style={
            {
              "--mv-cover-primary": layer.palette[0],
              "--mv-cover-secondary": layer.palette[1] ?? layer.palette[0],
            } as CSSProperties
          }
        >
          {enabled && <div className="stage-halo" />}
          {backdrop && layer.src && <img alt="" src={layer.src} />}
        </div>
      ))}
    </div>
  );
}

export function useImmersion(enabled: boolean) {
  const [full, setFull] = useState(false);
  const [error, setError] = useState("");
  const native = isTauri();
  const active = useRef(false);
  async function toggle() {
    const next = !active.current;
    try {
      if (native) await getCurrentWindow().setFullscreen(next);
      else if (next) await document.documentElement.requestFullscreen();
      else if (document.fullscreenElement) await document.exitFullscreen();
      active.current = next;
      setFull(next);
      setError("");
    } catch (e) {
      setError(errorText(e));
    }
  }
  useLayoutEffect(() => {
    if (!enabled) {
      active.current = false;
      setFull(false);
    }
    return () => {
      if (!active.current) return;
      active.current = false;
      if (native)
        void getCurrentWindow()
          .setFullscreen(false)
          .catch(() => undefined);
      else if (document.fullscreenElement) void document.exitFullscreen();
    };
  }, [enabled, native]);
  useEffect(() => {
    if (!full || !enabled) return;
    const root = document.documentElement;
    root.dataset.immersive = "true";
    let timer = 0;
    const wake = () => {
      delete root.dataset.idle;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        if (
          !document.querySelector('[role="dialog"],[role="menu"],.queue-pane')
        ) {
          root.dataset.idle = "true";
        } else wake();
      }, 3200);
    };
    const key = (e: KeyboardEvent) => {
      wake();
      if (
        e.key === "Escape" &&
        !e.defaultPrevented &&
        !document.querySelector('[role="dialog"],[role="menu"]')
      ) {
        e.preventDefault();
        void toggle();
      }
    };
    const change = () => {
      if (!document.fullscreenElement && !native) {
        active.current = false;
        setFull(false);
      }
    };
    wake();
    document.addEventListener("fullscreenchange", change);
    window.addEventListener("keydown", key);
    window.addEventListener("pointermove", wake);
    window.addEventListener("pointerdown", wake);
    window.addEventListener("focusin", wake);
    return () => {
      window.clearTimeout(timer);
      delete root.dataset.immersive;
      delete root.dataset.idle;
      window.removeEventListener("keydown", key);
      window.removeEventListener("pointermove", wake);
      window.removeEventListener("pointerdown", wake);
      window.removeEventListener("focusin", wake);
      document.removeEventListener("fullscreenchange", change);
    };
  }, [full, enabled, native]);
  return { full, toggle, error };
}

export function Words({ line, offset }: { line: LyricsLine; offset: number }) {
  const words = line.words ?? [];
  const active = useProgress(true, (ms) => lineIndex(words, ms - offset));
  return (
    <>
      {words.map((w, i) => (
        <span
          key={i}
          data-sung={i <= active}
          data-current-word={i === active || undefined}
        >
          {w.text}
        </span>
      ))}
    </>
  );
}

export function Interlude({
  lines,
  index,
  offset,
}: {
  lines: LyricsLine[];
  index: number;
  offset: number;
}) {
  const next = lines[index + 1]?.timestampMs ?? 0;
  const row = lines[index];
  const start = row?.words?.at(-1)?.timestampMs ?? row?.timestampMs ?? 0;
  const gap = useProgress(true, (ms) => {
    const now = ms - offset;
    return Number(
      next > now &&
        next - start >= (row?.text ? 9000 : 5000) &&
        (!row?.text || now - start >= 5500),
    );
  });
  return gap ? (
    <span className="interlude" aria-label={tr("Instrumental break")}>
      <i />
      <i />
      <i />
    </span>
  ) : null;
}

export function Visualizer() {
  const { snapshot } = usePlayer();
  const visible = useWindowVisible();
  const fps = useOptions((o) => o.fps);
  const [reduced, setReduced] = useState(
    () => document.documentElement.dataset.themeReducedMotion === "true",
  );
  useEffect(() => {
    if (!fps) return;
    const root = document.documentElement;
    const refresh = () =>
      setReduced(root.dataset.themeReducedMotion === "true");
    const observer = new MutationObserver(refresh);
    observer.observe(root, {
      attributes: true,
      attributeFilter: ["data-theme-reduced-motion"],
    });
    refresh();
    return () => observer.disconnect();
  }, [fps]);
  const running =
    snapshot?.status === "playing" && visible && fps > 0 && !reduced;
  const envelope = useRef<SVGPathElement>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!running) return;
    let stopped = false,
      timer = 0;
    setFailed(false);
    let last = "";
    const draw = async () => {
      try {
        const samples = await listening.levels();
        if (stopped) return;
        // One compact path per frame. Silence incurs no repeated DOM writes.
        let path = "";
        for (let i = 0; i < 48; i++) {
          const n = Math.floor((i * samples.length) / 48);
          const height = Math.max(
            1,
            Math.round(Math.sqrt(samples[n] ?? 0) * 32),
          );
          path += "M" + (i * 4 + 2) + " " + (16 - height / 2) + "v" + height;
        }
        if (path !== last && envelope.current) {
          envelope.current.setAttribute("d", path);
          last = path;
        }
        timer = window.setTimeout(draw, Math.ceil(1000 / fps));
      } catch {
        if (!stopped) setFailed(true);
      }
    };
    void draw();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [running, fps]);
  // Keep the meter's space on pause so the artwork and lyrics stay put.
  if (!fps || reduced || !visible) return null;
  if (running && failed)
    return <small role="status">{tr("Visualizer unavailable")}</small>;
  return (
    <svg
      aria-hidden="true"
      className="live-envelope"
      viewBox="0 0 192 32"
      preserveAspectRatio="none"
    >
      {running && (
        <path
          ref={envelope}
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
        />
      )}
    </svg>
  );
}

export function NextHint() {
  const { snapshot: s } = usePlayer();
  const enabled = useOptions((o) => o.upNext);
  const end = useProgress(enabled, (p) =>
    Number(
      p > 0 && (s?.durationMs ?? 0) > p && (s?.durationMs ?? 0) - p <= 8000,
    ),
  );
  if (
    !s ||
    !end ||
    !enabled ||
    s.status !== "playing" ||
    s.repeat === "track" ||
    s.loopRange
  )
    return null;
  const cursor = s.currentTrack
    ? s.playOrder.indexOf(s.currentTrack.queueId)
    : -1;
  if (cursor < 0) return null;
  const id =
    s.playOrder[cursor + 1] ?? (s.repeat === "queue" ? s.playOrder[0] : null);
  const next = s.queue.find((i) => i.queueId === id)?.track;
  if (!next) return null;
  return (
    <small className="stage-next">
      {tr("Up next ·")} {next.title ?? next.relPath}
    </small>
  );
}
