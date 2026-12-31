import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { TrackDto } from "../../lib/types";

vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    scrollToIndex: vi.fn(),
    getTotalSize: () => count * 54,
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({
        index,
        key: index,
        start: index * 54,
        size: 54,
      })),
  }),
}));

vi.mock("../../theme/ThemeProvider", () => ({
  useTheme: () => ({ tokens: {} }),
}));

import { TrackList } from "./TrackList";

describe("TrackList actions", () => {
  it("moves keyboard focus across discs and selects a range without playing", async () => {
    const play = vi.fn(),
      select = vi.fn();
    const tracks = [
      fixtureTrack("first", "One"),
      { ...fixtureTrack("second", "Two"), discNo: 2 },
      { ...fixtureTrack("third", "Three"), discNo: 2 },
    ];
    render(
      <TrackList
        showDiscs
        tracks={tracks}
        onPlayTrack={play}
        onSelectionChange={select}
      />,
    );
    const [a, b, c] = tracks.map((t) =>
      screen.getByText(t.title!).closest("button")!,
    );
    a.focus();
    fireEvent.keyDown(a, { key: "ArrowDown", shiftKey: true });
    await waitFor(() => expect(b).toHaveFocus());
    expect(select).toHaveBeenCalledWith(["first", "second"]);
    fireEvent.keyDown(b, { key: "End" });
    await waitFor(() => expect(c).toHaveFocus());
    fireEvent.keyDown(c, { key: "Home" });
    await waitFor(() => expect(a).toHaveFocus());
    expect(play).not.toHaveBeenCalled();
  });
  it("keeps disc headers and track actions in one viewport", () => {
    const second = { ...fixtureTrack("second", "Two"), discNo: 2 };
    const play = vi.fn();
    render(
      <TrackList
        showDiscs
        albumArtist="Artist"
        tracks={[fixtureTrack(), second]}
        onPlayTrack={play}
      />,
    );
    expect(screen.getAllByRole("listbox")).toHaveLength(1);
    expect(screen.getByText("Disc 1")).toBeVisible();
    expect(screen.getByText("Disc 2")).toBeVisible();
    fireEvent.click(screen.getByText("Two"));
    expect(play).toHaveBeenCalledWith(second);
  });
  it("suppresses the browser menu and exposes the same actions from an explicit button", () => {
    const track = fixtureTrack();
    render(
      <TrackList
        tracks={[track]}
        onAddToPlaylist={vi.fn()}
        onFavorite={vi.fn()}
      />,
    );

    const row = screen.getByRole("option");
    expect(fireEvent.contextMenu(row, { clientX: 120, clientY: 80 })).toBe(
      false,
    );
    expect(
      screen.getByRole("menuitem", { name: "Add to playlist" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("menuitem", { name: "Add to Favorites" }),
    ).toBeInTheDocument();

    fireEvent.keyDown(window, { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "Actions for Song" }));
    expect(
      screen.getByRole("menuitem", { name: "Add to playlist" }),
    ).toBeInTheDocument();
  });

  it("selects with Ctrl+Click and Shift+Click without selecting on plain click or right-click", () => {
    const onSelectionChange = vi.fn();
    const onPlayTrack = vi.fn();
    const tracks = [
      fixtureTrack("track-1", "One"),
      fixtureTrack("track-2", "Two"),
      fixtureTrack("track-3", "Three"),
    ];
    render(
      <TrackList
        tracks={tracks}
        selectedIds={[]}
        onSelectionChange={onSelectionChange}
        onPlayTrack={onPlayTrack}
      />,
    );

    fireEvent.click(screen.getByText("One"));
    expect(onPlayTrack).toHaveBeenCalledWith(tracks[0]);
    expect(onSelectionChange).not.toHaveBeenCalled();

    fireEvent.contextMenu(screen.getAllByRole("option")[0], {
      clientX: 100,
      clientY: 60,
    });
    expect(onSelectionChange).not.toHaveBeenCalled();

    fireEvent.click(screen.getByText("One"), {
      ctrlKey: true,
    });
    expect(onSelectionChange).toHaveBeenLastCalledWith(["track-1"]);

    fireEvent.click(screen.getByText("Three"), {
      shiftKey: true,
    });
    expect(onSelectionChange).toHaveBeenLastCalledWith([
      "track-1",
      "track-2",
      "track-3",
    ]);
  });

  it("starts a range selection directly with Shift+Click", () => {
    const onSelectionChange = vi.fn();
    render(
      <TrackList
        tracks={[
          fixtureTrack("track-1", "One"),
          fixtureTrack("track-2", "Two"),
          fixtureTrack("track-3", "Three"),
        ]}
        selectedIds={[]}
        onSelectionChange={onSelectionChange}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: /One/ }), {
      shiftKey: true,
    });
    expect(onSelectionChange).toHaveBeenLastCalledWith(["track-1"]);

    fireEvent.click(screen.getByRole("button", { name: /Three/ }), {
      shiftKey: true,
    });
    expect(onSelectionChange).toHaveBeenLastCalledWith([
      "track-1",
      "track-2",
      "track-3",
    ]);
  });

  it("keeps guest credits while omitting redundant album labels", () => {
    render(
      <TrackList
        albumArtist="Artist"
        tracks={[
          fixtureTrack(),
          {
            ...fixtureTrack("other", "Guest song"),
            artist: "Artist ft. Guest",
          },
        ]}
      />,
    );
    expect(screen.queryByText("Artist")).not.toBeInTheDocument();
    expect(screen.queryByText("Album")).not.toBeInTheDocument();
    expect(screen.getByText("Artist ft. Guest")).toBeVisible();
  });

  it("shows selected metadata independently of artist", () => {
    render(
      <TrackList
        tracks={[fixtureTrack()]}
        visibleFields={["title", "year", "genre", "codec"]}
      />,
    );
    expect(screen.getByText("2026 · Test · FLAC")).toBeVisible();
    expect(screen.queryByText("Artist")).not.toBeInTheDocument();
  });

  it("shows a recent listen before the first counted play", () => {
    const lastRecent = Date.UTC(2026, 11, 26, 20, 0);
    render(
      <TrackList
        tracks={[
          { ...fixtureTrack(), lastRecent, lastPlayed: null, playCount: 0 },
        ]}
        visibleFields={["title", "lastRecent", "playCount"]}
      />,
    );
    expect(
      screen.getByText(new Date(lastRecent).toLocaleString() + " · 0 plays"),
    ).toBeVisible();
  });

  it("announces and styles the current playing track", () => {
    const { rerender } = render(
      <TrackList
        tracks={[fixtureTrack("track-id", "Song")]}
        playing
        playingTrackId="track-id"
      />,
    );

    expect(screen.getByRole("option")).toHaveAttribute("aria-current", "true");
    expect(screen.getByLabelText("Now playing")).toHaveAttribute("data-active");
    rerender(
      <TrackList
        tracks={[fixtureTrack("track-id", "Song")]}
        playing={false}
        playingTrackId="track-id"
      />,
    );
    expect(screen.getByLabelText("Now playing")).not.toHaveAttribute(
      "data-active",
    );
  });
});

function fixtureTrack(id = "track-id", title = "Song"): TrackDto {
  return {
    id,
    relPath: `Artist/Album/${id}.flac`,
    title,
    artist: "Artist",
    artists: ["Artist"],
    albumArtist: "Artist",
    album: "Album",
    year: 2026,
    trackNo: 1,
    discNo: 1,
    genres: ["Test"],
    composer: null,
    durationMs: 180_000,
    codec: "flac",
    container: "flac",
    sampleRate: 44_100,
    bitDepth: 16,
    channels: 2,
    bitrate: null,
    artworkKey: null,
    addedAt: 0,
    lastPlayed: null,
    lastRecent: null,
    playCount: 0,
    favorite: false,
  };
}
