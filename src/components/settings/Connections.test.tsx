import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { Connections } from "./Connections";
const action = vi.hoisted(() => vi.fn());
vi.mock("../../lib/tauri", () => ({ integrationAction: action }));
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
