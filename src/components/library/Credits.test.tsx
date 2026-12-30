import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, it, expect, vi } from "vitest";
import { Credits } from "./Credits";
import { creditApi, metadataApi } from "../../lib/tauri";

vi.mock("../../lib/tauri", () => ({
  creditApi: { read: vi.fn(), apply: vi.fn(), lookup: vi.fn() },
  metadataApi: { lookup: vi.fn() },
}));
vi.mock("../shell/LibraryContext", () => ({
  useLibraryContext: () => ({
    library: { libraryId: "one", rootInstanceHash: "abc" },
  }),
}));
const row = {
  id: "1",
  path: "Private/01.wav",
  original: {
    title: "One",
    artist: "Ana",
    recordingId: "rec",
    labels: "local",
  },
  changes: {},
  artworkKey: null,
  durationMs: 20000,
};
const credit = {
  name: "Ana",
  role: "composer",
  detail: "",
  artistId: "author",
};
const sheet = { path: row.path, items: [credit], revision: "rev", undo: null };
const click = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));
function enter(name: string, value: string) {
  fireEvent.change(screen.getByLabelText(name), { target: { value } });
}
beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(creditApi.read).mockResolvedValue(sheet);
});
it("includes only reviewed credits and leaves identity behind on rename", async () => {
  vi.mocked(creditApi.apply).mockResolvedValue({
    ...sheet,
    undo: sheet.items,
    items: [{ ...credit, name: "Mia", artistId: null }],
  });
  render(<Credits rows={[row]} back={vi.fn()} />);
  await screen.findByText("Ana");
  expect(creditApi.lookup).not.toHaveBeenCalled();
  click("Edit credit for Ana");
  enter("Name", "Mia");
  click("Done");
  click("Review");
  expect(creditApi.apply).not.toHaveBeenCalled();
  expect(screen.getByText("Ana")).toBeInTheDocument();
  click("Save changes");
  await screen.findByText("Undo");
  expect(creditApi.apply).toHaveBeenCalledWith(expect.anything(), "1", sheet, {
    action: "replace",
    items: [{ ...credit, name: "Mia", artistId: null }],
  });
  click("Undo");
  expect(creditApi.apply).toHaveBeenCalledTimes(1);
  click("Undo");
  await screen.findByRole("button", { name: "Edit credit for Mia" });
  expect(creditApi.apply).toHaveBeenLastCalledWith(
    expect.anything(),
    "1",
    expect.anything(),
    { action: "undo" },
  );
});
it("fetches by recording ID on demand, ignores duplicates and allows discarding a selection", async () => {
  vi.mocked(creditApi.lookup).mockResolvedValue([
    credit,
    { ...credit, role: "instrument", detail: "Bass" },
  ]);
  const back = vi.fn();
  render(<Credits rows={[row]} back={back} />);
  await screen.findByText("Ana");
  click("MusicBrainz");
  const choice = await screen.findByRole("checkbox", { name: /Bass/ });
  expect(screen.getAllByRole("checkbox")).toHaveLength(1);
  expect(creditApi.lookup).toHaveBeenCalledWith("rec");
  expect(metadataApi.lookup).not.toHaveBeenCalled();
  fireEvent.click(choice);
  click("Use selection");
  click("Back");
  click("Discard");
  expect(back).toHaveBeenCalledOnce();
  expect(creditApi.apply).not.toHaveBeenCalled();
});
it("prevents duplicates and never submits blank roles", async () => {
  render(<Credits rows={[row]} back={vi.fn()} />);
  await screen.findByText("Ana");
  click("Add credit");
  enter("Name", " ana ");
  expect(screen.getByRole("button", { name: "Done" })).toBeDisabled();
  enter("Role", "");
  expect(screen.getByRole("button", { name: "Done" })).toBeDisabled();
  enter("Custom role", "Artwork");
  click("Done");
  click("Review");
  expect(screen.getByText("Artwork")).toBeInTheDocument();
});
it("can retry after an unavailable library and rejects a mismatched path", async () => {
  vi.mocked(creditApi.read).mockResolvedValueOnce({
    ...sheet,
    path: "elsewhere.wav",
  });
  render(<Credits rows={[row]} back={vi.fn()} />);
  await screen.findByRole("alert");
  click("Retry");
  await screen.findByText("Ana");
  expect(creditApi.read).toHaveBeenCalledTimes(2);
});
