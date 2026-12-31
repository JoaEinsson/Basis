import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { ImportPlaylist, ExportPlaylist } from "./Transfer";
const api = vi.hoisted(() => ({
  previewImport: vi.fn(),
  finishImport: vi.fn(),
  copyPlaylist: vi.fn(),
  exchangePlaylist: vi.fn(),
}));
vi.mock("../../lib/tauri", () => api);
it("previews a library export, rejects empty lists and applies only the selected one", async () => {
  const done = vi.fn();
  api.previewImport.mockResolvedValue({
    token: "test",
    lists: [
      { name: "Library", matched: 0, skipped: 1, sample: [] },
      {
        name: "Mix",
        matched: 2,
        skipped: 1,
        unavailable: ["Old/missing.flac"],
        sample: ["Rock/a.flac", "Rock/b.flac"],
      },
    ],
  });
  api.finishImport.mockResolvedValue("new-list");
  render(<ImportPlaylist onImport={done} onError={vi.fn()} />);
  fireEvent.click(screen.getByText("Import Playlist"));
  await screen.findByText("No tracks found in this library");
  expect(screen.getByText("Import")).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Playlist"), {
    target: { value: "1" },
  });
  const missing = screen.getByText("missing.flac");
  expect(missing).toBeVisible();
  fireEvent.click(missing);
  expect(screen.getByText("Old/missing.flac")).toBeVisible();
  expect(screen.getByText("Rock/b.flac")).toBeVisible();
  expect(api.finishImport).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Import" }));
  await waitFor(() => expect(done).toHaveBeenCalledWith(1));
  expect(api.finishImport).toHaveBeenCalledWith("test", 1);
});
it("shows transfer progress, cancellation and retry without exporting a second playlist", async () => {
  api.copyPlaylist
    .mockResolvedValueOnce(null)
    .mockResolvedValueOnce({
      running: true,
      total: 5,
      done: 2,
      destination: "D:/Media",
    })
    .mockResolvedValueOnce({
      running: false,
      total: 5,
      done: 2,
      error: "Copy cancelled",
    });
  render(<ExportPlaylist id="p1" />);
  fireEvent.click(screen.getByText("Export Playlist"));
  await waitFor(() => expect(screen.getByText("Copy to device")).toBeEnabled());
  fireEvent.click(screen.getByText("Copy to device"));
  await screen.findByText("Copying 2 of 5");
  expect(screen.getByText("D:/Media")).toBeVisible();
  fireEvent.click(screen.getByText("Cancel copy"));
  await screen.findByText("Copy cancelled");
  expect(screen.getByText("2 of 5 processed")).toBeVisible();
  expect(api.copyPlaylist.mock.calls).toEqual([
    ["p1", "status"],
    ["p1", "start"],
    ["p1", "cancel"],
  ]);
  expect(api.exchangePlaylist).not.toHaveBeenCalled();
});
