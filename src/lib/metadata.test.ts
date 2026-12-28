import { describe, it, expect } from "vitest";
import {
  patch,
  splitGuests,
  titleCase,
  value,
  changedFields,
} from "./metadata";
const row = {
  id: "1",
  path: "track.wav",
  original: { title: "tWO words", artist: "A & B ft. Duo" },
  changes: {},
  artworkKey: null,
  durationMs: null,
};
describe("portable editor", () => {
  it("separates explicit guests without splitting joint credits", () => {
    const edited = splitGuests(row);
    expect(value(edited, "artist")).toBe("A & B");
    expect(value(edited, "guests")).toBe("Duo");
    expect(splitGuests(edited)).toBe(edited);
    expect(row.original.artist).toBe("A & B ft. Duo");
  });
  it("distinguishes clearing and reverting changes", () => {
    const edited = patch(titleCase(row), { artist: "", cover: "" });
    expect(value(edited, "artist")).toBe("");
    expect(value(edited, "title")).toBe("Two Words");
    expect(changedFields(row, edited)).toEqual(["title", "artist", "cover"]);
    expect(patch(edited, { title: null, artist: null, cover: null })).toEqual(
      row,
    );
  });
});
