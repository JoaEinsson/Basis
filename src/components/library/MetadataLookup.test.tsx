import { act, fireEvent, render, screen } from "@testing-library/react";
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
  const replace = await screen.findByRole("switch", {
    name: "Replace existing values",
  });
  expect(replace).not.toBeChecked();
  expect(screen.getByRole("checkbox", { name: /Artist/ })).toBeDisabled();
  expect(screen.getByRole("checkbox", { name: /Album/ })).toBeChecked();
  fireEvent.click(screen.getByText("Use selection"));
  expect(lookup).toHaveBeenCalledWith(
    { title: "Example", artist: "Local", album: "", durationMs: 60000 },
    false,
  );
  expect(onChange).toHaveBeenCalledWith([
    { ...row, changes: { album: "First" } },
  ]);
  fireEvent.click(replace);
  expect(screen.getByRole("checkbox", { name: /Artist/ })).toBeChecked();
  fireEvent.click(screen.getByText("Use selection"));
  expect(onChange).toHaveBeenLastCalledWith([
    { ...row, changes: { album: "First", artist: "New" } },
  ]);
});

it("fills each track from its own match, skipping ties and conflicting editions", async () => {
  const onChange = vi.fn();
  const rows = ["A", "B", "C", "D"].map((id) => ({
    id,
    path: id + ".flac",
    original: { title: id, album: "Album", date: "2020" },
    durationMs: 60000,
    changes: { rating: "5", releaseId: id === "D" ? "other" : "release" },
    artworkKey: null,
  }));
  for (const row of rows) {
    const match = {
      ...pick,
      fields: { recordingId: row.id, releaseId: "release", date: "2021" },
    };
    lookup.mockResolvedValueOnce({
      items: row.id === "C" ? [match, match] : [match],
      cached: false,
    });
  }
  render(<MetadataLookup rows={rows} onChange={onChange} onCover={vi.fn()} />);
  fireEvent.click(screen.getByText("MusicBrainz"));
  fireEvent.click(screen.getByText("Search 4 tracks on MusicBrainz"));
  const fill = await screen.findByText("Autofill matched tracks");
  expect(onChange).not.toHaveBeenCalled();
  fireEvent.click(fill);
  expect(onChange).toHaveBeenLastCalledWith(
    rows.slice(0, 2).map((row) => ({
      ...row,
      changes: { ...row.changes, recordingId: row.id },
    })),
  );
  fireEvent.click(screen.getByRole("switch"));
  fireEvent.click(fill);
  expect(onChange).toHaveBeenLastCalledWith(
    rows.slice(0, 2).map((row) => ({
      ...row,
      changes: { ...row.changes, recordingId: row.id, date: "2021" },
    })),
  );
  expect(screen.getByText("Updated: 2 · Skipped: 2")).toBeInTheDocument();
});

it("honors field exclusions across tracks and keeps manual edits and personal data", async () => {
  const onChange = vi.fn();
  const rows = ["a", "b"].map((id) => ({
    id,
    path: id + ".wav",
    original: { artist: "Original", date: "2010" },
    durationMs: 60000,
    changes: { artist: "Saved", rating: "5", labels: "Mine" },
    artworkKey: null,
  }));
  lookup.mockResolvedValue({
    items: [
      {
        ...pick,
        fields: {
          artist: "Artist",
          album: "Album",
          date: "2022",
          title: " ",
          labels: "Provider",
          rating: "1",
          cover: "external",
        },
      },
    ],
    cached: true,
  });
  const props = { onChange, onCover: vi.fn() };
  const { rerender } = render(<MetadataLookup rows={rows} {...props} />);
  fireEvent.click(screen.getByText("MusicBrainz"));
  fireEvent.click(screen.getByText("Search 2 tracks on MusicBrainz"));
  const fill = await screen.findByText("Autofill matched tracks");
  fireEvent.click(screen.getByRole("switch"));
  fireEvent.click(screen.getByRole("checkbox", { name: /Artist/ }));
  const tracks = screen.getByLabelText("Track results");
  fireEvent.change(tracks, { target: { value: "1" } });
  expect(screen.getByRole("checkbox", { name: /Artist/ })).toBeChecked();
  fireEvent.change(tracks, { target: { value: "0" } });
  expect(screen.getByRole("checkbox", { name: /Artist/ })).not.toBeChecked();
  const edited = { ...rows[0], changes: { ...rows[0].changes, date: "2024" } };
  rerender(<MetadataLookup rows={[edited, rows[1]]} {...props} />);
  expect(screen.getByRole("checkbox", { name: /Release date/ })).toBeDisabled();
  fireEvent.click(screen.getByText("Use selection"));
  const first = { ...edited, changes: { ...edited.changes, album: "Album" } };
  expect(onChange).toHaveBeenCalledWith([first]);
  fireEvent.click(fill);
  expect(onChange).toHaveBeenLastCalledWith([
    first,
    {
      ...rows[1],
      changes: {
        ...rows[1].changes,
        artist: "Artist",
        album: "Album",
        date: "2022",
      },
    },
  ]);
  fireEvent.click(screen.getByText("Refresh"));
  expect(await screen.findByRole("switch")).not.toBeChecked();
});

it("ignores results after cancel and never applies incomplete batches", async () => {
  let finish!: (value: unknown) => void;
  lookup.mockResolvedValueOnce({ items: [pick] }).mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  const rows = ["a", "b"].map((id) => ({
    id,
    path: id,
    original: { artist: "Old" },
    changes: {},
    durationMs: null,
    artworkKey: null,
  }));
  const onChange = vi.fn();
  render(<MetadataLookup rows={rows} onChange={onChange} onCover={vi.fn()} />);
  fireEvent.click(screen.getByText("MusicBrainz"));
  fireEvent.click(screen.getByText("Search 2 tracks on MusicBrainz"));
  fireEvent.click(await screen.findByRole("switch"));
  expect(screen.queryByText("Autofill matched tracks")).toBeNull();
  fireEvent.click(screen.getByText("Cancel search"));
  await act(async () => finish({ items: [pick] }));
  expect(screen.queryByRole("switch")).toBeNull();
  expect(onChange).not.toHaveBeenCalled();
});
