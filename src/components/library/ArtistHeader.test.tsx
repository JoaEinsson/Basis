import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, it, expect, vi } from "vitest";
import { ArtistHeader } from "./ArtistHeader";
import { profileApi } from "../../lib/tauri";

vi.mock("../../lib/tauri", () => ({
  profileApi: {
    read: vi.fn(),
    save: vi.fn(),
    search: vi.fn(),
    photo: vi.fn(),
    source: vi.fn(),
  },
  metadataApi: { cover: vi.fn() },
}));
vi.mock("../shell/LibraryContext", () => ({
  useLibraryContext: () => ({
    library: { libraryId: "one", rootInstanceHash: "abc" },
  }),
}));
const artist = { name: "Noon", artistKey: "key", trackCount: 1, albumCount: 1 };
const current = { photo: null, bio: "Local text", article: null, credit: null };
const sheet = {
  current,
  revision: "rev",
  undo: null,
  image: null,
  undoImage: null,
};
const hit = {
  bio: "Two musicians",
  article: { language: "en" as const, title: "Noon", page: 22 },
  picture: "Noon.jpg",
};
const click = async (name: string) =>
  fireEvent.click(await screen.findByRole("button", { name }));
async function open() {
  render(<ArtistHeader artist={artist}>One album</ArtistHeader>);
  await click("Edit artist profile");
}
beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(profileApi.read).mockResolvedValue(sheet);
  vi.mocked(profileApi.search).mockResolvedValue([hit]);
});
it("keeps lookup optional and saves only the reviewed biography with attribution", async () => {
  const next = { ...current, bio: hit.bio, article: hit.article };
  vi.mocked(profileApi.save).mockResolvedValue({
    ...sheet,
    current: next,
    undo: current,
  });
  await open();
  await click("Find biography");
  expect(profileApi.search).not.toHaveBeenCalled();
  await click("Wikipedia");
  await click("Use biography");
  expect(profileApi.search).toHaveBeenCalledWith("en", "Noon");
  expect(profileApi.photo).not.toHaveBeenCalled();
  await click("Review");
  expect(profileApi.save).not.toHaveBeenCalled();
  await click("Save changes");
  expect(profileApi.save).toHaveBeenCalledWith("one", "abc", "Noon", "rev", {
    action: "replace",
    profile: next,
  });
  await click("Edit artist profile");
  await click("Undo");
  expect(screen.getByText("Local text")).toBeTruthy();
  vi.mocked(profileApi.save).mockResolvedValue(sheet);
  await click("Undo");
  expect(profileApi.save).toHaveBeenLastCalledWith(
    "one",
    "abc",
    "Noon",
    "rev",
    { action: "undo" },
  );
});
it("preserves an unsaved draft if the photo fails or a search has no hits", async () => {
  vi.mocked(profileApi.photo).mockRejectedValue(
    new Error("No reusable photo found."),
  );
  await open();
  fireEvent.change(screen.getByLabelText("Biography"), {
    target: { value: "Draft" },
  });
  await click("Find biography");
  await click("Wikipedia");
  await click("Preview photo");
  expect((await screen.findByRole("alert")).textContent).toBe(
    "No reusable photo found.",
  );
  vi.mocked(profileApi.search).mockResolvedValueOnce([]);
  await click("Wikipedia");
  await screen.findByText("No matches");
  await click("Back");
  expect(screen.getByDisplayValue("Draft")).toBeTruthy();
  await click("Cancel");
  await click("Keep editing");
  expect(screen.getByDisplayValue("Draft")).toBeTruthy();
  expect(profileApi.save).not.toHaveBeenCalled();
});
it("lets the user choose a photo independently of the article and shows stale edits", async () => {
  const credit = { creator: "Author", page: 1, license: "CC BY-SA 4.0" };
  vi.mocked(profileApi.photo).mockResolvedValue({
    preview: { digest: "new", image: "data:image/png;base64,WA==" },
    credit,
  });
  vi.mocked(profileApi.save).mockRejectedValue(
    new Error("Artist profile changed. Reopen the editor."),
  );
  await open();
  await click("Find biography");
  await click("Wikipedia");
  await click("Preview photo");
  await click("Review");
  await click("Save changes");
  await screen.findByRole("alert");
  expect(profileApi.save).toHaveBeenCalledWith("one", "abc", "Noon", "rev", {
    action: "replace",
    profile: { ...current, photo: "new", credit },
  });
  await click("Back");
  expect(screen.getByDisplayValue("Local text")).toBeTruthy();
});
