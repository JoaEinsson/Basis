import { it, expect } from "vitest";
import { playlistWindow, queueLimit } from "./playlistPlayback";
it("plays the requested occurrence, excluding unavailable rows", () => {
  const row = { track: { id: "a" } };
  const items = [row, { track: null }, row];
  expect(playlistWindow(items, 2)).toEqual({ ids: ["a", "a"], startIndex: 1 });
  expect(playlistWindow(items, 1)).toBeNull();
  expect(playlistWindow(items, 7)).toBeNull();
});
it("keeps the right chapter when the same recording occurs twice", () => {
  const row = (start: number, title: string, end?: number) => ({
    track: { id: "disc" },
    item: {
      path: "disc.flac",
      cue_ms: start,
      cue_end_ms: end,
      hint: {
        title,
        artist: null,
        album: null,
        track_no: null,
        disc_no: null,
        duration_ms: 32000,
      },
    },
  });
  expect(
    playlistWindow(
      [
        row(15000, "Finale"),
        { track: null },
        row(0, "Intro", 15000),
        { track: { id: "single" } },
      ],
      2,
    ),
  ).toEqual({
    ids: ["disc", "disc", "single"],
    startIndex: 1,
    chapters: [
      { startMs: 15000, endMs: null, title: "Finale" },
      { startMs: 0, endMs: 15000, title: "Intro" },
      null,
    ],
  });
});
it("starts a bounded queue at a selected row beyond the first window", () => {
  const items = Array.from({ length: queueLimit + 5 }, (_, i) => ({
    track: { id: String(i) },
  }));
  expect(playlistWindow(items)?.ids).toHaveLength(queueLimit);
  expect(playlistWindow(items, queueLimit + 3)).toEqual({
    ids: ["10003", "10004"],
    startIndex: 0,
  });
});
