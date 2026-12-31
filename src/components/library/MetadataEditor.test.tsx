import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { openEditor } from "../../lib/metadata";
import { MetadataEditor } from "./MetadataEditor";

const save = vi.hoisted(() => vi.fn());
vi.mock("../../lib/tauri", () => ({
  metadataApi: {
    save,
    read: async (ids: string[]) => ({
      revision: "revision",
      tracks: ids.map((id) => ({
        id,
        path: id + ".flac",
        original: { title: id, album: "Original" },
        changes: {},
      })),
    }),
  },
}));
vi.mock("../shell/LibraryContext", () => ({
  useLibraryContext: () => ({ library: null }),
}));
vi.mock("./MetadataLookup", () => ({ MetadataLookup: () => null }));
vi.mock("./ArtworkPlaceholder", () => ({ ArtworkPlaceholder: () => null }));
vi.mock("./FilenameTool", () => ({ FilenameTool: () => null }));

it("preserves credit separators and keeps the actions outside the scroll area", async () => {
  render(<MetadataEditor />);
  act(() => openEditor(["one", "two"]));
  const artist = await screen.findByLabelText("Artist");
  const albumArtist = screen.getByLabelText("Album artist");
  const body = artist.closest(".metadata-scroll");
  expect(body).toContainElement(albumArtist);
  expect(albumArtist).toHaveAttribute("spellcheck", "false");
  expect(screen.getByLabelText("Comment")).toHaveAttribute(
    "spellcheck",
    "true",
  );
  const credit = "Bullet For My Valentine; Komorebi";
  fireEvent.change(artist, { target: { value: credit } });
  const review = screen.getByRole("button", { name: "Review" });
  expect(body).not.toContainElement(review);
  fireEvent.click(review);
  expect(screen.getByText(credit)).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Back" }));
  expect(screen.getByLabelText("Artist")).toHaveValue(credit);
});

it("reviews shared changes once, keeps per-track exceptions and saves only after approval", async () => {
  render(<MetadataEditor />);
  act(() => openEditor(["one", "two"]));
  fireEvent.change(await screen.findByLabelText("Album"), {
    target: { value: "Edition" },
  });
  fireEvent.change(screen.getByLabelText("Title"), {
    target: { value: "New title" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  expect(screen.getByText("All 2 tracks")).toBeVisible();
  expect(screen.getByText("Edition")).toBeVisible();
  fireEvent.click(
    screen.getByRole("button", { name: "Undo Album for All tracks" }),
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Undo Title for one.flac" }),
  );
  expect(save).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  expect(save).toHaveBeenCalledWith(
    [
      expect.objectContaining({ changes: {} }),
      expect.objectContaining({ changes: { title: "New title" } }),
    ],
    "revision",
    false,
  );
});
