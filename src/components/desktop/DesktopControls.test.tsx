import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { MemoryRouter, useLocation } from "react-router-dom";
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
  globalShortcuts: vi.fn(),
  fileRegistration: vi.fn(),
  startupRegistration: vi.fn(),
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
  mocks.startupRegistration.mockImplementation(
    async (enabled = false) => enabled,
  );
  mocks.globalShortcuts.mockImplementation(
    async (keys = { enabled: false, bindings: [] }) => ({
      keys,
      portal: false,
      issue: null,
    }),
  );
  mocks.fileRegistration.mockResolvedValue({
    supported: true,
    registered: false,
  });
  mocks.pausePlayback.mockResolvedValue({ ...snapshot, status: "paused" });
  mocks.dismissOpenFiles.mockResolvedValue(undefined);
});
function CurrentPath() {
  return <span>{useLocation().pathname}</span>;
}
function setup() {
  return render(
    <MemoryRouter>
      <CurrentPath />
      <LibraryContext.Provider
        value={{
          library: null,
          scan: null,
          libraryError: null,
          views: [],
          choosingLibrary: false,
          chooseLibrary: mocks.chooseLibrary,
          refreshViews: vi.fn(),
          pinned: [],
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

it("registers only explicit global playback shortcuts and rejects a local conflict", async () => {
  setup();
  fireEvent.click(
    await screen.findByRole("switch", { name: "Global shortcuts" }),
  );
  const field = await screen.findByLabelText("Global shortcut for Next track");
  fireEvent.keyDown(field, { key: "m", ctrlKey: true, code: "KeyM" });
  expect(screen.getByText("That shortcut is already in use")).toBeVisible();
  fireEvent.keyDown(field, {
    key: "n",
    ctrlKey: true,
    altKey: true,
    code: "KeyN",
  });
  await waitFor(() => expect(field).toHaveValue("Ctrl + Alt + N"));
  expect(mocks.globalShortcuts).toHaveBeenLastCalledWith(
    { enabled: true, bindings: [{ action: "next", chord: "Ctrl+Alt+KeyN" }] },
    false,
  );
});

it.each(["menu", "shortcut"])(
  "opens the full listening history from the %s",
  async (source) => {
    setup();
    const history = await screen.findByRole("menuitem", {
      name: "Listening history",
    });
    if (source === "menu") fireEvent.click(history);
    else fireEvent.keyDown(window, { key: "h", code: "KeyH", ctrlKey: true });
    expect(await screen.findByText("/history")).toBeVisible();
  },
);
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
it("offers a new selection instead of playing a truncated queue", async () => {
  mocks.openAudioFiles
    .mockResolvedValueOnce({
      limitExceeded: true,
      tracks: [],
      unavailable: [],
    })
    .mockResolvedValueOnce({
      limitExceeded: false,
      tracks: [],
      unavailable: ["Missing.flac"],
    });
  setup();
  await screen.findByRole("button", { name: "Open mini-player" });
  fireEvent.click(screen.getByRole("menuitem", { name: "Open files…" }));
  const dialog = within(
    await screen.findByRole("dialog", { name: "Open audio files" }),
  );
  expect(dialog.getByRole("alert")).toHaveTextContent(
    "Select up to 200 tracks at a time.",
  );
  expect(dialog.queryByRole("button", { name: "Play" })).toBeNull();
  fireEvent.click(dialog.getByRole("button", { name: "Open files…" }));
  await screen.findByText("Missing.flac");
  expect(mocks.openAudioFiles.mock.calls).toEqual([[true], [true]]);
  expect(mocks.playCollection).not.toHaveBeenCalled();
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
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus(),
  );
  expect(screen.getByRole("button", { name: "Play" })).toBeDisabled();
  mocks.openAudioFiles.mockResolvedValueOnce({
    ...(handleFixtureCommand("desktop_open_files") as object),
    unavailable: [],
  });
  fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Play" })).toBeEnabled(),
  );
  expect(mocks.openAudioFiles).toHaveBeenLastCalledWith(false);
  expect(screen.queryByRole("button", { name: "Refresh" })).toBeNull();
  expect(
    screen.queryByRole("button", { name: "Choose music folder…" }),
  ).toBeNull();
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
    "Minimize to system tray",
    "Start Basis at login",
  ]) {
    const checkbox = within(settings).getByRole("switch", { name });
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
it("omits Open With when managed by the installer", async () => {
  mocks.fileRegistration.mockResolvedValue({
    supported: false,
    registered: false,
  });
  setup();
  await screen.findByRole("switch", { name: "Start Basis at login" });
  expect(screen.queryByText(/Open With/)).toBeNull();
});
it("keeps login registration separate from tray preferences", async () => {
  setup();
  const login = await screen.findByRole("switch", {
    name: "Start Basis at login",
  });
  expect(login).not.toBeChecked();
  fireEvent.click(login);
  await waitFor(() => expect(login).toBeChecked());
  expect(mocks.startupRegistration).toHaveBeenLastCalledWith(true);
  expect(mocks.setDesktopPreferences).not.toHaveBeenCalled();
  fireEvent.click(
    screen.getByRole("switch", { name: "Minimize to system tray" }),
  );
  await waitFor(() =>
    expect(mocks.setDesktopPreferences).toHaveBeenCalledWith({
      ...DEFAULT_DESKTOP_PREFERENCES,
      minimizeToTray: true,
    }),
  );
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
