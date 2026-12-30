import { describe, it, expect } from "vitest";
import {
  patch,
  fromFilename,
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
  it("extracts a numbered filename and keeps delimiters inside the title", () => {
    const original = { ...row, path: "Artist/Record/02 - Side A - Live.flac" };
    expect(fromFilename(original, "folders", false)?.changes).toEqual({
      track: "2",
      album: "Record",
    });
    expect(fromFilename(original, "folders", true)?.changes).toEqual({
      artist: "Artist",
      track: "2",
      album: "Record",
      title: "Side A - Live",
    });
    expect(
      fromFilename({ ...row, path: "2-03. Açúcar.flac" }, "disc", true)
        ?.changes,
    ).toEqual({ disc: "2", track: "3", title: "Açúcar" });
    expect(
      fromFilename({ ...row, path: "00. Bad.mp3" }, "numbered", true),
    ).toBeUndefined();
    expect(fromFilename(row, "artist", true)).toBeUndefined();
    expect(
      fromFilename(
        { ...row, path: "OK - Title.mp3", changes: { title: "" } },
        "artist",
        false,
      )?.changes.title,
    ).toBe("");
  });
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
