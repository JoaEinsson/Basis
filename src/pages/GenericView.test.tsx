import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import { PlayerProvider } from "../components/player/PlayerContext";
import type { AlbumDto, QueryItems, TrackDto } from "../lib/types";
import type { ViewEntryState } from "../stores/navigation";

const mocks = vi.hoisted(() => ({
  setFavorite: vi.fn(),
}));

vi.mock("../lib/tauri", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/tauri")>()),
  setFavorite: mocks.setFavorite,
}));

import {
  facetPredicate,
  NaturalItems,
  filteredQuery,
  savedFilters,
} from "./GenericView";

describe("Generic View representations", () => {
  it("removes saved filters without duplicating rules or stripping built-in constraints", () => {
    const favorite = {
      kind: "predicate",
      field: "favorite",
      op: "eq",
      value: true,
    } as const;
    const original = { id: "builtin:favorites", query: favorite };
    const artist = { kind: "text", value: "Björk" } as const;
    const custom = { id: "custom", query: filteredQuery(original, [artist]) };
    const chips = savedFilters(custom);
    expect(chips).toEqual([favorite, artist]);
    expect(filteredQuery(custom, chips)).toEqual(custom.query);
    expect(filteredQuery(custom, [artist])).toEqual(artist);
    expect(filteredQuery(custom, [])).toEqual({ kind: "and", items: [] });
    expect(filteredQuery(original, [])).toEqual(favorite);
  });
  it("applies density to the album grid and renders a distinct album table", () => {
    const { container, rerender } = renderNatural(
      { kind: "albums", items: [album()] },
      entry({ layout: "grid", density: "compact" }),
    );
    expect(container.querySelector(".album-grid")).toHaveAttribute(
      "data-density",
      "compact",
    );

    rerender(
      wrapper(
        { kind: "albums", items: [album()] },
        entry({ layout: "table", density: "spacious" }),
      ),
    );
    expect(screen.getByRole("table", { name: "Albums" })).toHaveAttribute(
      "data-density",
      "spacious",
    );
    expect(
      screen.getByRole("columnheader", { name: "Duration" }),
    ).toBeVisible();
  });

  it("activates folder and genre facets instead of rendering inert rows", () => {
    const onOpenFacet = vi.fn();
    const { rerender } = render(
      wrapper(
        {
          kind: "folders",
          items: [{ path: "Codecs", name: "Codecs", trackCount: 3 }],
        },
        entry({ layout: "list" }),
        onOpenFacet,
      ),
    );
    fireEvent.click(screen.getByRole("button", { name: /Codecs/i }));
    expect(onOpenFacet).toHaveBeenCalledWith("folder", "Codecs");

    rerender(
      wrapper(
        {
          kind: "genres",
          items: [{ name: "Metal", trackCount: 2 }],
        },
        entry({ layout: "list" }),
        onOpenFacet,
      ),
    );
    fireEvent.click(screen.getByRole("button", { name: /Metal/i }));
    expect(onOpenFacet).toHaveBeenCalledWith("genre", "Metal");
  });

  it("uses exact folder-prefix and genre predicates for drill-down", () => {
    expect(facetPredicate("folder", "Codecs")).toEqual({
      kind: "predicate",
      field: "path",
      op: "startsWith",
      value: "Codecs/",
    });
    expect(facetPredicate("genre", "Metal")).toEqual({
      kind: "predicate",
      field: "genre",
      op: "eq",
      value: "Metal",
    });
  });

  it("suppresses the browser menu and opens Basis actions for grid tracks without selecting on right-click", () => {
    const onSelectionChange = vi.fn();
    render(
      wrapper(
        { kind: "tracks", items: [track()] },
        entry({ layout: "grid" }),
        vi.fn(),
        onSelectionChange,
      ),
    );
    expect(
      fireEvent.contextMenu(screen.getByRole("option"), {
        clientX: 120,
        clientY: 80,
      }),
    ).toBe(false);
    expect(onSelectionChange).not.toHaveBeenCalled();
    expect(
      screen.getByRole("menuitem", { name: "Add to playlist" }),
    ).toBeVisible();
    expect(
      screen.getByRole("menuitem", { name: "Add to Favorites" }),
    ).toBeVisible();
  });

  it("exposes Remove from Favorites in selection actions for favorited tracks", async () => {
    mocks.setFavorite.mockReset();
    mocks.setFavorite.mockResolvedValue({ id: "event-1" });
    const onSelectionChange = vi.fn();
    render(
      wrapper(
        { kind: "tracks", items: [{ ...track(), favorite: true }] },
        entry({ layout: "grid", selectedIds: ["track-id"] }),
        vi.fn(),
        onSelectionChange,
      ),
    );

    fireEvent.click(
      screen.getByRole("button", { name: "More selection actions" }),
    );
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Remove from Favorites" }),
    );
    await waitFor(() =>
      expect(mocks.setFavorite).toHaveBeenCalledWith("track-id", false),
    );
    expect(onSelectionChange).toHaveBeenCalledWith([]);
  });
});

function renderNatural(items: QueryItems, state: ViewEntryState) {
  return render(wrapper(items, state));
}

function wrapper(
  items: QueryItems,
  state: ViewEntryState,
  onOpenFacet = vi.fn(),
  onSelectionChange = vi.fn(),
) {
  return (
    <MemoryRouter>
      <PlayerProvider connect={false}>
        <NaturalItems
          items={items}
          entry={state}
          onSelectionChange={onSelectionChange}
          onOpenFacet={onOpenFacet}
        />
      </PlayerProvider>
    </MemoryRouter>
  );
}

function entry(overrides: Partial<ViewEntryState> = {}): ViewEntryState {
  return {
    layout: "list",
    density: "comfortable",
    query: { kind: "and", items: [] },
    sort: [{ field: "title", direction: "asc" }],
    groupBy: [],
    visibleFields: ["title", "artist", "album", "duration"],
    coverSize: 192,
    selectedIds: [],
    ...overrides,
  };
}

function album(): AlbumDto {
  return {
    albumKey: "album-id",
    title: "Album",
    albumArtist: "Artist",
    year: 2026,
    trackCount: 2,
    durationMs: 120_000,
    artworkKey: null,
    unknown: false,
  };
}

function track(): TrackDto {
  return {
    id: "track-id",
    relPath: "Artist/Album/01.flac",
    title: "Song",
    artist: "Artist",
    artists: ["Artist"],
    albumArtist: "Artist",
    album: "Album",
    year: 2026,
    trackNo: 1,
    discNo: 1,
    genres: ["Metal"],
    composer: null,
    durationMs: 120_000,
    codec: "flac",
    container: "flac",
    sampleRate: 48_000,
    bitDepth: 24,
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
