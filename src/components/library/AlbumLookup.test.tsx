import { fireEvent, render, screen } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { AlbumLookup, alignAlbum } from "./AlbumLookup";

const api = vi.hoisted(() => ({
  editions: vi.fn(),
  edition: vi.fn(),
  artwork: vi.fn(),
  picture: vi.fn(),
}));
vi.mock("../../lib/tauri", () => ({ metadataApi: api }));
const row = {
  id: "a",
  path: "private/a.wav",
  original: {
    title: "Original",
    artist: "Local",
    album: "Record",
    track: "01",
    labels: "private",
  },
  changes: {},
  durationMs: 90000,
  artworkKey: null,
};
const track = {
  fields: {
    title: "New",
    albumArtist: "Artist",
    disc: "1",
    track: "1",
    releaseId: "edition",
  },
  seconds: 90,
};
it("only aligns unique compatible positions and does not infer a missing disc on multi-disc releases", () => {
  const two = { ...track, fields: { ...track.fields, disc: "2" } };
  expect(alignAlbum([row], [track])).toEqual([0]);
  expect(alignAlbum([row, row], [track])).toEqual([-1, -1]);
  expect(alignAlbum([row], [track, two])).toEqual([-1]);
  expect(
    alignAlbum([{ ...row, changes: { disc: "2" } }], [track, two]),
  ).toEqual([1]);
  expect(alignAlbum([{ ...row, durationMs: 70000 }], [track])).toEqual([-1]);
  expect(
    alignAlbum([{ ...row, changes: { releaseId: "other" } }], [track]),
  ).toEqual([-1]);
});
it("requests only public search terms, stages selected matches and previews the requested picture before applying", async () => {
  const onChange = vi.fn(),
    onCover = vi.fn();
  api.editions.mockResolvedValue([
    { id: "edition", title: "Record", artist: "Artist", details: "BR · CD" },
  ]);
  api.edition.mockResolvedValue([track]);
  api.artwork.mockResolvedValue([
    { id: "28", types: ["Front"], sizes: [250, 500] },
  ]);
  api.picture.mockResolvedValue({
    image: "data:image/png;base64,",
    digest: "example",
  });
  render(<AlbumLookup rows={[row]} onChange={onChange} onCover={onCover} />);
  expect(api.editions).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Find editions"));
  fireEvent.change(await screen.findByLabelText("Album edition"), {
    target: { value: "edition" },
  });
  expect(api.editions).toHaveBeenCalledWith("Record", "Local");
  fireEvent.click(await screen.findByText("Add to draft (1)"));
  expect(onChange.mock.calls[0][0][0].changes).toEqual({
    albumArtist: "Artist",
    disc: "1",
    releaseId: "edition",
  });
  fireEvent.click(screen.getByRole("switch"));
  fireEvent.click(screen.getByText("Add to draft (1)"));
  expect(onChange.mock.calls[1][0][0].changes.title).toBe("New");
  fireEvent.click(screen.getByText("Browse artwork"));
  fireEvent.change(await screen.findByLabelText("Resolution"), {
    target: { value: "250" },
  });
  fireEvent.click(screen.getByText("Preview cover"));
  const confirm = await screen.findByText("Use cover for selection");
  expect(onCover).not.toHaveBeenCalled();
  expect(api.picture).toHaveBeenCalledWith("edition", "28", 250);
  fireEvent.click(confirm);
  expect(onCover).toHaveBeenCalledTimes(1);
});
