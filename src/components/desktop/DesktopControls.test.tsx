import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { MemoryRouter } from "react-router-dom";
import { DesktopProvider } from "./DesktopContext";
import { DesktopPresentation, DesktopMenuItems } from "./DesktopControls";
import { DesktopSettings } from "../settings/DesktopSettings";
import { PlayerProvider } from "../player/PlayerContext";
import { LibraryContext } from "../shell/LibraryContext";
import {
  DEFAULT_DESKTOP_PREFERENCES,
  shortcutConflict,
  shortcutChord,
} from "./shortcuts";
import type { DesktopState, PlayerSnapshot } from "../../lib/types";
import { handleFixtureCommand } from "../../dev/visualFixture";

const mocks = vi.hoisted(() => ({
  getDesktopState: vi.fn(),
  onDesktopState: vi.fn(),
  setMiniPlayer: vi.fn(),
  setSleepTimer: vi.fn(),
  setDesktopPreferences: vi.fn(),
  openAudioFiles: vi.fn(),
  dismissOpenFiles: vi.fn(),
  fileRegistration: vi.fn(),
  pausePlayback: vi.fn(),
  playCollection: vi.fn(),
  chooseLibrary: vi.fn(),
}));
vi.mock("../../lib/tauri", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/tauri")>()),
  ...mocks,
}));
vi.mock("../library/ArtworkPlaceholder", () => ({
  ArtworkPlaceholder: () => <span>Artwork</span>,
}));
let state: DesktopState;
let snapshot: PlayerSnapshot;
beforeEach(() => {
  vi.clearAllMocks();
  state = {
    systemControlsAvailable: true,
    preferences: structuredClone(DEFAULT_DESKTOP_PREFERENCES),
    mini: false,
    sleepDeadlineMs: null,
    pendingOpen: false,
    openRequestVersion: 0,
    error: null,
  };
  snapshot = handleFixtureCommand("player_get_state") as PlayerSnapshot;
  mocks.getDesktopState.mockResolvedValue(state);
  mocks.onDesktopState.mockResolvedValue(vi.fn());
  mocks.setMiniPlayer.mockImplementation(
    async (mini: boolean) => (state = { ...state, mini }),
  );
  mocks.setSleepTimer.mockImplementation(
    async (minutes: number | null) =>
      (state = {
        ...state,
        sleepDeadlineMs:
          minutes === null ? null : Date.now() + minutes * 60_000,
      }),
  );
  mocks.setDesktopPreferences.mockImplementation(
    async (preferences: DesktopState["preferences"]) =>
      (state = { ...state, preferences }),
  );
  mocks.fileRegistration.mockResolvedValue({
    supported: true,
    registered: false,
  });
  mocks.pausePlayback.mockResolvedValue({ ...snapshot, status: "paused" });
  mocks.dismissOpenFiles.mockResolvedValue(undefined);
});
function setup() {
  return render(
    <MemoryRouter>
      <LibraryContext.Provider
        value={{
          library: null,
          scan: null,
          libraryError: null,
          views: [],
          choosingLibrary: false,
          chooseLibrary: mocks.chooseLibrary,
          refreshViews: vi.fn(),
          replaceViews: vi.fn(),
        }}
      >
        <PlayerProvider connect={false} initialSnapshot={snapshot}>
          <DesktopProvider>
            <DesktopPresentation>
              <input aria-label="Retained canvas" defaultValue="my search" />
              <DesktopMenuItems close={() => undefined} />
              <DesktopSettings />
            </DesktopPresentation>
          </DesktopProvider>
        </PlayerProvider>
      </LibraryContext.Provider>
    </MemoryRouter>,
  );
}

it("keeps the canvas mounted and its state when the same player enters and leaves mini mode", async () => {
  setup();
  await screen.findByRole("button", { name: "Open mini-player" });
  const canvas = screen.getByRole("textbox", { name: "Retained canvas" });
  fireEvent.change(canvas, { target: { value: "retained query" } });
  fireEvent.click(screen.getByRole("menuitem", { name: "Mini-player" }));
  await screen.findByRole("main", { name: "Mini-player" });
  expect(canvas).toBeInTheDocument();
  expect(canvas).not.toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Restore full player" }));
  await waitFor(() => expect(canvas).toBeVisible());
  expect(canvas).toHaveValue("retained query");
});
it("starts and cancels a native sleep timer", async () => {
  setup();
  await screen.findByRole("button", { name: "Open mini-player" });
  fireEvent.click(screen.getByRole("menuitem", { name: "Sleep timer…" }));
  expect(
    screen.queryByText("Pause playback after a set time."),
  ).not.toBeInTheDocument();
  fireEvent.change(screen.getByRole("spinbutton", { name: "Minutes" }), {
    target: { value: "45" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Start timer" }));
  await waitFor(() => expect(mocks.setSleepTimer).toHaveBeenCalledWith(45));
  fireEvent.click(screen.getByRole("menuitem", { name: "Sleep timer…" }));
  fireEvent.click(screen.getByRole("button", { name: "Cancel timer" }));
  await waitFor(() =>
    expect(mocks.setSleepTimer).toHaveBeenLastCalledWith(null),
  );
});
it("reviews unavailable OS files without changing the library or queue", async () => {
  mocks.openAudioFiles.mockResolvedValue({
    tracks: [],
    unavailable: ["Other/Missing.flac"],
  });
  setup();
  await screen.findByRole("button", { name: "Open mini-player" });
  fireEvent.click(screen.getByRole("menuitem", { name: "Open files…" }));
  await screen.findByText("Other/Missing.flac");
  expect(screen.getByRole("button", { name: "Play" })).toBeDisabled();
  expect(mocks.chooseLibrary).not.toHaveBeenCalled();
  expect(mocks.playCollection).not.toHaveBeenCalled();
});
it("rejects a duplicate shortcut and ignores editable fields and native media keys", async () => {
  setup();
  await screen.findByRole("button", { name: "Open mini-player" });
  fireEvent.keyDown(
    screen.getByRole("textbox", { name: "Next track shortcut" }),
    { key: " ", code: "Space" },
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Already assigned",
  );
  expect(mocks.setDesktopPreferences).not.toHaveBeenCalled();
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Retained canvas" }), {
    key: " ",
    code: "Space",
  });
  fireEvent.keyDown(window, { key: "MediaPlayPause", code: "MediaPlayPause" });
  expect(mocks.pausePlayback).not.toHaveBeenCalled();
  fireEvent.keyDown(window, { key: " ", code: "Space" });
  await waitFor(() => expect(mocks.pausePlayback).toHaveBeenCalledTimes(1));
});
it("uses labels without explanatory subtext or readiness messages", async () => {
  setup();
  const settings = await screen.findByRole("region", {
    name: "Desktop and playback",
  });
  for (const name of [
    "Restore saved playback position",
    "Keep mini-player on top",
    "Show track notifications",
  ]) {
    const checkbox = within(settings).getByRole("checkbox", { name });
    expect(checkbox.closest("label")).toHaveTextContent(name);
    expect(checkbox.closest("label")?.querySelector("small")).toBeNull();
  }
  expect(settings.querySelector("p")).toBeNull();
  expect(
    within(settings).getByRole("button", { name: "Add to Open With" }),
  ).toBeInTheDocument();
  expect(
    within(settings).getByRole("textbox", { name: "Next track shortcut" }),
  ).toBeInTheDocument();
});
it("normalizes physical shortcut chords and protects shell/OS shortcuts", () => {
  expect(
    shortcutChord({
      code: "KeyM",
      ctrlKey: true,
      altKey: false,
      shiftKey: true,
      metaKey: false,
    }),
  ).toBe("Ctrl+Shift+KeyM");
  expect(
    shortcutChord({
      code: "",
      key: "m",
      ctrlKey: true,
      altKey: false,
      shiftKey: true,
      metaKey: false,
    }),
  ).toBe("Ctrl+Shift+KeyM");
  expect(
    shortcutConflict(DEFAULT_DESKTOP_PREFERENCES.shortcuts, "next", "Alt+F4"),
  ).toMatch(/reserved/);
  expect(
    shortcutConflict(
      DEFAULT_DESKTOP_PREFERENCES.shortcuts,
      "next",
      "Ctrl+KeyK",
    ),
  ).toMatch(/reserved/);
});
