import { fireEvent, render, screen } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { MetadataLookup, uniqueMatch } from "./MetadataLookup";
const lookup = vi.hoisted(() => vi.fn());
vi.mock("../../lib/tauri", () => ({ metadataApi: { lookup } }));
const pick = {
  fields: { artist: "New", album: "First" },
  score: 100,
  edition: "Edition A",
};
it("requires a unique high-scoring match for batch fill", () => {
  expect(uniqueMatch([pick, pick])).toBeUndefined();
  expect(uniqueMatch([{ ...pick, score: 65 }])).toBeUndefined();
  expect(uniqueMatch([pick])).toBe(pick);
});
it("makes no automatic request and only transfers selected suggestions to the draft", async () => {
  const onChange = vi.fn();
  const row = {
    id: "1",
    path: "private/001.wav",
    original: { artist: "Local", title: "Example" },
    durationMs: 60000,
    changes: {},
    artworkKey: null,
  };
  lookup.mockResolvedValue({ items: [pick], cached: false });
  render(<MetadataLookup rows={[row]} onChange={onChange} onCover={vi.fn()} />);
  fireEvent.click(screen.getByText("MusicBrainz"));
  expect(lookup).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Search MusicBrainz"));
  fireEvent.click(await screen.findByText("Select blanks"));
  fireEvent.click(screen.getByText("Use selection"));
  expect(lookup).toHaveBeenCalledWith(
    { title: "Example", artist: "Local", album: "", durationMs: 60000 },
    false,
  );
  expect(onChange).toHaveBeenCalledWith([
    { ...row, changes: { album: "First" } },
  ]);
});
