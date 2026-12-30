import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { PersonalFields } from "./PersonalFields";
import { RuleBuilder, describeRule } from "./RuleBuilder";
import { FilenameTool } from "./FilenameTool";
import { fieldApi } from "../../lib/tauri";
import type { FieldSheet } from "../../lib/bindings";

vi.mock("../../lib/tauri", () => ({
  fieldApi: { read: vi.fn(), apply: vi.fn() },
}));
vi.mock("../shell/LibraryContext", () => ({
  useLibraryContext: () => ({
    library: { libraryId: "one", rootInstanceHash: "a" },
  }),
  useCustomFields: () => ({
    x: { name: "Humor", kind: "list" },
    y: { name: "Score", kind: "number" },
    z: { name: "Vinyl", kind: "boolean" },
  }),
}));
const rows = ["01 - First.wav", "02 - Second.wav"].map((path, i) => ({
  id: String(i),
  path,
  changes: {},
  original: { title: "Existing" },
  artworkKey: null,
  durationMs: null,
}));
const initial: FieldSheet = {
  fields: [],
  revision: null,
  undo: null,
  values: [{}, {}],
};
const click = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));
const enter = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(fieldApi.read).mockResolvedValue(initial);
});

it("keeps list edits local until a reviewed selection is saved", async () => {
  vi.mocked(fieldApi.apply).mockResolvedValue({ ...initial, undo: "Humor" });
  render(<PersonalFields rows={rows} back={vi.fn()} />);
  await screen.findByText("New field");
  click("New field");
  enter("Name", "Humor");
  enter("Type", "list");
  enter("Value", "A; a");
  expect(screen.getByRole("button", { name: "Review" })).toBeDisabled();
  enter("Value", "Calmo; Acústico");
  click("Review");
  expect(screen.getAllByText("Calmo; Acústico")).toHaveLength(2);
  expect(fieldApi.apply).not.toHaveBeenCalled();
  click("Save changes");
  await screen.findByText("Undo");
  expect(fieldApi.apply).toHaveBeenCalledWith(
    expect.objectContaining({ libraryId: "one" }),
    ["0", "1"],
    null,
    {
      action: "create",
      definition: { name: "Humor", kind: "list" },
      value: ["Calmo", "Acústico"],
    },
  );
});
it("distinguishes mixed booleans from false and protects saved rules", async () => {
  vi.mocked(fieldApi.read).mockResolvedValue({
    ...initial,
    fields: [
      {
        id: "z",
        definition: { name: "Vinyl", kind: "boolean" },
        used: 1,
        views: ["Vinyl shelf"],
        playlists: ["Mix"],
      },
    ],
    values: [{ z: false }, {}],
  });
  render(<PersonalFields rows={rows} back={vi.fn()} />);
  await screen.findByText("Mixed values");
  click("Delete field Vinyl");
  expect(screen.getByText(/Vinyl shelf/)).toBeInTheDocument();
  expect(screen.getByText(/Mix/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();
  click("Cancel");
  fireEvent.click(screen.getByText("Mixed values"));
  enter("Value", "no");
  click("Review");
  expect(screen.getByText("02 - Second.wav")).toBeInTheDocument();
  expect(screen.queryByText("01 - First.wav")).toBeNull();
  expect(screen.getByText("No")).toBeInTheDocument();
});
it("uses typed stable keys in playlist and view filters", () => {
  const add = vi.fn();
  render(<RuleBuilder onAdd={add} />);
  enter("Field", "custom:number:y");
  enter("Value", "-0.5");
  click("Add rule");
  expect(add).toHaveBeenCalledWith({
    kind: "predicate",
    field: "custom:number:y",
    op: "eq",
    value: -0.5,
  });
  enter("Field", "custom:list:x");
  enter("Value", "Calmo");
  click("Add rule");
  expect(
    describeRule(add.mock.calls[1][0], { x: { kind: "list", name: "Mood" } }),
  ).toBe("Mood = Calmo");
});
it("previews only matching files and protects existing titles by default", () => {
  const apply = vi.fn();
  render(
    <FilenameTool
      rows={[...rows, { ...rows[0], path: "Other.wav", id: "3" }]}
      apply={apply}
    />,
  );
  click("From filename");
  click("Apply to 2 tracks");
  expect(apply.mock.calls[0][0].get("0").changes).toEqual({ track: "1" });
  expect(apply.mock.calls[0][0].size).toBe(2);
});
