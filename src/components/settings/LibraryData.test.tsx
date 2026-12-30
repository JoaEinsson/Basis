import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { LibraryData } from "./LibraryData";
import { libraryData, choosePlaylistTrack } from "../../lib/tauri";
import type { LibrarySummary } from "../../lib/types";

vi.mock("../../lib/tauri", () => ({
  choosePlaylistTrack: vi.fn(),
  libraryData: {
    missing: vi.fn(),
    reconnect: vi.fn(),
    check: vi.fn(),
    select: vi.fn(),
    restore: vi.fn(),
    backup: vi.fn(),
  },
  rebuildLibrary: vi.fn(),
}));

const library: LibrarySummary = {
  rootPath: "C:/Music",
  rootInstanceHash: "one",
  libraryId: "library",
  trackCount: 2,
  status: "ready",
};
const button = (name: string) => screen.getByRole("button", { name });
const show = () => render(<LibraryData library={library} disabled={false} />);
beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(libraryData.select).mockResolvedValue({
    token: "selection",
    path: "D:/Copy",
  });
  vi.mocked(libraryData.restore).mockResolvedValue(null);
});

it("requires confirmation after selecting a backup and discards a cancelled selection", async () => {
  show();
  fireEvent.click(button("Restore backup…"));
  const dialog = within(await screen.findByRole("dialog"));
  expect(dialog.getByText("D:/Copy")).toBeVisible();
  expect(dialog.getByText(library.rootPath)).toBeVisible();
  expect(libraryData.restore).not.toHaveBeenCalled();
  fireEvent.keyDown(dialog.getByText("Cancel"), { key: "Escape" });
  expect(libraryData.restore).toHaveBeenCalledWith("selection", false);
  expect(screen.queryByRole("dialog")).toBeNull();

  vi.mocked(libraryData.select).mockResolvedValue({
    token: "another",
    path: "D:/Copy2",
  });
  vi.mocked(libraryData.restore).mockResolvedValue(
    "C:/Music/.basis-recovery/previous",
  );
  fireEvent.click(button("Restore backup…"));
  fireEvent.click(
    within(await screen.findByRole("dialog")).getByText("Restore"),
  );
  expect(libraryData.restore).toHaveBeenCalledWith("another", true);
  expect(
    await screen.findByText("C:/Music/.basis-recovery/previous"),
  ).toBeVisible();
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("reports damaged files and keeps a cancelled backup from reporting success", async () => {
  vi.mocked(libraryData.check).mockResolvedValue({
    issues: ["events/log:1", "a.flac"],
    files: 2,
    scanFailures: 1,
  });
  vi.mocked(libraryData.backup)
    .mockResolvedValueOnce(null)
    .mockResolvedValueOnce("D:/Copies/Basis");
  show();
  fireEvent.click(button("Check integrity"));
  expect(await screen.findByText("events/log:1")).toBeVisible();
  expect(screen.getByText("Unreadable tracks · 1")).toBeVisible();
  fireEvent.click(button("Create backup…"));
  expect(button("Restore backup…")).toBeDisabled();
  expect(await screen.findByText("events/log:1")).toBeVisible();
  expect(screen.queryByText("Backup saved in")).toBeNull();
  fireEvent.click(button("Create backup…"));
  expect(await screen.findByText("D:/Copies/Basis")).toBeVisible();
  expect(libraryData.backup).toHaveBeenCalledWith(library);
});

it("keeps rejected backups out of the confirmation flow and allows a retry", async () => {
  vi.mocked(libraryData.select).mockRejectedValueOnce(
    new Error("This backup belongs to another library."),
  );
  vi.mocked(libraryData.restore).mockRejectedValueOnce(
    new Error("The backup is incomplete or damaged."),
  );
  show();
  fireEvent.click(button("Restore backup…"));
  expect(await screen.findByRole("alert")).toHaveTextContent("another library");
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(button("Restore backup…"));
  fireEvent.click(
    within(await screen.findByRole("dialog")).getByText("Restore"),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent("damaged");
  expect(button("Restore backup…")).toBeEnabled();
});

it("never assumes which duplicate to use and rejects a reused destination", async () => {
  vi.mocked(libraryData.missing).mockResolvedValue({
    tracks: [
      { path: "old.flac", candidates: ["one.flac", "two.flac"] },
      { path: "old2.flac", candidates: [] },
    ],
    more: false,
  });
  vi.mocked(choosePlaylistTrack).mockResolvedValue({
    path: "two.flac",
    hint: {
      album: null,
      artist: null,
      title: null,
      disc_no: null,
      track_no: null,
      duration_ms: null,
    },
  });
  vi.mocked(libraryData.reconnect).mockResolvedValue("D:/saved");
  show();
  fireEvent.click(button("Check for missing tracks"));
  await screen.findByText("two.flac");
  expect(button("Reconnect (0)")).toBeDisabled();
  fireEvent.click(button("two.flac"));
  fireEvent.click(button("Choose a file for old2.flac"));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "only be selected once",
  );
  expect(button("Reconnect (2)")).toBeDisabled();
  fireEvent.click(button("one.flac"));
  expect(libraryData.reconnect).not.toHaveBeenCalled();
  fireEvent.click(button("Reconnect (2)"));
  expect(await screen.findByText("D:/saved")).toBeVisible();
  expect(libraryData.reconnect).toHaveBeenCalledWith(library, [
    { from: "old.flac", to: "one.flac" },
    { from: "old2.flac", to: "two.flac" },
  ]);
});

it("handles an empty review, a retry, and paging by the last missing path", async () => {
  vi.mocked(libraryData.missing)
    .mockRejectedValueOnce(new Error("Unavailable"))
    .mockResolvedValueOnce({
      tracks: [{ path: "first.flac", candidates: [] }],
      more: true,
    })
    .mockResolvedValueOnce({ tracks: [], more: false });
  show();
  fireEvent.click(button("Check for missing tracks"));
  fireEvent.click(await screen.findByText("Try again"));
  await screen.findByText("first.flac");
  fireEvent.click(button("Next"));
  expect(await screen.findByText("No missing tracks found.")).toBeVisible();
  expect(libraryData.missing).toHaveBeenLastCalledWith(library, "first.flac");
  expect(button("Previous")).toBeEnabled();
});

it("disables all maintenance actions while the index is being rebuilt", () => {
  render(<LibraryData library={library} disabled />);
  for (const action of screen.getAllByRole("button"))
    expect(action).toBeDisabled();
});
