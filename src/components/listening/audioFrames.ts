import { useEffect, useState } from "react";
import { listening } from "../../lib/tauri";
import type { AudioFrame } from "../../lib/bindings";
import { useWindowVisible, usePlayer } from "../player/PlayerContext";
import { useOptions } from "./model";

type Subscription = {
  fps: number;
  draw: (frame: AudioFrame) => void;
  failed: () => void;
};
const receivers = new Set<Subscription>();
let timer = 0,
  busy = false;

// The native tap is destructive. A meter and scene must read the very same frame.
async function poll() {
  if (busy || !receivers.size) return;
  busy = true;
  const started = performance.now();
  const pending = [...receivers];
  try {
    const frame = await listening.levels();
    for (const sub of pending) if (receivers.has(sub)) sub.draw(frame);
  } catch {
    for (const sub of pending) if (receivers.delete(sub)) sub.failed();
  } finally {
    busy = false;
    if (receivers.size) {
      const fps = Math.max(...Array.from(receivers, (s) => s.fps));
      // The IPC round trip and rendering already consumed part of this frame.
      // Never queue catch-up draws when the renderer is overloaded.
      const interval = 1000 / fps;
      const elapsed = performance.now() - started;
      timer = window.setTimeout(
        poll,
        Math.ceil(elapsed >= interval ? interval : interval - elapsed),
      );
    }
  }
}
export function subscribeAudio(sub: Subscription) {
  receivers.add(sub);
  if (receivers.size === 1) void poll();
  return () => {
    receivers.delete(sub);
    if (!receivers.size) window.clearTimeout(timer);
  };
}

export function useAudioMotion() {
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
  return {
    fps,
    visible,
    reduced,
    running: snapshot?.status === "playing" && visible && fps > 0 && !reduced,
  };
}

const clamp = (x: number) => Math.max(0, Math.min(x, 1));
export function motionEnvelope(decay: number) {
  let average = 0,
    lastBass = 0,
    recentPeak = 0,
    cooldown = 0,
    previousStrength = 0,
    impact = 0,
    shimmer = 0,
    sway = 0,
    phase = 0;
  return (frame: AudioFrame, ms: number) => {
    const [sub, bass, lower, mid, high, air] = frame.bands.map((x) => x ?? 0);
    const rms = frame.rms ?? 0;
    const low = rms < 0.0001 ? 0 : Math.hypot(sub, bass);
    // Compare the leading edge to both the sustained bass and recent loudest
    // hit. The peak follows changes in mastering level without treating a
    // long held note as a stream of kicks.
    cooldown = Math.max(0, cooldown - ms);
    recentPeak = Math.max(low, recentPeak * Math.exp(-ms / 2400));
    const rise = clamp(((low - lastBass) / (0.001 + low)) * 3.2);
    const contrast = clamp((low - average) / (0.001 + recentPeak * 0.69));
    const weight = clamp((low / (0.001 + rms)) * 1.5);
    const strength = rise * contrast * weight;
    // Let a rising transient cross into a stronger tier before locking it.
    // This avoids swallowing the peak of a rounded kick on its first frame.
    const upgrade =
      (previousStrength < 0.33 && strength >= 0.33) ||
      (previousStrength < 0.68 && strength >= 0.68);
    const attack =
      (cooldown === 0 || upgrade) && strength > 0.11 ? strength : 0;
    if (attack) {
      cooldown = 140;
      previousStrength = attack;
    }
    lastBass = low;
    average += (low - average) * (1 - Math.exp(-ms / 560));
    impact = Math.max(
      impact * Math.exp((-3 * ms) / decay),
      attack * (1 - Math.exp(-ms / 36)),
    );
    const bright =
      clamp((high + air) / (0.005 + rms)) *
      clamp((frame.centroidHz ?? 0) / 2200);
    shimmer += (bright - shimmer) * (1 - Math.exp(-ms / 120));
    const body = clamp(Math.sqrt(lower + mid + low * 0.23) * 1.5);
    sway +=
      (clamp((frame.width ?? 0) * body + body * 0.5) - sway) *
      (1 - Math.exp(-ms / 240));
    phase += ms * 0.0016 * body;
    return { hit: impact, attack, shimmer, sway, phase };
  };
}
