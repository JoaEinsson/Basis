import { it, expect } from "vitest";
import { playlistWindow, queueLimit } from "./playlistPlayback";
it("plays the requested occurrence, excluding unavailable rows", () => {
  const row = { track: { id: "a" } };
  const items = [row, { track: null }, row];
  expect(playlistWindow(items, 2)).toEqual({ ids: ["a", "a"], startIndex: 1 });
  expect(playlistWindow(items, 1)).toBeNull();
  expect(playlistWindow(items, 7)).toBeNull();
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
