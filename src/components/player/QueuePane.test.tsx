import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { defaults, useOptions, usePreview } from "../listening/model";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PlayerSnapshot, TrackDto } from "../../lib/types";

const mocks = vi.hoisted(() => ({
  waveform: vi.fn(),
  seekPlayback: vi.fn(),
  reorderPlaybackQueue: vi.fn(),
  clearUpcomingPlayback: vi.fn(),
  changeQueue: vi.fn(),
  setPlaybackMuted: vi.fn(),
  createPlaylist: vi.fn(),
  nextTrack: vi.fn(),
  resumePlayback: vi.fn(),
}));

vi.mock("../../lib/tauri", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/tauri")>()),
  listening: { waveform: mocks.waveform },
  seekPlayback: mocks.seekPlayback,
  reorderPlaybackQueue: mocks.reorderPlaybackQueue,
  clearUpcomingPlayback: mocks.clearUpcomingPlayback,
  changeQueue: mocks.changeQueue,
  setPlaybackMuted: mocks.setPlaybackMuted,
  createPlaylist: mocks.createPlaylist,
  nextTrack: mocks.nextTrack,
  resumePlayback: mocks.resumePlayback,
}));

import { PlayerBar } from "./PlayerBar";
import { PlayerProvider, PlayerKeyboardShortcuts } from "./PlayerContext";
import { QueuePane } from "./QueuePane";

describe("QueuePane", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.waveform.mockResolvedValue([]);
  });

  it("places stop and cancel on the current track", async () => {
    const initial = snapshot();
    mocks.changeQueue.mockResolvedValue({
      ...initial,
      stopAfter: initial.currentTrack!.queueId,
    });
    renderQueue(initial);
    fireEvent.click(screen.getByRole("button", { name: "Open queue" }));
    const stop = screen.getByRole("button", { name: "Stop after this track" });
    expect(stop.closest("li")).toHaveAttribute("data-current");
    fireEvent.click(stop);
    expect(
      await screen.findByRole("button", { name: "Cancel stop" }),
    ).toHaveAttribute("aria-pressed", "true");
  });
  it("enables queue continuation only by explicit request", async () => {
    const initial = snapshot();
    mocks.changeQueue.mockResolvedValue({ ...initial, autoplay: true });
    renderQueue(initial);
    fireEvent.click(screen.getByRole("button", { name: "Open queue" }));
    const button = screen.getByRole("button", {
      name: "Continue with daily mix",
    });
    expect(button).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(button);
    await waitFor(() => expect(button).toHaveAttribute("aria-pressed", "true"));
    expect(mocks.changeQueue).toHaveBeenCalledWith({
      action: "autoplay",
      enabled: true,
    });
  });
  it("bounds the mounted rows of a full queue", () => {
    const initial = snapshot();
    initial.queue = Array.from({ length: 10000 }, (_, i) => ({
      queueId: "queue-" + (i + 1),
      track: track(i + 1),
    }));
    initial.playOrder = initial.queue.map((item) => item.queueId);
    const { container } = renderQueue(initial);
    fireEvent.click(screen.getByRole("button", { name: "Open queue" }));
    const rows = container.querySelectorAll(".queue-items li");
    expect(rows.length).toBeGreaterThan(0);
    expect(rows.length).toBeLessThan(80);
    expect(rows[0]).toHaveAttribute("aria-setsize", "10000");
  });

  it("previews the offset lyric without seeking and falls back to the ordinary timeline", async () => {
    vi.useFakeTimers();
    const initial = snapshot();
    mocks.seekPlayback.mockResolvedValue(initial);
    mocks.waveform.mockResolvedValue([48, 120, 10, 80]);
    usePreview.setState({
      trackId: "track-2",
      offset: 500,
      lines: [
        { timestampMs: 1000, text: "Intro" },
        { timestampMs: 2000, text: "Verse" },
      ],
    });
    const view = renderQueue(initial);
    try {
      await act(async () => vi.advanceTimersByTimeAsync(500));
      const bar = screen.getByLabelText("Playback position");
      expect(mocks.waveform).toHaveBeenCalledOnce();
      expect(bar.closest(".timeline-scrub")).toHaveAttribute("data-wave");
      fireEvent.change(bar, { target: { value: "2250" } });
      expect(screen.getByText("Intro")).toBeVisible();
      expect(mocks.seekPlayback).not.toHaveBeenCalled();
      fireEvent.pointerUp(bar);
      expect(mocks.seekPlayback).toHaveBeenCalledWith(2250);
      await act(async () => {
        useOptions.setState({ waveform: false });
      });
      expect(bar.closest(".timeline-scrub")).not.toHaveAttribute("data-wave");
    } finally {
      view.unmount();
      useOptions.setState(defaults);
      usePreview.setState({ trackId: undefined, offset: 0, lines: [] });
      vi.useRealTimers();
    }
  });

  it("keeps keyboard navigation inside the queue and restores the opener", async () => {
    renderQueue(snapshot());
    const open = screen.getByRole("button", { name: "Open queue" });
    open.focus();
    fireEvent.click(open);
    const close = within(
      screen.getByRole("dialog", { name: "Queue" }),
    ).getByRole("button", { name: "Close queue" });
    await waitFor(() => expect(close).toHaveFocus());
    fireEvent.keyDown(close, { key: "Tab", shiftKey: true });
    expect(document.activeElement).not.toBe(close);
    expect(screen.getByRole("dialog", { name: "Queue" })).toContainElement(
      document.activeElement as HTMLElement,
    );
    fireEvent.keyDown(document.activeElement!, { key: "Tab" });
    expect(close).toHaveFocus();
    fireEvent.keyDown(close, { key: "Escape" });
    await waitFor(() => expect(open).toHaveFocus());
  });

  it("mutes without replacing the chosen volume", async () => {
    const initial = snapshot();
    mocks.setPlaybackMuted
      .mockResolvedValueOnce({ ...initial, muted: true })
      .mockResolvedValueOnce(initial);
    renderQueue(initial);
    fireEvent.click(screen.getByRole("button", { name: "Mute" }));
    const unmute = await screen.findByRole("button", { name: "Unmute" });
    expect(screen.getByRole("slider", { name: "Volume" })).toHaveValue("80");
    fireEvent.click(unmute);
    await waitFor(() =>
      expect(mocks.setPlaybackMuted).toHaveBeenLastCalledWith(false),
    );
  });

  it("clears upcoming items without removing history or the current item", async () => {
    const initial = snapshot();
    mocks.clearUpcomingPlayback.mockResolvedValue({
      ...initial,
      queue: initial.queue.slice(0, 2),
      playOrder: initial.playOrder.slice(0, 2),
    });
    renderQueue(initial);
    fireEvent.click(screen.getByRole("button", { name: "Open queue" }));
    fireEvent.click(screen.getByRole("button", { name: "Queue actions" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Clear upcoming" }));
    await screen.findByText("Upcoming tracks cleared.");
    expect(screen.getByText("Track 1")).toBeInTheDocument();
    expect(screen.queryByText("Track 3")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Queue actions" }));
    expect(
      screen.getByRole("menuitem", { name: "Clear upcoming" }),
    ).toBeDisabled();
  });

  it("saves a new playlist in displayed order, retaining repeated tracks", async () => {
    const initial = snapshot();
    initial.queue[3].track = initial.queue[1].track;
    initial.playOrder = ["queue-1", "queue-2", "queue-4", "queue-3"];
    mocks.createPlaylist.mockResolvedValue({});
    renderQueue(initial);
    fireEvent.click(screen.getByRole("button", { name: "Open queue" }));
    fireEvent.click(screen.getByRole("button", { name: "Queue actions" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Save as playlist" }));
    fireEvent.change(
      screen.getByRole("textbox", { name: "New static playlist" }),
      { target: { value: "My queue" } },
    );
    fireEvent.click(screen.getByRole("button", { name: "Save playlist" }));
    await waitFor(() =>
      expect(mocks.createPlaylist).toHaveBeenCalledWith(
        expect.objectContaining({
          name: "My queue",
          type: "static",
          items: [
            expect.objectContaining({ path: initial.queue[0].track.relPath }),
            expect.objectContaining({ path: initial.queue[1].track.relPath }),
            expect.objectContaining({ path: initial.queue[1].track.relPath }),
            expect.objectContaining({ path: initial.queue[2].track.relPath }),
          ],
        }),
      ),
    );
  });

  it("does not redispatch native media keys in the webview", () => {
    renderQueue(snapshot());
    fireEvent.keyDown(window, { key: "MediaTrackNext" });
    fireEvent.keyDown(window, { key: "MediaPlayPause" });
    expect(mocks.nextTrack).not.toHaveBeenCalled();
    expect(mocks.resumePlayback).not.toHaveBeenCalled();
  });

  it("distinguishes history, current and upcoming tracks and reorders upcoming items", async () => {
    const initial = snapshot();
    const reordered = {
      ...initial,
      queue: [
        initial.queue[0],
        initial.queue[1],
        initial.queue[3],
        initial.queue[2],
      ],
      playOrder: ["queue-1", "queue-2", "queue-4", "queue-3"],
    };
    mocks.reorderPlaybackQueue.mockResolvedValue(reordered);

    const { container } = render(
      <MemoryRouter>
        <PlayerProvider connect={false} initialSnapshot={initial}>
          <PlayerBar />
          <QueuePane />
        </PlayerProvider>
      </MemoryRouter>,
    );

    fireEvent.click(screen.getByRole("button", { name: "Open queue" }));
    expect(screen.getByText("Played")).toBeInTheDocument();
    expect(screen.getByText("Now playing")).toBeInTheDocument();
    expect(screen.getByText("Up next")).toBeInTheDocument();
    expect(
      container.querySelector('[data-queue-state="history"]'),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Move Track 3 down" }));
    await waitFor(() =>
      expect(mocks.reorderPlaybackQueue).toHaveBeenCalledWith("queue-3", 3),
    );
    expect(
      await screen.findByText("Moved Track 3 to queue position 4."),
    ).toBeInTheDocument();
  });

  it("accepts drag insertion between upcoming tracks", async () => {
    const initial = snapshot();
    mocks.reorderPlaybackQueue.mockResolvedValue(initial);
    renderQueue(initial);

    fireEvent.click(screen.getByRole("button", { name: "Open queue" }));
    const transfer = memoryDataTransfer();
    fireEvent.dragStart(
      screen.getByRole("button", { name: "Drag Track 4 to reorder" }),
      { dataTransfer: transfer },
    );
    const target = screen.getByText("Track 3").closest("li");
    expect(target).not.toBeNull();
    fireEvent.dragOver(target!, { dataTransfer: transfer });
    expect(target).toHaveAttribute("data-drop-target", "true");
    fireEvent.drop(target!, { dataTransfer: transfer });

    await waitFor(() =>
      expect(mocks.reorderPlaybackQueue).toHaveBeenCalledWith("queue-4", 2),
    );
  });
});

function renderQueue(initial: PlayerSnapshot) {
  return render(
    <MemoryRouter>
      <PlayerProvider connect={false} initialSnapshot={initial}>
        <PlayerKeyboardShortcuts />
        <PlayerBar />
        <QueuePane />
      </PlayerProvider>
    </MemoryRouter>,
  );
}

function snapshot(): PlayerSnapshot {
  const queue = Array.from({ length: 4 }, (_, index) => ({
    queueId: `queue-${index + 1}`,
    track: track(index + 1),
  }));
  return {
    status: "playing",
    queue,
    playOrder: queue.map((item) => item.queueId),
    currentIndex: 1,
    currentTrack: queue[1],
    positionMs: 15_000,
    durationMs: 120_000,
    volume: 80,
    muted: false,
    shuffle: false,
    repeat: "off",
    error: null,
    outputDevice: null,
  };
}

function track(index: number): TrackDto {
  return {
    id: `track-${index}`,
    relPath: `Artist/Album/Track ${index}.flac`,
    title: `Track ${index}`,
    artist: "Artist",
    artists: ["Artist"],
    albumArtist: "Artist",
    album: "Album",
    year: 2026,
    trackNo: index,
    discNo: 1,
    genres: [],
    composer: null,
    durationMs: 120_000,
    codec: "flac",
    container: "flac",
    sampleRate: 44_100,
    bitDepth: 16,
    channels: 2,
    bitrate: 900,
    artworkKey: null,
    addedAt: 0,
    lastPlayed: null,
    lastRecent: null,
    playCount: 0,
    favorite: false,
  };
}

function memoryDataTransfer(): DataTransfer {
  const values = new Map<string, string>();
  return {
    effectAllowed: "none",
    dropEffect: "none",
    getData: (type: string) => values.get(type) ?? "",
    setData: (type: string, value: string) => values.set(type, value),
  } as unknown as DataTransfer;
}
