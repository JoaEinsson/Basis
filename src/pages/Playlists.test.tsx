import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import { PlayerProvider } from "../components/player/PlayerContext";
import type {
  ResolvedPlaylist,
  ResolvedPlaylistItem,
  StaticPlaylistItem,
  TrackDto,
} from "../lib/types";

vi.mock("../theme/ThemeProvider", () => ({ useTheme: () => ({ tokens: {} }) }));
vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getTotalSize: () => count * 62,
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({
        index,
        key: index,
        start: index * 62,
        size: 62,
      })),
  }),
}));

const mocks = vi.hoisted(() => ({
  executeLibraryQuery: vi.fn(),
  listPlaylists: vi.fn(),
  createPlaylist: vi.fn(),
  parseLibraryQuery: vi.fn(),
  resolvePlaylist: vi.fn(),
  updatePlaylist: vi.fn(),
}));

vi.mock("../lib/tauri", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/tauri")>()),
  executeLibraryQuery: mocks.executeLibraryQuery,
  listPlaylists: mocks.listPlaylists,
  createPlaylist: mocks.createPlaylist,
  parseLibraryQuery: mocks.parseLibraryQuery,
  resolvePlaylist: mocks.resolvePlaylist,
  updatePlaylist: mocks.updatePlaylist,
}));

import {
  Playlists,
  reorderPlaylistItems,
  StaticPlaylistEditor,
  staticPlaylistItemPresentation,
} from "./Playlists";

describe("Playlists", () => {
  it("adds tracks in selection order across pages without starting playback", async () => {
    const save = vi.fn().mockResolvedValue(true),
      play = vi.fn();
    const tracks = [track("First/one.flac"), track("Second/two.flac")];
    mocks.executeLibraryQuery.mockImplementation(async ({ page }) => ({
      items: { kind: "tracks", items: [tracks[page]] },
      hasMore: page === 0,
    }));
    render(
      <StaticPlaylistEditor
        resolved={staticPlaylist([])}
        saving={false}
        onSave={save}
        onPlay={play}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Add tracks" }));
    fireEvent.click(await screen.findByRole("checkbox", { name: /one/ }));
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(await screen.findByRole("checkbox", { name: /two/ }));
    fireEvent.click(screen.getByRole("button", { name: "Add (2)" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(
      save.mock.calls[0][0].items.map((i: StaticPlaylistItem) => i.path),
    ).toEqual(tracks.map((t) => t.relPath));
    expect(play).not.toHaveBeenCalled();
  });
  it("shows a proposed path and waits for confirmation before linking", () => {
    const save = vi.fn(),
      resolved = staticPlaylist([track("old.flac")]);
    resolved.items[0] = {
      ...resolved.items[0],
      track: null,
      suggested_path: "New/one.flac",
    };
    render(
      <StaticPlaylistEditor
        resolved={resolved}
        saving={false}
        onSave={save}
        onPlay={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Relink" }));
    expect(screen.getByText("New/one.flac")).toBeVisible();
    expect(save).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(save).not.toHaveBeenCalled();
  });

  it("combines visual rules and converts seconds to milliseconds", async () => {
    mocks.listPlaylists.mockResolvedValue({ playlists: [], warnings: [] });
    render(
      <MemoryRouter>
        <Playlists />
      </MemoryRouter>,
    );
    expect(
      await screen.findByRole("button", { name: "Import Playlist" }),
    ).toBeVisible();
    fireEvent.click(
      await screen.findByRole("button", { name: "New playlist" }),
    );
    const change = (name: string, value: string) =>
      fireEvent.change(screen.getByLabelText(name), { target: { value } });
    change("Name", "Long or lossless");
    change("Type", "smart");
    change("Match rules", "or");
    change("Field", "duration");
    change("Comparison", "gte");
    change("Value", "240");
    fireEvent.click(screen.getByRole("button", { name: "Add rule" }));
    change("Field", "codec");
    change("Comparison", "eq");
    change("Value", "flac");
    fireEvent.click(screen.getByRole("button", { name: "Add rule" }));
    fireEvent.click(screen.getByRole("button", { name: "Create" }));
    await waitFor(() =>
      expect(mocks.createPlaylist).toHaveBeenCalledWith(
        expect.objectContaining({
          query: {
            kind: "or",
            items: [
              {
                kind: "predicate",
                field: "duration",
                op: "gte",
                value: 240000,
              },
              { kind: "predicate", field: "codec", op: "eq", value: "flac" },
            ],
          },
        }),
      ),
    );
  });
  it("creates a smart playlist from the shared query parser", async () => {
    mocks.listPlaylists.mockResolvedValue({ playlists: [], warnings: [] });
    mocks.parseLibraryQuery.mockResolvedValue({
      kind: "predicate",
      field: "favorite",
      op: "eq",
      value: true,
    });
    mocks.createPlaylist.mockResolvedValue({
      type: "smart",
      schema_version: 1,
      id: "playlist-id",
      name: "Loved",
      query: { kind: "and", items: [] },
      sort: [],
    });
    render(
      <MemoryRouter>
        <Playlists />
      </MemoryRouter>,
    );
    expect(
      await screen.findByRole("button", { name: "Import Playlist" }),
    ).toBeVisible();
    fireEvent.click(
      await screen.findByRole("button", { name: "New playlist" }),
    );
    fireEvent.change(screen.getByLabelText("Name"), {
      target: { value: "Loved" },
    });
    fireEvent.change(screen.getByLabelText("Type"), {
      target: { value: "smart" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Advanced query" }));
    fireEvent.change(screen.getByLabelText("Query"), {
      target: { value: "favorite:true" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Create" }));
    await waitFor(() =>
      expect(mocks.createPlaylist).toHaveBeenCalledWith({
        type: "smart",
        name: "Loved",
        query: {
          kind: "predicate",
          field: "favorite",
          op: "eq",
          value: true,
        },
        sort: [{ field: "title", direction: "asc" }],
      }),
    );
  });

  it("reorders static items without changing their portable paths", () => {
    const items = [item("Artist/Album/01.flac"), item("Other/02.m4a")];
    const reordered = reorderPlaylistItems(items, 0, 1);
    expect(reordered.map((entry) => entry.path)).toEqual([
      "Other/02.m4a",
      "Artist/Album/01.flac",
    ]);
    expect(items[0].path).toBe("Artist/Album/01.flac");
  });

  it("does not label a resolved untagged track as missing", () => {
    const resolvedItem: ResolvedPlaylistItem = {
      item: item("Café/four.wav"),
      track: track("Café/four.wav"),
      suggested_path: null,
    };

    expect(staticPlaylistItemPresentation(resolvedItem)).toEqual({
      title: "four",
      subtitle: "Unknown artist",
    });
  });

  it("reserves the missing label for an unresolved item", () => {
    const resolvedItem: ResolvedPlaylistItem = {
      item: item("Moved/four.wav"),
      track: null,
      suggested_path: null,
    };

    expect(staticPlaylistItemPresentation(resolvedItem)).toEqual({
      title: "Missing track",
      subtitle: "Moved/four.wav",
    });
  });

  it("accepts a protected dragover payload and reorders on drop", () => {
    const onSave = vi.fn().mockResolvedValue(undefined);
    const resolved = staticPlaylist([
      track("First/one.flac"),
      track("Second/two.flac"),
    ]);
    const { container } = render(
      <StaticPlaylistEditor
        resolved={resolved}
        saving={false}
        onSave={onSave}
        onPlay={vi.fn()}
      />,
    );
    const handles = screen.getAllByRole("button", { name: /to reorder$/i });
    const transfer = memoryDataTransfer();
    fireEvent.dragStart(handles[0], { dataTransfer: transfer });
    const targetRow = handles[1].closest(".playlist-track-row");
    expect(targetRow).not.toBeNull();
    const protectedTransfer = {
      ...transfer,
      getData: () => "",
    } as DataTransfer;
    fireEvent.dragOver(targetRow!, { dataTransfer: protectedTransfer });
    expect(protectedTransfer.dropEffect).toBe("move");
    fireEvent.drop(targetRow!, { dataTransfer: transfer });

    expect(onSave).toHaveBeenCalledWith(
      expect.objectContaining({
        items: [
          expect.objectContaining({ path: "Second/two.flac" }),
          expect.objectContaining({ path: "First/one.flac" }),
        ],
      }),
    );
    expect(container.querySelectorAll(".playlist-track-row")).toHaveLength(2);
  });

  it("confirms destructive playlist cleanup inside the app", () => {
    const onSave = vi.fn().mockResolvedValue(undefined);
    render(
      <StaticPlaylistEditor
        resolved={staticPlaylist([track("First/one.flac")])}
        saving={false}
        onSave={onSave}
        onPlay={vi.fn()}
      />,
    );

    fireEvent.click(
      screen.getByRole("button", { name: "Remove from playlist" }),
    );
    expect(onSave).not.toHaveBeenCalled();
    expect(
      screen.getByRole("heading", { name: "Remove from playlist?" }),
    ).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Remove track" }));

    expect(onSave).toHaveBeenCalledWith(expect.objectContaining({ items: [] }));
  });

  it("keeps large smart playlists editable on later pages", async () => {
    const resolved = staticPlaylist([track("First/one.flac")]);
    const playlist = {
      type: "smart",
      schema_version: 1,
      id: "playlist-id",
      name: "All tracks",
      query: { kind: "and", items: [] },
      sort: [],
    };
    mocks.resolvePlaylist.mockImplementation(
      async (_id: string, page: number) => ({
        ...resolved,
        playlist,
        page_only: true,
        has_more: page === 0,
      }),
    );
    render(
      <MemoryRouter initialEntries={["/playlists/playlist-id"]}>
        <PlayerProvider connect={false}>
          <Routes>
            <Route path="/playlists/:playlistId" element={<Playlists />} />
          </Routes>
        </PlayerProvider>
      </MemoryRouter>,
    );
    expect(
      await screen.findByRole("button", { name: "Play page" }),
    ).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(await screen.findByText("Page 2")).toBeVisible();
    fireEvent.click(screen.getByText("Rules and sorting"));
    fireEvent.click(screen.getByRole("button", { name: "Advanced query" }));
    expect(screen.getByLabelText("Replace query")).toBeEnabled();
    expect(screen.getByRole("button", { name: "Previous" })).toBeEnabled();
    expect(mocks.resolvePlaylist).toHaveBeenLastCalledWith("playlist-id", 1);
  });
  it("renames a playlist through an explicit validated dialog", async () => {
    const resolved = staticPlaylist([track("First/one.flac")]);
    mocks.resolvePlaylist.mockResolvedValue(resolved);
    mocks.updatePlaylist.mockResolvedValue({
      ...resolved.playlist,
      name: "Night drive",
    });
    render(
      <MemoryRouter initialEntries={["/playlists/playlist-id"]}>
        <PlayerProvider connect={false}>
          <Routes>
            <Route path="/playlists/:playlistId" element={<Playlists />} />
          </Routes>
        </PlayerProvider>
      </MemoryRouter>,
    );

    expect(
      await screen.findByRole("heading", { name: "Static" }),
    ).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Export Playlist" }),
    ).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: /rename/i }));
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), {
      target: { value: "Night drive" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(mocks.updatePlaylist).toHaveBeenCalledWith({
        ...resolved.playlist,
        name: "Night drive",
      }),
    );
  });
});

function item(path: string): StaticPlaylistItem {
  return {
    path,
    hint: {
      title: null,
      artist: null,
      album: null,
      duration_ms: null,
      disc_no: null,
      track_no: null,
    },
  };
}

function track(relPath: string): TrackDto {
  return {
    id: relPath,
    relPath,
    title: null,
    artist: null,
    artists: [],
    albumArtist: null,
    album: null,
    year: null,
    trackNo: null,
    discNo: null,
    genres: [],
    composer: null,
    durationMs: 1000,
    codec: "wav",
    container: "wav",
    sampleRate: null,
    bitDepth: null,
    channels: null,
    bitrate: null,
    artworkKey: null,
    addedAt: null,
    lastPlayed: null,
    lastRecent: null,
    playCount: 0,
    favorite: false,
  };
}

function staticPlaylist(tracks: TrackDto[]): ResolvedPlaylist {
  const items = tracks.map((value) => item(value.relPath));
  return {
    page_only: false,
    has_more: false,
    playlist: {
      type: "static",
      schema_version: 1,
      id: "playlist-id",
      name: "Static",
      items,
    },
    items: items.map((value, index) => ({
      item: value,
      track: tracks[index],
      suggested_path: null,
    })),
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
