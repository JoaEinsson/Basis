import {
  useId,
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type Ref,
} from "react";
import { useTheme } from "./ThemeProvider";
import type { ThemeTokenValue } from "../lib/types";
import { useDesktop } from "../components/desktop/DesktopContext";
import { usePlayer } from "../components/player/PlayerContext";
import {
  motionEnvelope,
  subscribeAudio,
  useAudioMotion,
} from "../components/listening/audioFrames";
import { tr } from "../lib/i18n";
import { inkSimulation, quiet, type Motion } from "./ink";
import { pixelPalette, type PixelArt } from "./pixelArt";
import "./scene.css";

type Tokens = Record<string, ThemeTokenValue>;
const resting = new Map<number, string[]>();
function rest(viscosity: number) {
  const key = Math.round(viscosity * 100);
  if (!resting.has(key))
    resting.set(key, inkSimulation(key / 100, 900)(quiet, 0, 0));
  return resting.get(key)!;
}
function renderer(svg: SVGSVGElement, viscosity: number, decay: number) {
  const simulate = inkSimulation(viscosity, decay);
  const layers = svg.querySelectorAll("[data-layer]");
  const glow = svg.querySelector("[data-glow]");
  let idle = 0;
  return (m: Motion, ms: number, response: number) => {
    if (m.hit + m.sway + m.shimmer + m.attack < 0.003) idle += ms;
    else idle = 0;
    if (response && idle > decay * 1.4) return;
    const paths = response ? simulate(m, ms, response) : rest(viscosity);
    layers.forEach((layer, i) => layer.setAttribute("d", paths[i]));
    glow?.setAttribute(
      "opacity",
      String(Math.min(1, 0.72 + response * (m.hit * 0.25 + m.shimmer * 0.16))),
    );
  };
}

function bounded(
  tokens: Tokens,
  key: string,
  min: number,
  max: number,
  base: number,
) {
  const value = tokens["effects." + key];
  return typeof value === "number" && Number.isFinite(value)
    ? Math.max(min, Math.min(value, max))
    : base;
}

function LiveScene({ tokens }: { tokens: Tokens }) {
  const ref = useRef<SVGSVGElement>(null);
  const { fps, running } = useAudioMotion();
  const glowEnabled = bounded(tokens, "glow", 0, 0.6, 0) > 0;
  const { snapshot, clock } = usePlayer();
  const current = snapshot?.currentTrack?.queueId;
  const kind = tokens["effects.scene"];
  const viscosity = bounded(tokens, "viscosity", 0, 1, 0.5);
  const response = bounded(tokens, "response", 0, 1.5, 1);
  const decay = bounded(tokens, "decay", 300, 2000, 900);
  useEffect(() => {
    const svg = ref.current;
    if (!svg) return;
    let draw = renderer(svg, viscosity, decay);
    draw(quiet, 0, 0);
    if (!running || !response) return;
    let envelope = motionEnvelope(decay),
      last = performance.now(),
      position = clock.read();
    return subscribeAudio({
      fps,
      failed: () => draw(quiet, 0, 0),
      draw: (frame) => {
        const now = performance.now(),
          next = clock.read();
        if (next < position || next - position > 900 || now - last > 900) {
          envelope = motionEnvelope(decay);
          draw = renderer(svg, viscosity, decay);
          last = now;
        }
        const motion = envelope(frame, Math.max(16, now - last));
        draw(motion, Math.max(16, now - last), response);
        last = now;
        position = next;
      },
    });
  }, [
    fps,
    running,
    current,
    clock,
    response,
    decay,
    kind,
    viscosity,
    glowEnabled,
  ]);
  return <Surface tokens={tokens} target={ref} />;
}

function Surface({
  tokens,
  target,
}: {
  tokens: Tokens;
  target?: Ref<SVGSVGElement>;
}) {
  const kind = tokens["effects.scene"];
  const glow = bounded(tokens, "glow", 0, 0.6, 0);
  const scale = bounded(tokens, "spread", 0.4, 1.35, 1);
  const inks = ["outer", "middle", "inner", "light"].map((key) =>
    String(tokens["effects.pigment." + key] ?? "currentColor"),
  );
  const id = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const viscosity = bounded(tokens, "viscosity", 0, 1, 0.5);
  return (
    <svg
      aria-hidden="true"
      ref={target}
      className="scene-art"
      data-scene={kind}
      data-corner={tokens["effects.corner"]}
      viewBox="0 0 410 310"
      preserveAspectRatio="xMinYMax meet"
      style={{
        transform:
          "scale(" +
          (tokens["effects.corner"] === "right" ? -scale : scale) +
          "," +
          scale +
          ")",
      }}
    >
      <g transform="translate(0 310) scale(1 -1)">
        <defs>
          {inks.map((ink, i) => (
            <linearGradient
              key={i}
              id={id + "paint" + i}
              x1="0%"
              y1="100%"
              x2="85%"
              y2="0%"
            >
              <stop offset="0" stopColor={inks[Math.min(i + 1, 3)]} />
              <stop offset=".6" stopColor={ink} />
              <stop offset="1" stopColor={inks[Math.max(i - 1, 0)]} />
            </linearGradient>
          ))}
          <path
            id={id + "outline"}
            data-layer={0}
            d={rest(viscosity)[0]}
            fillRule="evenodd"
          />
        </defs>
        {glow > 0 && (
          <g data-glow="">
            <use
              href={"#" + id + "outline"}
              fill={inks[1]}
              stroke={inks[1]}
              strokeWidth="23"
              opacity={glow * 0.88}
              className="ink-bloom"
            />
            <use
              href={"#" + id + "outline"}
              fill={inks[2]}
              stroke={inks[2]}
              strokeWidth="7"
              opacity={glow * 1.52}
              className="ink-halo"
            />
          </g>
        )}
        <use
          href={"#" + id + "outline"}
          fill={"url(#" + id + "paint0)"}
          stroke={inks[2]}
          strokeOpacity={glow * 1.65}
          strokeWidth={1.7}
        />
        {inks.slice(1).map((_, i) => (
          <path
            key={i}
            data-layer={i + 1}
            d={rest(viscosity)[i + 1]}
            fillRule="evenodd"
            fill={"url(#" + id + "paint" + (i + 1) + ")"}
            stroke={inks[3]}
            strokeWidth="1.1"
            strokeOpacity={glow}
          />
        ))}
      </g>
    </svg>
  );
}

function FrameMotion({ tokens }: { tokens: Tokens }) {
  const { running, fps } = useAudioMotion();
  const { snapshot } = usePlayer();
  const track = snapshot?.currentTrack?.queueId;
  const decay = bounded(tokens, "decay", 300, 2000, 640);
  const response = bounded(tokens, "response", 0, 1.5, 1);
  useEffect(() => {
    if (!running || !response) return;
    const root = document.documentElement;
    const envelope = motionEnvelope(decay);
    const reset = () => {
      delete root.dataset.pixelLive;
      root.style.removeProperty("--mv-pixel-hit");
    };
    let last = performance.now();
    const stop = subscribeAudio({
      fps,
      failed: reset,
      draw: (frame) => {
        const now = performance.now();
        const { hit } = envelope(frame, Math.max(16, now - last));
        last = now;
        if (!root.dataset.pixelLive) root.dataset.pixelLive = "true";
        root.style.setProperty(
          "--mv-pixel-hit",
          Math.min(1, hit * response).toFixed(2),
        );
      },
    });
    return () => {
      stop();
      reset();
    };
  }, [fps, running, track, decay, response]);
  return null;
}

export function ThemeScene({ stage }: { stage: boolean }) {
  const { tokens } = useTheme();
  const mini = useDesktop()?.state.mini;
  if (pixelPalette(tokens["effects.pixelPalette"]))
    return stage && !mini ? <FrameMotion tokens={tokens} /> : null;
  if (mini || !hasScene(tokens)) return null;
  return (
    <div className="theme-scene" data-stage={stage}>
      <LiveScene tokens={tokens} />
    </div>
  );
}
function hasScene(tokens: Tokens) {
  return tokens["effects.scene"] === "ink";
}
export function ScenePreview({
  tokens,
  art,
  interactive = false,
  children,
}: {
  tokens: Tokens;
  art?: PixelArt | null;
  interactive?: boolean;
  children?: ReactNode;
}) {
  const [hit, setHit] = useState(0);
  const [strength, setStrength] = useState(1);
  const ref = useRef<SVGSVGElement>(null);
  useEffect(() => {
    const svg = ref.current;
    if (!svg || !interactive) return;
    const response = bounded(tokens, "response", 0, 1.5, 1);
    const decay = bounded(tokens, "decay", 300, 2000, 900);
    const draw = renderer(svg, bounded(tokens, "viscosity", 0, 1, 0.5), decay);
    draw(quiet, 0, 0);
    if (!hit || !response) return;
    const reduced =
      document.documentElement.dataset.themeReducedMotion === "true";
    let handle = 0,
      elapsed = 0,
      last = performance.now();
    const tick = (now: number) => {
      if (!reduced && elapsed && now - last < 1000 / 30 - 1) {
        handle = requestAnimationFrame(tick);
        return;
      }
      const dt = reduced ? decay * 0.32 : Math.max(1, Math.min(75, now - last));
      last = now;
      const attack = elapsed === 0 ? strength : 0;
      elapsed += Math.max(dt, 1);
      const amount = strength * Math.exp((-elapsed * 3) / decay);
      draw(
        { hit: amount, attack, shimmer: amount, sway: amount, phase: 1 },
        dt,
        response,
      );
      if (!reduced && elapsed < decay * 1.4)
        handle = requestAnimationFrame(tick);
      else if (!reduced) draw(quiet, 0, 0);
    };
    if (!reduced || hit % 2) handle = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(handle);
  }, [tokens, hit, interactive, strength]);
  const palette = pixelPalette(tokens["effects.pixelPalette"]);
  if (art && palette) {
    const image = (
      <img
        className="pixel-swatch"
        src={
          "data:image/png;base64," +
          art[palette === "night" ? "sky" : "sky-dusk"]
        }
        alt=""
      />
    );
    return interactive ? (
      <div className="scene-study">
        {image}
        {children}
      </div>
    ) : (
      <span className="scene-swatch">{image}</span>
    );
  }
  if (!hasScene(tokens) && !interactive) return null;
  if (!interactive)
    return (
      <span className="scene-swatch">
        <Surface tokens={tokens} />
      </span>
    );
  return (
    <>
      <div className="scene-study">
        {hasScene(tokens) && <Surface tokens={tokens} target={ref} />}
        {children}
      </div>
      {hasScene(tokens) && (
        <div className="scene-study-controls">
          <select
            aria-label={tr("Bass intensity")}
            value={strength}
            onChange={(e) => {
              setStrength(Number(e.target.value));
              setHit(1);
            }}
          >
            <option value={0.22}>{tr("Soft")}</option>
            <option value={0.52}>{tr("Medium")}</option>
            <option value={1}>{tr("Strong")}</option>
          </select>
          <button type="button" onClick={() => setHit((n) => n + 1)}>
            {tr("Preview bass hit")}
          </button>
        </div>
      )}
    </>
  );
}
