import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import * as i18n from "../../lib/i18n";

const mocks = vi.hoisted(() => ({
  deleteTheme: vi.fn(),
  duplicateTheme: vi.fn(),
  exportTheme: vi.fn(),
  getEditableTheme: vi.fn(),
  getThemeTokenRegistry: vi.fn(),
  importTheme: vi.fn(),
  resolveTheme: vi.fn(),
  saveThemeEdits: vi.fn(),
  clearPreview: vi.fn(),
  preview: vi.fn(),
  refresh: vi.fn(),
  select: vi.fn(),
  setFollowSystem: vi.fn(),
}));

vi.mock("../../lib/tauri", () => ({
  deleteTheme: mocks.deleteTheme,
  duplicateTheme: mocks.duplicateTheme,
  exportTheme: mocks.exportTheme,
  getEditableTheme: mocks.getEditableTheme,
  getThemeTokenRegistry: mocks.getThemeTokenRegistry,
  importTheme: mocks.importTheme,
  resolveTheme: mocks.resolveTheme,
  saveThemeEdits: mocks.saveThemeEdits,
}));

vi.mock("../../theme/ThemeProvider", () => ({
  useTheme: () => ({
    catalog: {
      themes: [
        {
          id: "custom:test",
          name: "Custom Test",
          appearance: "dark",
          basedOn: "builtin:nocturne",
          builtIn: false,
        },
      ],
      warnings: [],
    },
    selection: {
      lightSelection: "builtin:paper",
      darkSelection: "custom:test",
      followSystemAppearance: false,
    },
    activeAppearance: "dark",
    error: null,
    preview: mocks.preview,
    clearPreview: mocks.clearPreview,
    refresh: mocks.refresh,
    select: mocks.select,
    setFollowSystem: mocks.setFollowSystem,
  }),
}));

import { AppearanceEditor } from "./AppearanceEditor";

beforeEach(() => {
  vi.clearAllMocks();
  mocks.getThemeTokenRegistry.mockResolvedValue([
    {
      id: "color.background.canvas",
      label: "Canvas",
      category: "Color",
      kind: "color",
      minimum: null,
      maximum: null,
      defaultValue: "#000000",
    },
  ]);
  mocks.resolveTheme.mockResolvedValue({
    id: "builtin:nocturne",
    name: "Nocturne",
    appearance: "dark",
    tokens: { "color.background.canvas": "#000000" },
    warnings: [],
  });
  mocks.getEditableTheme.mockResolvedValue({
    id: "custom:test",
    name: "Custom Test",
    appearance: "dark",
    basedOn: "builtin:nocturne",
    builtIn: false,
    tokens: { "color.background.canvas": "#101010" },
  });
  mocks.select.mockResolvedValue(undefined);
  mocks.refresh.mockResolvedValue(undefined);
});

it("clears stale import data after a failed package and accepts JSON again", async () => {
  render(<AppearanceEditor libraryReady />);
  fireEvent.click(screen.getByRole("button", { name: "Import Theme" }));
  const field = await screen.findByLabelText("Theme JSON");
  const submit = screen.getByRole("button", { name: "Import" });
  fireEvent.change(field, { target: { value: '{"name":"old"}' } });
  expect(submit).toBeEnabled();
  fireEvent.change(screen.getByLabelText("Choose theme file"), {
    target: { files: [{ name: "bad.basis-theme", size: 1024 * 1024 }] },
  });
  expect(await screen.findByRole("alert")).toHaveTextContent("Could not read");
  expect(field).toHaveValue("");
  expect(submit).toBeDisabled();
  expect(mocks.importTheme).not.toHaveBeenCalled();
  fireEvent.change(field, { target: { value: '{"name":"new"}' } });
  expect(screen.queryByRole("alert")).toBeNull();
  expect(submit).toBeEnabled();
});

it("shows the chosen file and keeps editing its JSON optional", async () => {
  render(<AppearanceEditor libraryReady />);
  fireEvent.click(screen.getByRole("button", { name: "Import Theme" }));
  const content = '{"name":"Studio"}';
  const file = {
    name: "studio.basis-theme.json",
    size: content.length,
    arrayBuffer: async () => new TextEncoder().encode(content).buffer,
  };
  fireEvent.change(await screen.findByLabelText("Choose theme file"), {
    target: { files: [file] },
  });
  expect(await screen.findByText(file.name)).toBeInTheDocument();
  expect(screen.queryByLabelText("Theme JSON")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Edit JSON" }));
  expect(screen.getByLabelText("Theme JSON")).toHaveValue(content);
  expect(mocks.importTheme).not.toHaveBeenCalled();
});

it("applies the language directly from the selector", () => {
  const choose = vi.spyOn(i18n, "chooseLanguage").mockImplementation(() => {});
  try {
    render(<AppearanceEditor libraryReady={false} />);
    fireEvent.change(screen.getByLabelText("Language"), {
      target: { value: "pt-BR" },
    });
    expect(choose).toHaveBeenCalledWith("pt-BR");
    expect(screen.queryByRole("button", { name: "Apply language" })).toBeNull();
  } finally {
    choose.mockRestore();
  }
});

it("shows dirty feedback and confirms before discarding theme edits", async () => {
  render(<AppearanceEditor libraryReady />);
  const toggle = screen.getByRole("switch", {
    name: "Follow system appearance",
  });
  expect(toggle.closest("label")?.querySelector("small")).toBeNull();
  expect(
    screen.queryByText("Choose a built-in Theme or customize a portable copy."),
  ).not.toBeInTheDocument();
  fireEvent.click(
    await screen.findByRole("button", { name: "Edit Custom Test" }),
  );

  const name = await screen.findByRole("textbox", { name: "Theme name" });
  expect(screen.queryByText("Saved")).not.toBeInTheDocument();
  fireEvent.change(name, { target: { value: "Changed Theme" } });
  expect(screen.getByText("Unsaved changes")).toBeInTheDocument();
  expect(screen.getByLabelText("Language")).toBeDisabled();
  expect(screen.getByLabelText("Language")).toHaveAccessibleDescription(
    "Save or discard theme edits first.",
  );

  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(
    screen.getByRole("heading", { name: "Discard unsaved changes?" }),
  ).toBeInTheDocument();
  expect(mocks.clearPreview).not.toHaveBeenCalled();

  fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
  expect(screen.getByDisplayValue("Changed Theme")).toBeInTheDocument();
});

it("confirms before deleting a custom theme", async () => {
  mocks.deleteTheme.mockResolvedValue({
    lightSelection: "builtin:paper",
    darkSelection: "builtin:nocturne",
    followSystemAppearance: false,
  });
  render(<AppearanceEditor libraryReady />);
  fireEvent.click(
    await screen.findByRole("button", { name: "Edit Custom Test" }),
  );
  await screen.findByRole("textbox", { name: "Theme name" });

  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  expect(mocks.deleteTheme).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Delete Theme" }));

  await waitFor(() =>
    expect(mocks.deleteTheme).toHaveBeenCalledWith("custom:test"),
  );
});
it("previews only in Appearance, retains drafts and leaves the selected theme untouched", async () => {
  const { rerender } = render(
    <AppearanceEditor libraryReady visible={false} />,
  );
  expect(mocks.resolveTheme).not.toHaveBeenCalled();
  expect(mocks.getThemeTokenRegistry).not.toHaveBeenCalled();
  rerender(<AppearanceEditor libraryReady />);
  const edit = screen.getByRole("button", { name: "Edit Custom Test" });
  fireEvent.click(edit);
  const name = await screen.findByLabelText("Theme name");
  expect(name).toHaveFocus();
  expect(mocks.select).not.toHaveBeenCalled();
  fireEvent.change(name, { target: { value: "Night draft" } });
  expect(edit).toBeDisabled();
  rerender(<AppearanceEditor libraryReady visible={false} />);
  expect(mocks.clearPreview).toHaveBeenCalled();
  rerender(<AppearanceEditor libraryReady />);
  expect(screen.getByDisplayValue("Night draft")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  fireEvent.click(screen.getByRole("button", { name: "Discard changes" }));
  expect(mocks.select).not.toHaveBeenCalled();
  expect(mocks.saveThemeEdits).not.toHaveBeenCalled();
  await waitFor(() => expect(edit).toHaveFocus());
});

it("keeps the palette picker visible when editing a pixel frame", async () => {
  const pixelArt = { sky: "AA==", "sky-dusk": "AA==" };
  mocks.getEditableTheme.mockResolvedValueOnce({
    id: "custom:test",
    name: "Custom Test",
    appearance: "dark",
    basedOn: "builtin:nocturne",
    builtIn: false,
    pixelArt,
    tokens: { "effects.pixelPalette": "night", "pixel.dusk.accent": "#ffbb55" },
  });
  mocks.getThemeTokenRegistry.mockResolvedValueOnce([
    {
      id: "effects.pixelPalette",
      label: "Pixel palette",
      category: "Scene",
      kind: "text",
      defaultValue: "none",
    },
    {
      id: "effects.scene",
      label: "Background scene",
      category: "Scene",
      kind: "text",
      defaultValue: "none",
    },
  ]);
  render(<AppearanceEditor libraryReady />);
  fireEvent.click(
    await screen.findByRole("button", { name: "Edit Custom Test" }),
  );
  const select = await screen.findByRole("combobox", { name: /Pixel palette/ });
  expect(select).toHaveValue("night");
  expect(
    screen.queryByRole("combobox", { name: /Background scene/ }),
  ).toBeNull();
  fireEvent.change(select, { target: { value: "dusk" } });
  expect(mocks.preview).toHaveBeenLastCalledWith(
    expect.objectContaining({ "color.accent.primary": "#ffbb55" }),
    "dark",
    pixelArt,
  );
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() =>
    expect(mocks.saveThemeEdits).toHaveBeenCalledWith(
      "custom:test",
      "Custom Test",
      { "effects.pixelPalette": "dusk", "pixel.dusk.accent": "#ffbb55" },
    ),
  );
});

it("edits a scene, previews a bass hit and saves the portable override", async () => {
  mocks.getThemeTokenRegistry.mockResolvedValueOnce(
    ["scene", "corner"].map((key, i) => ({
      id: "effects." + key,
      label: i ? "Corner" : "Background scene",
      category: "Scene",
      kind: "text",
      minimum: null,
      maximum: null,
      defaultValue: i ? "left" : "none",
    })),
  );
  render(<AppearanceEditor libraryReady />);
  fireEvent.click(
    await screen.findByRole("button", { name: "Edit Custom Test" }),
  );
  const scene = await screen.findByRole("combobox", {
    name: /Background scene/,
  });
  expect(screen.queryByRole("combobox", { name: /Corner/ })).toBeNull();
  fireEvent.change(scene, { target: { value: "ink" } });
  fireEvent.change(screen.getByRole("combobox", { name: /Corner/ }), {
    target: { value: "right" },
  });
  const intensity = screen.getByRole("combobox", { name: "Bass intensity" });
  fireEvent.change(intensity, { target: { value: "0.52" } });
  expect(intensity).toHaveValue("0.52");
  fireEvent.click(screen.getByRole("button", { name: "Preview bass hit" }));
  expect(document.querySelector(".scene-study .scene-art")).toHaveAttribute(
    "data-corner",
    "right",
  );
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() =>
    expect(mocks.saveThemeEdits).toHaveBeenCalledWith(
      "custom:test",
      "Custom Test",
      expect.objectContaining({
        "effects.scene": "ink",
        "effects.corner": "right",
      }),
    ),
  );
});
