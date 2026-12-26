import { createElement } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { expect, it, vi } from "vitest";
import { Settings } from "./Settings";

vi.mock("../components/shell/LibraryContext", () => ({
  useLibraryContext: () => ({
    views: [],
    library: { rootPath: "\\\\?\\F:\\Music" },
  }),
}));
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
  expect(screen.getByText("Version")).not.toBeVisible();
  select("Updates");
  expect(screen.getByText("Lyrics preference")).not.toBeVisible();
  expect(screen.getByText("Version")).toBeVisible();
  select("Appearance");
  expect(screen.getByDisplayValue("Edited")).toBeVisible();
  expect(screen.getByRole("button", { name: "Appearance" })).toHaveAttribute(
    "aria-current",
    "page",
  );
});
