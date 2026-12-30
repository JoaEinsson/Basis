import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { MetadataLookup } from "./MetadataLookup";
import { AcoustSettings } from "../settings/AcoustSettings";
import type { LibrarySummary } from "../../lib/types";
const api = vi.hoisted(() => ({
  identify: vi.fn(),
  cancel: vi.fn(),
  settings: vi.fn(),
}));
vi.mock("../../lib/tauri", () => ({
  acousticApi: api,
  metadataApi: { lookup: vi.fn() },
}));
const library = { libraryId: "A", rootInstanceHash: "B" } as LibrarySummary;
const row = {
  id: "track",
  path: "private.wav",
  changes: {},
  original: { artist: "Local", labels: "Private" },
  artworkKey: null,
  durationMs: 50000,
};
const hit = {
  items: [
    {
      score: 95,
      edition: "Record",
      fields: { title: "Found", artist: "Other", recordingId: "identifier" },
    },
  ],
  cached: false,
};
function click(text: string) {
  fireEvent.click(screen.getByText(text));
}
it("stages fingerprint results only on confirmation and defaults to blanks", async () => {
  const change = vi.fn();
  api.identify.mockResolvedValueOnce(hit);
  render(
    <MetadataLookup
      library={library}
      rows={[row]}
      onCover={vi.fn()}
      onChange={change}
    />,
  );
  click("MusicBrainz");
  expect(api.identify).not.toHaveBeenCalled();
  click("Identify with AcoustID");
  await screen.findByText("Use selection");
  expect(api.identify).toHaveBeenCalledWith(
    library,
    row.id,
    row.path,
    expect.any(String),
  );
  expect(change).not.toHaveBeenCalled();
  click("Use selection");
  expect(change.mock.calls[0][0][0].changes).toEqual({
    title: "Found",
    recordingId: "identifier",
  });
});
it("cancels the native request and discards late matches", async () => {
  let done!: (v: unknown) => void;
  api.identify.mockReturnValueOnce(
    new Promise((r) => {
      done = r;
    }),
  );
  api.cancel.mockResolvedValueOnce(undefined);
  render(
    <MetadataLookup
      library={library}
      rows={[row]}
      onCover={vi.fn()}
      onChange={vi.fn()}
    />,
  );
  click("MusicBrainz");
  click("Identify with AcoustID");
  click("Cancel search");
  expect(api.cancel).toHaveBeenCalledWith(api.identify.mock.calls.at(-1)?.[3]);
  await act(async () => done(hit));
  expect(screen.queryByText("Use selection")).toBeNull();
});
it("accesses the vault only on request and never reads saved secrets into the form", async () => {
  api.settings
    .mockResolvedValueOnce(false)
    .mockResolvedValueOnce(true)
    .mockResolvedValueOnce(true)
    .mockResolvedValueOnce(false);
  render(<AcoustSettings />);
  expect(api.settings).not.toHaveBeenCalled();
  click("API keys");
  const app = await screen.findByLabelText("Application key");
  expect(app).toHaveAttribute("type", "password");
  fireEvent.change(app, { target: { value: "client" } });
  fireEvent.change(screen.getByLabelText("User key"), {
    target: { value: "user" },
  });
  click("Save");
  await screen.findByText("Keys saved");
  expect(api.settings).toHaveBeenCalledWith({
    action: "save",
    client: "client",
    user: "user",
  });
  click("API keys");
  await screen.findByText("Remove keys");
  expect(screen.queryByLabelText("User key")).toBeNull();
  click("Remove keys");
  await screen.findByText("Keys removed");
});
