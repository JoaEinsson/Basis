import { createElement } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { expect, it, vi } from "vitest";
import { Settings } from "./Settings";

const savePins = vi.hoisted(() => vi.fn());
const refreshViews = vi.hoisted(() => vi.fn());
vi.mock("../lib/tauri", () => ({ setPinnedViews: savePins }));
vi.mock("../components/shell/LibraryContext", async (importOriginal) => ({
  ...(await importOriginal<
    typeof import("../components/shell/LibraryContext")
  >()),
  useLibraryContext: () => ({
    views: [],
    pinned: ["builtin:playlists", "builtin:insights"],
    refreshViews,
    library: { rootPath: "\\\\?\\F:\\Music" },
  }),
}));

it("lets users reorder and hide Playlists and Insights with the navigation controls", async () => {
  render(createElement(MemoryRouter, {}, createElement(Settings)));
  fireEvent.click(screen.getByRole("button", { name: "Navigation" }));
  const playlists = screen.getByLabelText("Show Playlists in toolbar");
  const insights = screen.getByLabelText("Show Insights in toolbar");
  expect(playlists).toBeChecked();
  expect(insights).toBeChecked();
  fireEvent.click(
    screen.getByRole("button", { name: "Move Insights earlier" }),
  );
  await waitFor(() => expect(refreshViews).toHaveBeenCalledTimes(1));
  expect(savePins).toHaveBeenLastCalledWith([
    "builtin:insights",
    "builtin:playlists",
  ]);
  fireEvent.click(playlists);
  await waitFor(() => expect(refreshViews).toHaveBeenCalledTimes(2));
  expect(savePins).toHaveBeenLastCalledWith(["builtin:insights"]);
  fireEvent.click(insights);
  await waitFor(() => expect(refreshViews).toHaveBeenCalledTimes(3));
  expect(savePins).toHaveBeenLastCalledWith(["builtin:playlists"]);
  expect(screen.queryByLabelText("Delete Insights")).toBeNull();
});
vi.mock("../components/settings/AppearanceEditor", () => ({
  AppearanceEditor: () => createElement("input", { "aria-label": "Draft" }),
}));
vi.mock("../components/settings/DesktopSettings", () => ({
  DesktopSettings: () => null,
}));
vi.mock("../components/settings/LinuxDesktopIntegration", () => ({
  LinuxDesktopIntegration: () => null,
}));
vi.mock("../components/settings/LyricsSettings", () => ({
  LyricsSettings: () => "Lyrics preference",
}));
vi.mock("../components/settings/UpdatePanel", () => ({
  UpdatePanel: () => "Version",
}));

it("shows one settings section at a time and preserves the appearance draft", () => {
  render(createElement(MemoryRouter, {}, createElement(Settings)));
  expect(screen.getByText("F:\\Music")).toBeVisible();
  const select = (name: string) =>
    fireEvent.click(screen.getByRole("button", { name }));
  select("Appearance");
  fireEvent.change(screen.getByLabelText("Draft"), {
    target: { value: "Edited" },
  });
  select("Lyrics");
  expect(screen.getByText("Lyrics preference")).toBeVisible();
  expect(screen.queryByText("Version")).not.toBeInTheDocument();
  select("Updates");
  expect(screen.getByText("Lyrics preference")).not.toBeVisible();
  expect(screen.getByText("Version")).toBeVisible();
  fireEvent.change(
    screen.getByRole("combobox", { name: "Settings sections" }),
    { target: { value: "Appearance" } },
  );
  expect(screen.queryByText("Version")).not.toBeInTheDocument();
  expect(screen.getByDisplayValue("Edited")).toBeVisible();
  expect(screen.getByRole("button", { name: "Appearance" })).toHaveAttribute(
    "aria-current",
    "page",
  );
});
