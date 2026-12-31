import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  PlayerProvider,
  usePlayer,
  useProgress,
} from "../components/player/PlayerContext";
import type { PlayerSnapshot, PlayerTrackChangedEvent } from "../lib/types";

const mocks = vi.hoisted(() => ({
  listening: {
    lrc: vi.fn(),
    notes: vi.fn(),
    parse: vi.fn(),
    loop: vi.fn(),
    display: vi.fn(),
    levels: vi.fn(),
  },
  resolveLyrics: vi.fn(),
  chooseLyricsCandidate: vi.fn(),
  getPlayerState: vi.fn(),
  onPlayerError: vi.fn(),
  onPlayerQueueChanged: vi.fn(),
  onPlayerState: vi.fn(),
  onPlayerTrackChanged: vi.fn(),
  seekPlayback: vi.fn(),
  searchLyrics: vi.fn(),
  setLyricsOffset: vi.fn(),
  clearLyricsSelection: vi.fn(),
  getLyricsPrefetchPolicy: vi.fn(),
  prefetchLyrics: vi.fn(),
}));

vi.mock("../lib/tauri", () => ({
  trackDestinations: async () => ({
    artists: [
      ["Artist", "abc"],
      ["Guest", "ghi"],
    ],
    albumKey: "def",
  }),
  listening: mocks.listening,
  resolveLyrics: mocks.resolveLyrics,
  chooseLyricsCandidate: mocks.chooseLyricsCandidate,
  searchLyrics: mocks.searchLyrics,
  setLyricsOffset: mocks.setLyricsOffset,
  clearLyricsSelection: mocks.clearLyricsSelection,
  getLyricsPrefetchPolicy: mocks.getLyricsPrefetchPolicy,
  prefetchLyrics: mocks.prefetchLyrics,
  seekPlayback: mocks.seekPlayback,
  getPlayerState: mocks.getPlayerState,
  onPlayerState: mocks.onPlayerState,
  onPlayerTrackChanged: mocks.onPlayerTrackChanged,
  onPlayerQueueChanged: mocks.onPlayerQueueChanged,
  onPlayerError: mocks.onPlayerError,
  pausePlayback: vi.fn(),
  resumePlayback: vi.fn(),
  nextTrack: vi.fn(),
  previousTrack: vi.fn(),
  playCollection: vi.fn(),
  setPlaybackVolume: vi.fn(),
  setPlaybackShuffle: vi.fn(),
  setPlaybackRepeat: vi.fn(),
  reorderPlaybackQueue: vi.fn(),
}));

import {
  defaults,
  preferenceKey,
  useOptions,
} from "../components/listening/model";
import { NowPlaying } from "./NowPlaying";

describe("Now Playing lyrics", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useOptions.setState(defaults);
    document.documentElement.dataset.visualFixture = "test";
    mocks.listening.levels.mockResolvedValue({ peaks: [0.25, 0.5] });
    mocks.listening.notes.mockResolvedValue({
      notes: { revision: null, translation: null, edited: null, bookmarks: [] },
      lines: [],
      translations: [],
    });
    window.localStorage.clear();
    mocks.resolveLyrics.mockResolvedValue({
      document: {
        source: "lrclib",
        synced: true,
        instrumental: false,
        lines: [
          { timestampMs: 1_000, text: "First line" },
          { timestampMs: 2_000, text: "Second line" },
        ],
        plainText: null,
      },
      candidates: [],
      message: null,
    });
    mocks.getPlayerState.mockResolvedValue(snapshot());
    mocks.onPlayerError.mockResolvedValue(vi.fn());
    mocks.onPlayerQueueChanged.mockResolvedValue(vi.fn());
    mocks.onPlayerState.mockResolvedValue(vi.fn());
    mocks.onPlayerTrackChanged.mockResolvedValue(vi.fn());
    mocks.seekPlayback.mockResolvedValue(snapshot());
    mocks.getLyricsPrefetchPolicy.mockResolvedValue({
      enabled: false,
      cacheEntryLimit: 64,
      cacheBytesLimit: 8 * 1024 * 1024,
    });
    mocks.prefetchLyrics.mockResolvedValue(false);
  });

  it("links indexed artists and album without losing credit separators or adding a Back button", async () => {
    const current = snapshot();
    current.currentTrack!.track.artist = "Artist feat. Guest";
    current.currentTrack!.track.artists = ["Artist", "Guest"];
    renderNowPlaying({ initialSnapshot: current });
    const first = await screen.findByRole("link", { name: "Artist" });
    expect(first).toHaveAttribute("href", "/artists/abc");
    expect(first.parentElement).toHaveTextContent("Artist feat. Guest");
    expect(screen.getByRole("link", { name: "Guest" })).toHaveAttribute(
      "href",
      "/artists/ghi",
    );
    expect(screen.getByRole("link", { name: "Album" })).toHaveAttribute(
      "href",
      "/albums/def",
    );
    expect(screen.queryByRole("button", { name: "Back" })).toBeNull();
  });

  it("highlights real word boundaries, matches translations, and seeks with the offset", async () => {
    mocks.listening.notes.mockResolvedValueOnce({
      notes: { revision: null, bookmarks: [] },
      translations: [{ timestampMs: 1080, text: "Bonjour" }],
    });
    mocks.resolveLyrics.mockResolvedValueOnce({
      ...syncedLyrics(""),
      offsetMs: 250,
      document: {
        ...syncedLyrics("").document,
        lines: [
          {
            timestampMs: 1000,
            text: "Hello again",
            words: [
              { timestampMs: 1000, text: "Hello " },
              { timestampMs: 1350, text: "again" },
            ],
          },
          { timestampMs: 4500, text: "Second verse" },
        ],
      },
    });
    renderNowPlaying();
    expect(await screen.findByText("Bonjour")).toBeVisible();
    expect(screen.getByText("Hello")).toHaveAttribute("data-sung", "true");
    expect(screen.getByText("again")).toHaveAttribute("data-sung", "false");
    fireEvent.keyDown(window, { key: "ArrowDown", altKey: true });
    await waitFor(() => expect(mocks.seekPlayback).toHaveBeenCalledWith(4750));
    fireEvent.click(screen.getByLabelText("Search within lyrics"));
    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "VERse" },
    });
    expect(screen.getByText("verse", { selector: "mark" })).toBeVisible();
    fireEvent.click(
      screen.getByRole("button", { name: /00:04.750.*Second verse/i }),
    );
    await waitFor(() => expect(mocks.seekPlayback).toHaveBeenCalledTimes(2));
  });

  it("keeps interrupted edits available without overwriting a newer revision", async () => {
    const view = renderNowPlaying();
    await screen.findByText("First line");
    fireEvent.click(screen.getByLabelText("Sync lyrics"));
    fireEvent.change(screen.getByLabelText("Timed lyrics"), {
      target: { value: "[00:01]draft" },
    });
    view.unmount();
    mocks.listening.notes.mockResolvedValueOnce({
      notes: { revision: "new", bookmarks: [] },
      translations: [],
    });
    renderNowPlaying();
    await screen.findByText("First line");
    fireEvent.click(screen.getByLabelText("Sync lyrics"));
    expect(screen.getByLabelText("Timed lyrics")).toHaveValue("[00:01]draft");
    expect(screen.getByText("Save lyrics")).toBeDisabled();
    fireEvent.click(screen.getByLabelText("Close editor"));
    fireEvent.click(screen.getByText("Discard edits"));
    await waitFor(() =>
      expect(screen.queryByLabelText("Timed lyrics")).toBeNull(),
    );
  });

  it("keeps a long transcript paged and follows a distant seek", async () => {
    const lines = Array.from({ length: 5000 }, (_, i) => ({
      timestampMs: i * 1000,
      text: "Row " + i,
    }));
    mocks.resolveLyrics.mockResolvedValueOnce({
      ...syncedLyrics(""),
      document: { ...syncedLyrics("").document, lines },
    });
    const view = renderNowPlaying({
      initialSnapshot: {
        ...snapshot(),
        positionMs: 3456000,
        durationMs: 5000000,
      },
    });
    expect(
      (await screen.findByText("Row 3456")).closest("button"),
    ).toHaveAttribute("aria-current", "true");
    expect(
      view.container.querySelectorAll(".lyrics-line").length,
    ).toBeLessThanOrEqual(200);
    fireEvent.click(screen.getByText("Later lines"));
    expect(screen.getByText("Row 3600")).toBeInTheDocument();
    fireEvent.click(screen.getByLabelText("Resume follow"));
    expect(screen.getByText("Row 3456").closest("button")).toHaveAttribute(
      "aria-current",
      "true",
    );
  });

  it("keeps the options header while replacing just the active panel", async () => {
    renderNowPlaying();
    await screen.findByText("First line");
    fireEvent.click(screen.getByLabelText("Now Playing options"));
    const tabs = screen.getByRole("tablist");
    const first = screen.getByRole("tabpanel", { name: "View" });
    fireEvent.click(screen.getByRole("tab", { name: "Lyrics" }));
    expect(first).not.toBeInTheDocument();
    const lyrics = screen.getByRole("tab", { name: "Lyrics" });
    fireEvent.keyDown(lyrics, { key: "ArrowRight" });
    expect(screen.getByRole("tablist")).toBe(tabs);
    expect(screen.getByRole("tab", { name: "Tools" })).toHaveFocus();
    expect(screen.getByRole("tabpanel", { name: "Tools" })).toBeVisible();
    expect(screen.getAllByRole("tabpanel")).toHaveLength(1);
  });

  it("switches layout, validates the loop and binds it to the queue entry", async () => {
    const view = renderNowPlaying();
    await screen.findByText("First line");
    fireEvent.click(screen.getByLabelText("Now Playing options"));
    fireEvent.change(screen.getByRole("combobox", { name: "Layout" }), {
      target: { value: "focus" },
    });
    expect(view.container.querySelector(".now-playing-view")).toHaveAttribute(
      "data-centered",
      "true",
    );
    fireEvent.click(screen.getByRole("tab", { name: "Tools" }));
    const end = screen.getByLabelText("Loop end in seconds");
    fireEvent.change(end, { target: { value: "1.6" } });
    fireEvent.click(screen.getByText("Loop A–B"));
    expect(await screen.findByRole("alert")).toHaveTextContent(/half a second/);
    expect(mocks.listening.loop).not.toHaveBeenCalled();
    fireEvent.change(end, { target: { value: "8" } });
    fireEvent.click(screen.getByText("Loop A–B"));
    await waitFor(() =>
      expect(mocks.listening.loop).toHaveBeenCalledWith(
        "queue-1",
        [1500, 8000],
      ),
    );
  });

  it("shows the live visualizer below the album by default and respects saved opt-outs", async () => {
    const view = renderNowPlaying();
    await screen.findByText("First line");
    expect(
      view.container.querySelector(".now-playing-metadata .live-envelope path"),
    ).toHaveAttribute("d");
    fireEvent.click(screen.getByLabelText("Now Playing options"));
    const waveform = screen.getByRole("switch", { name: "Waveform timeline" });
    const visualizer = screen.getByRole("combobox", {
      name: "Audio visualizer",
    });
    expect(waveform).toBeChecked();
    expect(visualizer).toHaveValue("24");
    fireEvent.click(waveform);
    fireEvent.change(visualizer, { target: { value: "0" } });
    expect(view.container.querySelector(".live-envelope")).toBeNull();
    view.unmount();
    useOptions.setState(defaults);
    window.dispatchEvent(new StorageEvent("storage", { key: preferenceKey }));
    expect(useOptions.getState()).toMatchObject({ waveform: false, fps: 0 });
  });

  it("reserves the visualizer space without sampling when paused", async () => {
    const view = renderNowPlaying({
      initialSnapshot: { ...snapshot(), status: "paused" },
    });
    await screen.findByText("First line");
    expect(
      view.container.querySelector(".live-envelope"),
    ).toBeEmptyDOMElement();
    expect(mocks.listening.levels).not.toHaveBeenCalled();
  });

  it("caps the visualizer rate and stops sampling in reduced motion and after unmount", async () => {
    useOptions.setState({ fps: 0 });
    const view = renderNowPlaying();
    await screen.findByText("First line");
    expect(mocks.listening.levels).not.toHaveBeenCalled();
    vi.useFakeTimers();
    try {
      await act(async () => {
        useOptions.setState({ fps: 15 });
      });
      await act(async () => vi.advanceTimersByTimeAsync(999));
      expect(mocks.listening.levels).toHaveBeenCalledTimes(15);
      expect(
        view.container.querySelector(".live-envelope path")?.getAttribute("d"),
      ).toMatch(/^M2 8v16/);
      await act(async () => {
        document.documentElement.dataset.themeReducedMotion = "true";
      });
      await act(async () => vi.advanceTimersByTimeAsync(1000));
      expect(mocks.listening.levels).toHaveBeenCalledTimes(15);
      expect(view.container.querySelector(".live-envelope")).toBeNull();
      await act(async () => {
        delete document.documentElement.dataset.themeReducedMotion;
      });
      expect(mocks.listening.levels).toHaveBeenCalledTimes(16);
      view.unmount();
      await vi.advanceTimersByTimeAsync(1000);
      expect(mocks.listening.levels).toHaveBeenCalledTimes(16);
    } finally {
      delete document.documentElement.dataset.themeReducedMotion;
      vi.useRealTimers();
    }
  });

  it("imports into a draft, rejects untimed rows and exports without saving the draft", async () => {
    const timed = "[00:03]Local text";
    mocks.listening.lrc.mockResolvedValueOnce(timed).mockResolvedValueOnce("");
    mocks.listening.parse.mockResolvedValue([
      { timestampMs: 3000, text: "Local text" },
    ]);
    renderNowPlaying();
    await screen.findByText("First line");
    fireEvent.click(screen.getByLabelText("Sync lyrics"));
    const draft = screen.getByLabelText("Timed lyrics");
    fireEvent.change(draft, { target: { value: timed + "\nuntimed" } });
    fireEvent.click(screen.getByText("Save lyrics"));
    expect(await screen.findByRole("alert")).toHaveTextContent("line 2");
    expect(mocks.listening.parse).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("Timing and files"));
    fireEvent.click(screen.getByText("Import timed text"));
    await waitFor(() => expect(draft).toHaveValue("[00:03.000]Local text"));
    fireEvent.click(screen.getByLabelText("Undo timing change"));
    expect(draft).toHaveValue(timed + "\nuntimed");
    fireEvent.click(screen.getByLabelText("Redo timing change"));
    expect(draft).toHaveValue("[00:03.000]Local text");
    fireEvent.click(screen.getByText("Export LRC"));
    await waitFor(() =>
      expect(mocks.listening.lrc).toHaveBeenLastCalledWith(
        "[00:03.000]Local text",
      ),
    );
    expect(mocks.listening.notes).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByText("Save lyrics"));
    await waitFor(() =>
      expect(mocks.listening.notes).toHaveBeenLastCalledWith(
        snapshot().currentTrack?.track.id,
        expect.objectContaining({
          edited: "[00:03.000]Local text",
          revision: null,
        }),
        null,
      ),
    );
    await waitFor(() =>
      expect(screen.queryByLabelText("Timed lyrics")).toBeNull(),
    );
  });

  it("shows the next item using play order and suppresses the hint during a loop", async () => {
    useOptions.setState({ upNext: true });
    const initial = snapshot();
    initial.queue.push({
      queueId: "queue-2",
      track: { ...initial.queue[0].track, id: "second", title: "Next song" },
    });
    initial.playOrder.push("queue-2");
    initial.positionMs = 115000;
    const view = renderNowPlaying({ initialSnapshot: initial });
    await screen.findByText("First line");
    expect(screen.getByText("Up next · Next song")).toBeVisible();
    view.unmount();
    renderNowPlaying({
      initialSnapshot: { ...initial, loopRange: [114000, 116000] },
    });
    await screen.findByText("First line");
    expect(screen.queryByText(/Up next/)).toBeNull();
  });

  it("edits a timed reading separately and respects its display preference", async () => {
    const primary = {
      revision: null,
      edited: null,
      translation: "[00:01]Translated",
      bookmarks: [],
    };
    const translated = { timestampMs: 1000, text: "Translated" };
    const spoken = {
      timestampMs: 1000,
      text: "Spoken",
      words: [{ timestampMs: 1000, text: "Spoken" }],
    };
    mocks.listening.notes.mockImplementation(async (_id, patch, reading) =>
      reading
        ? {
            notes: patch ?? { ...primary, translation: null },
            lines: [],
            translations: patch ? [spoken] : [],
          }
        : { notes: primary, lines: [], translations: [translated] },
    );
    mocks.listening.parse.mockResolvedValue([spoken]);
    renderNowPlaying();
    expect(await screen.findByText("Translated")).toBeVisible();
    const options = () => {
      fireEvent.click(screen.getByLabelText("Now Playing options"));
      fireEvent.click(screen.getByRole("tab", { name: "Lyrics" }));
    };
    options();
    fireEvent.change(screen.getByRole("combobox", { name: /Secondary text/ }), {
      target: { value: "pronunciation" },
    });
    expect(screen.queryByText("Translated")).toBeNull();
    const edit = screen.getByRole("button", { name: "Edit pronunciation" });
    await waitFor(() => expect(edit).toBeEnabled());
    fireEvent.click(edit);
    const draft = screen.getByLabelText("Timed lyrics");
    expect(draft).toHaveValue("[00:01.000]\n[00:02.000]");
    fireEvent.change(draft, { target: { value: "[00:01]Spoken" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(mocks.listening.notes).toHaveBeenLastCalledWith(
        snapshot().currentTrack?.track.id,
        expect.objectContaining({ translation: "[00:01]Spoken", edited: null }),
        "pronunciation",
      ),
    );
    expect(await screen.findByText("Spoken")).toHaveAttribute(
      "data-current-word",
      "true",
    );
    options();
    fireEvent.change(screen.getByRole("combobox", { name: /Placement/ }), {
      target: { value: "hidden" },
    });
    expect(screen.queryByText("Spoken")).toBeNull();
    fireEvent.change(screen.getByRole("combobox", { name: /Secondary text/ }), {
      target: { value: "translation" },
    });
    fireEvent.change(screen.getByRole("combobox", { name: /Placement/ }), {
      target: { value: "parallel" },
    });
    expect(await screen.findByText("Translated")).toBeInTheDocument();
    expect(
      screen.getByText("Translated").closest("[data-placement]"),
    ).toHaveAttribute("data-placement", "parallel");
  });

  it("opens the editor from the options tabs and returns to playback", async () => {
    renderNowPlaying();
    await screen.findByText("First line");
    fireEvent.click(screen.getByLabelText("Now Playing options"));
    fireEvent.click(screen.getByRole("tab", { name: "Lyrics" }));
    fireEvent.click(screen.getByText("Edit or import lyrics"));
    expect(
      screen.getByRole("slider", { name: "Editor position" }),
    ).toHaveAttribute("aria-valuetext", "00:01.500");
    expect(screen.getByLabelText("Timed lyrics")).toHaveValue(
      "[00:01.000]First line\n[00:02.000]Second line",
    );
    fireEvent.click(screen.getByLabelText("Close editor"));
    await waitFor(() =>
      expect(screen.queryByLabelText("Timed lyrics")).toBeNull(),
    );
  });

  it("reveals the side controls on pointer entry without relying on hover detection", async () => {
    renderNowPlaying();
    const pane = (
      await screen.findByRole("button", { name: "First line" })
    ).closest(".lyrics-pane")!;
    fireEvent.pointerEnter(pane);
    expect(pane).toHaveAttribute("data-tools-visible");
    fireEvent.pointerLeave(pane);
    expect(pane).not.toHaveAttribute("data-tools-visible");
    const touch = new Event("pointerdown", { bubbles: true });
    Object.defineProperty(touch, "pointerType", { value: "touch" });
    fireEvent(pane, touch);
    expect(pane).toHaveAttribute("data-tools-visible", "touch");
    fireEvent.pointerDown(document.body);
    expect(pane).not.toHaveAttribute("data-tools-visible");
  });
  it("highlights the current synchronized line and seeks from timestamps", async () => {
    renderNowPlaying();

    const first = await screen.findByRole("button", { name: "First line" });
    expect(first).toHaveAttribute("aria-current", "true");
    fireEvent.click(screen.getByRole("button", { name: "Second line" }));
    await waitFor(() => expect(mocks.seekPlayback).toHaveBeenCalledWith(2_000));
  });

  it("recenters within the lyrics pane after timing changes and only suspends for manual scrolling", async () => {
    mocks.setLyricsOffset.mockResolvedValue({ offsetMs: 500, selection: null });
    renderNowPlaying();
    const line = await screen.findByRole("button", { name: "First line" });
    const viewport = line.closest<HTMLElement>(".lyrics-scroll")!;
    Object.defineProperty(viewport, "clientHeight", { value: 200 });
    viewport.scrollTop = 100;
    viewport.scrollTo = vi.fn();
    vi.spyOn(viewport, "getBoundingClientRect").mockReturnValue({
      ...layoutRect(0),
      top: 60,
      bottom: 260,
      height: 200,
    });
    vi.spyOn(line, "getBoundingClientRect").mockReturnValue({
      ...layoutRect(0),
      top: 220,
      bottom: 260,
      height: 40,
    });
    fireEvent.scroll(viewport);
    expect(screen.queryByRole("button", { name: "Resume follow" })).toBeNull();
    fireEvent.wheel(viewport, { deltaY: 50 });
    expect(
      screen.getByRole("button", { name: "Resume follow" }),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "Show lyrics half a second later" }),
    );
    await waitFor(() =>
      expect(viewport.scrollTo).toHaveBeenCalledWith(
        expect.objectContaining({ top: 180 }),
      ),
    );
    expect(screen.queryByRole("button", { name: "Resume follow" })).toBeNull();
  });

  it("keeps provider failures quiet and retryable", async () => {
    mocks.resolveLyrics.mockRejectedValueOnce(new Error("Network unavailable"));
    renderNowPlaying();

    expect(await screen.findByText("Network unavailable")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /retry/i }));
    expect(await screen.findByText("First line")).toBeInTheDocument();
    expect(mocks.resolveLyrics).toHaveBeenCalledTimes(2);
  });

  it("keeps plain lyrics visible while explaining review-only synchronized matches", async () => {
    mocks.resolveLyrics.mockResolvedValueOnce({
      document: {
        source: "lrclib",
        synced: false,
        instrumental: false,
        lines: [],
        plainText: "Plain fallback",
      },
      candidates: [
        {
          id: 42,
          trackName: "Track",
          artistName: "Artist",
          albumName: "Album (Deluxe Edition)",
          durationSeconds: 126,
          hasSyncedLyrics: true,
          confidence: "review",
          durationDeltaMs: 6_000,
          reasons: [
            "Album base matches; release edition differs",
            "Automatic duration tolerance was exceeded",
          ],
        },
      ],
      message:
        "Plain lyrics are shown. Synchronized alternatives need confirmation.",
    });
    mocks.chooseLyricsCandidate.mockResolvedValueOnce({
      document: {
        source: "lrclib",
        synced: true,
        instrumental: false,
        lines: [{ timestampMs: 1_000, text: "Chosen line" }],
        plainText: null,
      },
      candidates: [],
      message: null,
    });
    renderNowPlaying();

    expect(await screen.findByText("Plain fallback")).toBeInTheDocument();
    expect(screen.getByText("Review match")).toBeInTheDocument();
    expect(
      screen.getByText(/automatic duration tolerance was exceeded/i),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Use these lyrics" }));

    await waitFor(() =>
      expect(mocks.chooseLyricsCandidate).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000001",
        42,
      ),
    );
    expect(await screen.findByText("Chosen line")).toBeInTheDocument();
  });

  it("keeps queue consumers out of progress renders", async () => {
    const queueRender = vi.fn();
    function QueueRead() {
      usePlayer();
      queueRender();
      return null;
    }
    function Clock() {
      return <span>{useProgress()}</span>;
    }
    render(
      <PlayerProvider initialSnapshot={snapshot()}>
        <Clock />
        <QueueRead />
      </PlayerProvider>,
    );
    await waitFor(() => expect(mocks.onPlayerState).toHaveBeenCalled());
    const publish = mocks.onPlayerState.mock.calls.at(-1)![0];
    const before = queueRender.mock.calls.length;
    for (const positionMs of [1750, 2000, 2250, 2500])
      act(() => publish({ ...snapshot(), positionMs }));
    expect(screen.getByText("2500")).toBeInTheDocument();
    expect(queueRender).toHaveBeenCalledTimes(before);
  });

  it("cancels a pending resolution when the lyrics panel closes", async () => {
    mocks.resolveLyrics.mockImplementationOnce(() => new Promise(() => {}));
    renderNowPlaying();
    await waitFor(() => expect(mocks.resolveLyrics).toHaveBeenCalled());
    const signal = mocks.resolveLyrics.mock.calls.at(-1)![2] as AbortSignal;
    expect(signal.aborted).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Hide lyrics" }));
    expect(signal.aborted).toBe(true);
  });

  it("defers hidden lyric requests until shown", async () => {
    window.localStorage.setItem("basis.now-playing.lyrics-visible", "false");
    renderNowPlaying();
    expect(mocks.resolveLyrics).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Show lyrics" }));
    expect(await screen.findByText("First line")).toBeInTheDocument();
  });

  it("persists the manual lyrics visibility preference locally", async () => {
    const first = renderNowPlaying();

    expect(await screen.findByText("First line")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Hide lyrics" }));
    expect(screen.queryByText("First line")).not.toBeInTheDocument();
    expect(
      window.localStorage.getItem("basis.now-playing.lyrics-visible"),
    ).toBe("false");

    first.unmount();
    renderNowPlaying();
    expect(
      await screen.findByRole("button", { name: "Show lyrics" }),
    ).toBeInTheDocument();
    expect(screen.queryByText("First line")).not.toBeInTheDocument();
  });

  it("temporarily centers instrumental tracks without overwriting the manual preference", async () => {
    window.localStorage.setItem("basis.now-playing.lyrics-visible", "true");
    mocks.resolveLyrics.mockResolvedValueOnce({
      document: {
        source: "embedded",
        synced: false,
        instrumental: true,
        lines: [],
        plainText: null,
      },
      candidates: [],
      message: null,
    });

    const view = renderNowPlaying();

    expect(
      await screen.findByRole("button", {
        name: "Lyrics unavailable for instrumental track",
      }),
    ).toBeDisabled();
    expect(screen.queryByRole("heading", { name: "Lyrics" })).toBeNull();
    expect(view.container.querySelector(".now-playing-layout")).toHaveAttribute(
      "data-artwork-only",
      "true",
    );
    expect(
      window.localStorage.getItem("basis.now-playing.lyrics-visible"),
    ).toBe("true");
  });

  it("restores the manual lyric mode after an instrumental track changes back to vocals", async () => {
    let publishTrack: ((event: PlayerTrackChangedEvent) => void) | undefined;
    const initial = snapshot();
    const instrumental = snapshot(
      "00000000-0000-0000-0000-000000000002",
      "Instrumental",
    );
    const vocal = snapshot(
      "00000000-0000-0000-0000-000000000003",
      "Vocals return",
    );
    window.localStorage.setItem("basis.now-playing.lyrics-visible", "true");
    mocks.getPlayerState.mockResolvedValue(initial);
    mocks.onPlayerTrackChanged.mockImplementationOnce((listener) => {
      publishTrack = listener;
      return Promise.resolve(vi.fn());
    });
    mocks.resolveLyrics
      .mockResolvedValueOnce(syncedLyrics("Opening line"))
      .mockResolvedValueOnce(instrumentalLyrics())
      .mockResolvedValueOnce(syncedLyrics("Lyrics restored"));

    const view = renderNowPlaying({ connect: true, initialSnapshot: initial });
    expect(await screen.findByText("Opening line")).toBeInTheDocument();

    act(() => publishTrack?.({ currentTrack: instrumental.currentTrack }));
    expect(
      await screen.findByRole("button", {
        name: "Lyrics unavailable for instrumental track",
      }),
    ).toBeDisabled();
    expect(view.container.querySelector(".now-playing-layout")).toHaveAttribute(
      "data-artwork-only",
      "true",
    );

    act(() => publishTrack?.({ currentTrack: vocal.currentTrack }));
    expect(await screen.findByText("Lyrics restored")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Hide lyrics" })).toHaveAttribute(
      "aria-expanded",
      "true",
    );
    expect(
      view.container.querySelector(".now-playing-layout"),
    ).not.toHaveAttribute("data-artwork-only");
    expect(
      window.localStorage.getItem("basis.now-playing.lyrics-visible"),
    ).toBe("true");
  });

  it("completes and interrupts artwork recomposition without delaying lyric visibility", async () => {
    const animateDescriptor = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      "animate",
    );
    const rectSpy = vi
      .spyOn(Element.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: Element) {
        const artworkOnly =
          this instanceof HTMLElement &&
          this.classList.contains("now-playing-artwork") &&
          this.closest(".now-playing-layout")?.hasAttribute(
            "data-artwork-only",
          );
        return layoutRect(artworkOnly ? 420 : 120);
      });
    const animations = Array.from({ length: 3 }, () => fakeAnimation());
    const animate = vi
      .fn()
      .mockReturnValueOnce(animations[0].animation)
      .mockReturnValueOnce(animations[1].animation)
      .mockReturnValueOnce(animations[2].animation);
    Object.defineProperty(HTMLElement.prototype, "animate", {
      configurable: true,
      value: animate,
    });

    try {
      renderNowPlaying();
      expect(await screen.findByText("First line")).toBeInTheDocument();

      fireEvent.click(screen.getByRole("button", { name: "Hide lyrics" }));
      expect(screen.queryByText("First line")).not.toBeInTheDocument();
      expect(animate).toHaveBeenCalledTimes(1);
      animations[0].finish();

      fireEvent.click(screen.getByRole("button", { name: "Show lyrics" }));
      expect(await screen.findByText("First line")).toBeInTheDocument();
      expect(animations[0].cancel).not.toHaveBeenCalled();
      expect(animate).toHaveBeenCalledTimes(2);

      fireEvent.click(screen.getByRole("button", { name: "Hide lyrics" }));
      expect(animations[1].cancel).toHaveBeenCalledOnce();
      expect(animate).toHaveBeenCalledTimes(3);
    } finally {
      rectSpy.mockRestore();
      if (animateDescriptor) {
        Object.defineProperty(
          HTMLElement.prototype,
          "animate",
          animateDescriptor,
        );
      } else {
        delete (HTMLElement.prototype as Partial<HTMLElement>).animate;
      }
    }
  });

  it("persists a per-track offset and applies it to lyric seeking", async () => {
    mocks.setLyricsOffset.mockResolvedValue({ offsetMs: 500, selection: null });
    renderNowPlaying();

    expect(await screen.findByText("First line")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", {
        name: "Show lyrics half a second later",
      }),
    );
    await waitFor(() =>
      expect(mocks.setLyricsOffset).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000001",
        500,
      ),
    );
    expect(
      await screen.findByText("Timing: +0.5 s (later)"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Second line" }));
    await waitFor(() => expect(mocks.seekPlayback).toHaveBeenCalledWith(2_500));
  });

  it("searches deliberately and persists a manually selected recording", async () => {
    mocks.searchLyrics.mockResolvedValue({
      document: null,
      candidates: [
        {
          id: 91,
          trackName: "Track (Live)",
          artistName: "Artist",
          albumName: "Live Album",
          durationSeconds: 125,
          hasSyncedLyrics: true,
          instrumental: false,
          confidence: "review",
          durationDeltaMs: 5_000,
          reasons: ["Manual search result"],
        },
      ],
      message: "Confirm the recording you want.",
      offsetMs: 0,
      selection: null,
    });
    mocks.chooseLyricsCandidate.mockResolvedValue({
      ...syncedLyrics("Manual choice"),
      offsetMs: 0,
      selection: {
        source: "lrclib",
        providerId: 91,
        trackName: "Track (Live)",
        artistName: "Artist",
        albumName: "Live Album",
        durationSeconds: 125,
      },
    });
    renderNowPlaying();

    expect(await screen.findByText("First line")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Find lyrics" }));
    fireEvent.click(screen.getByRole("button", { name: "Search LRCLIB" }));
    await waitFor(() =>
      expect(mocks.searchLyrics).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000001",
        {
          trackName: "Track",
          artistName: "Artist",
          albumName: "Album",
          durationSeconds: 120,
        },
      ),
    );
    fireEvent.click(
      await screen.findByRole("button", {
        name: "Use these lyrics",
      }),
    );
    expect(await screen.findByText("Manual choice")).toBeInTheDocument();
    expect(screen.getByText(/selected lrclib match/i)).toHaveTextContent(
      "Track (Live) · Artist",
    );
  });
});

function renderNowPlaying({
  connect = false,
  initialSnapshot = snapshot(),
}: {
  connect?: boolean;
  initialSnapshot?: PlayerSnapshot;
} = {}) {
  return render(
    <MemoryRouter>
      <PlayerProvider connect={connect} initialSnapshot={initialSnapshot}>
        <NowPlaying />
      </PlayerProvider>
    </MemoryRouter>,
  );
}

function snapshot(
  id = "00000000-0000-0000-0000-000000000001",
  title = "Track",
): PlayerSnapshot {
  const track = {
    id,
    relPath: `Artist/Album/${title}.flac`,
    title,
    artist: "Artist",
    artists: ["Artist"],
    albumArtist: "Artist",
    album: "Album",
    year: null,
    trackNo: 1,
    discNo: 1,
    genres: [],
    composer: null,
    durationMs: 120_000,
    codec: "flac",
    container: "flac",
    sampleRate: 44_100,
    bitDepth: 16,
    channels: 2,
    bitrate: 800,
    artworkKey: null,
    addedAt: 0,
    lastPlayed: null,
    lastRecent: null,
    playCount: 0,
    favorite: false,
  };
  return {
    status: "playing",
    queue: [{ queueId: "queue-1", track }],
    playOrder: ["queue-1"],
    currentIndex: 0,
    currentTrack: { queueId: "queue-1", track },
    positionMs: 1_500,
    durationMs: 120_000,
    volume: 80,
    muted: false,
    shuffle: false,
    repeat: "off",
    error: null,
    outputDevice: null,
  };
}

function syncedLyrics(text: string) {
  return {
    document: {
      source: "lrclib" as const,
      synced: true,
      instrumental: false,
      lines: [{ timestampMs: 1_000, text }],
      plainText: null,
    },
    candidates: [],
    message: null,
  };
}

function instrumentalLyrics() {
  return {
    document: {
      source: "embedded" as const,
      synced: false,
      instrumental: true,
      lines: [],
      plainText: null,
    },
    candidates: [],
    message: null,
  };
}

function layoutRect(left: number): DOMRect {
  return {
    bottom: 384,
    height: 384,
    left,
    right: left + 384,
    top: 0,
    width: 384,
    x: left,
    y: 0,
    toJSON: () => ({}),
  };
}

function fakeAnimation() {
  let finish: (() => void) | undefined;
  const cancel = vi.fn();
  const animation = {
    addEventListener: vi.fn((type: string, listener: EventListener) => {
      if (type === "finish") finish = () => listener(new Event("finish"));
    }),
    cancel,
  } as unknown as Animation;
  return { animation, cancel, finish: () => finish?.() };
}
