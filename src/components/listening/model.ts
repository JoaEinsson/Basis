import { tr } from "../../lib/i18n";
import { useCallback, useEffect, useRef, useState } from "react";
import { create } from "zustand";
import type {
  LyricsLine,
  ListeningSheet,
  ListeningNotes,
} from "../../lib/types";
import { listening } from "../../lib/tauri";
import { isTauri } from "@tauri-apps/api/core";

export const preferenceKey = "basis.listening.v1";
export const defaults = {
  ambient: true,
  layout: "split",
  scale: 1,
  spacing: 1,
  align: "auto",
  weight: "strong",
  font: "display",
  blur: false,
  waveform: true,
  fps: 24,
  upNext: false,
  top: true,
  twoLines: true,
  transparent: true,
};
export type Options = typeof defaults;
function preferences() {
  const result = { ...defaults };
  try {
    const record = JSON.parse(localStorage.getItem(preferenceKey) ?? "{}");
    for (const [key, value] of Object.entries(defaults)) {
      if (typeof record[key] === typeof value)
        Object.assign(result, { [key]: record[key] });
    }
  } catch {
    return result;
  }
  if (!["display", "mono", "ui"].includes(result.font)) result.font = "display";
  if (!["focus", "split"].includes(result.layout)) result.layout = "split";
  if (!["left", "auto", "center", "right"].includes(result.align))
    result.align = "auto";
  if (!["normal", "medium", "strong"].includes(result.weight))
    result.weight = "strong";
  if (![0, 15, 24, 30].includes(result.fps)) result.fps = 0;
  result.scale = Math.min(1.8, Math.max(0.8, result.scale));
  result.spacing = Math.min(2, Math.max(0.6, result.spacing));
  return result;
}
export const useOptions = create<Options>(() => preferences());
export function configure(patch: Partial<Options>) {
  useOptions.setState(patch);
  try {
    localStorage.setItem(preferenceKey, JSON.stringify(useOptions.getState()));
  } catch {
    /* Session only. */
  }
}
window.addEventListener("storage", (event) => {
  if (event.key === preferenceKey) useOptions.setState(preferences());
});

export const usePreview = create<{
  origin?: { box: DOMRect; id: string; now: number };
  trackId?: string;
  lines: LyricsLine[];
  offset: number;
}>(() => ({ lines: [], offset: 0 }));
export function lineIndex(
  lines: readonly { timestampMs: number }[],
  position: number,
) {
  let low = 0,
    high = lines.length;
  while (low < high) {
    const mid = (low + high) >>> 1;
    if (lines[mid].timestampMs <= position) low = mid + 1;
    else high = mid;
  }
  return low - 1;
}
export function errorText(e: unknown) {
  return e instanceof Error
    ? e.message
    : typeof e === "string"
      ? e
      : tr("Could not complete this action.");
}
export function useSheet(trackId?: string) {
  const current = useRef(trackId);
  current.current = trackId;
  const [result, setResult] = useState<{ id: string; data: ListeningSheet }>();
  const [error, setError] = useState("");
  const [version, setVersion] = useState(0);
  useEffect(() => {
    if (
      !trackId ||
      !(isTauri() || document.documentElement.dataset.visualFixture)
    )
      return;
    let active = true;
    setError("");
    const reload = () => setVersion((v) => v + 1);
    const onChange = (event: Event) => {
      const paths = (event as CustomEvent<{ changedPaths?: string[] }>).detail
        ?.changedPaths;
      if (
        !paths?.length ||
        paths.some((p) => p.startsWith(".musiclib/lyrics/listening/"))
      )
        reload();
    };
    const changed = (e: StorageEvent) => {
      if (e.key === "basis.listening.changed") reload();
    };
    window.addEventListener("storage", changed);
    window.addEventListener("basis:lyrics-changed", onChange);
    void listening
      .notes(trackId)
      .then((data) => {
        if (active) setResult({ id: trackId, data });
      })
      .catch((e) => {
        if (active) setError(errorText(e));
      });
    return () => {
      active = false;
      window.removeEventListener("storage", changed);
      window.removeEventListener("basis:lyrics-changed", onChange);
    };
  }, [trackId, version]);
  const data = result?.id === trackId ? result?.data : undefined;
  const save = useCallback(
    async (patch: Partial<ListeningNotes>) => {
      if (!data || !trackId)
        throw new Error(tr("Reopen the track to load your notes."));
      const next = await listening.notes(trackId, { ...data.notes, ...patch });
      if (current.current === trackId) {
        setResult({ id: trackId, data: next });
        setError("");
      }
      try {
        localStorage.setItem(
          "basis.listening.changed",
          JSON.stringify([trackId, next.notes.revision]),
        );
      } catch {
        /* Optional cross-window refresh. */
      }
      return next;
    },
    [data, trackId],
  );
  return { data, error, save };
}
export type Sheet = ReturnType<typeof useSheet>;

export function stamp(ms: number) {
  const n = Math.min(4294967295, Math.max(0, Math.round(ms)));
  return (
    String(Math.floor(n / 60000)).padStart(2, "0") +
    ":" +
    String(Math.floor(n / 1000) % 60).padStart(2, "0") +
    "." +
    String(n % 1000).padStart(3, "0")
  );
}
export function renderLrc(lines: LyricsLine[], offset = 0, drift = 0) {
  const first = lines[0]?.timestampMs ?? 0;
  const span = (lines.at(-1)?.timestampMs ?? first) - first;
  const time = (ms: number) =>
    stamp(ms + offset + (span ? ((ms - first) * drift) / span : 0));
  return lines
    .map(
      (l) =>
        "[" +
        time(l.timestampMs) +
        "]" +
        (l.words?.length
          ? l.words
              .map((w) => "<" + time(w.timestampMs) + ">" + w.text)
              .join("")
          : l.text),
    )
    .join("\n");
}

export function translationsFor(
  lines: LyricsLine[],
  translation: LyricsLine[],
) {
  const map = new Map<number, string>();
  for (const row of translation) {
    const i = lineIndex(lines, row.timestampMs);
    const index =
      i < 0 ||
      Math.abs((lines[i + 1]?.timestampMs ?? Infinity) - row.timestampMs) <
        Math.abs(lines[i].timestampMs - row.timestampMs)
        ? i + 1
        : i;
    if (
      lines[index] &&
      Math.abs(lines[index].timestampMs - row.timestampMs) <= 1500
    )
      map.set(index, row.text);
  }
  return map;
}
