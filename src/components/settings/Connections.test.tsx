import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { Connections } from "./Connections";
const action = vi.hoisted(() => vi.fn());
vi.mock("../../lib/tauri", () => ({
  integrationAction: action,
  phoneRemote: async () => ({ addresses: [], devices: [] }),
}));
it("only reads local status on open and disables retry while private", async () => {
  const sharing = {
    private: false,
    mirrorFavorites: false,
    nowPlaying: true,
    excludedFolders: [],
    excludedArtists: [],
  };
  action
    .mockResolvedValueOnce({ sharing, pending: 2, lastFm: "Profile" })
    .mockResolvedValueOnce({
      sharing: { ...sharing, private: true },
      pending: 2,
      lastFm: "Profile",
    });
  render(<Connections />);
  fireEvent.click(
    await screen.findByRole("switch", { name: "Private listening" }),
  );
  await waitFor(() => expect(screen.getByText("Retry")).toBeDisabled());
  expect(action.mock.calls).toEqual([
    [{ action: "status" }],
    [{ action: "configure", sharing: { ...sharing, private: true } }],
  ]);
});

it("requires confirmation to discard pending listens", async () => {
  const status = {
    pending: 3,
    sharing: {
      private: false,
      nowPlaying: false,
      mirrorFavorites: false,
      excludedFolders: [],
      excludedArtists: [],
    },
  };
  action
    .mockClear()
    .mockResolvedValueOnce(status)
    .mockResolvedValue({ ...status, pending: 0 });
  render(<Connections />);
  async function open() {
    fireEvent.click(
      await screen.findByRole("button", { name: "Pending actions" }),
    );
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Clear pending listens" }),
    );
  }
  await open();
  expect(screen.getByText("Discard pending listens (3)?")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(action).toHaveBeenCalledTimes(1);
  await open();
  fireEvent.click(
    screen.getByRole("button", { name: "Clear pending listens" }),
  );
  await waitFor(() =>
    expect(
      screen.queryByRole("button", { name: "Pending actions" }),
    ).not.toBeInTheDocument(),
  );
  expect(action).toHaveBeenLastCalledWith({ action: "clear" });
});

it("resumes a pending Last.fm authorization once and lets Discord users opt in to progress", async () => {
  const sharing = {
    private: false,
    nowPlaying: true,
    mirrorFavorites: false,
    excludedFolders: [],
    excludedArtists: [],
  };
  const state = { pending: 0, sharing, discord: "123" };
  action
    .mockReset()
    .mockResolvedValueOnce({ ...state, authorizing: true })
    .mockResolvedValue({ ...state, lastFm: "Listener" });
  render(<Connections />);
  await screen.findByText("Reopen browser");
  fireEvent.focus(window);
  fireEvent.focus(window);
  await screen.findByText("Listener");
  expect(action.mock.calls).toEqual([
    [{ action: "status" }],
    [{ action: "finish" }],
  ]);
  const progress = screen.getByRole("switch", {
    name: "Show progress on Discord",
  });
  expect(progress).not.toBeChecked();
  fireEvent.click(progress);
  await waitFor(() =>
    expect(action).toHaveBeenLastCalledWith({
      action: "configure",
      sharing: { ...sharing, discordProgress: true },
    }),
  );
});
