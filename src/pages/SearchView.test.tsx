import { render, screen, fireEvent } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { LibraryContext } from "../components/shell/LibraryContext";
import { PlayerProvider } from "../components/player/PlayerContext";

const searchLibrary = vi.hoisted(() => vi.fn());
vi.mock("../lib/tauri", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/tauri")>()),
  searchLibrary,
}));

import { SearchView } from "./SearchView";

describe("SearchView", () => {
  beforeEach(() => searchLibrary.mockReset());

  it("keeps the query while a dialog is open and returns home on a direct launch", async () => {
    searchLibrary.mockResolvedValue(emptyResults("NoMatch"));
    const { container } = renderSearch("NoMatch");
    const heading = await screen.findByText("No results for “NoMatch”");
    const overlay = document.createElement("div");
    overlay.role = "dialog";
    container.append(overlay);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(heading).toBeVisible();
    overlay.remove();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByText("Search your library")).not.toBeInTheDocument();
    expect(
      await screen.findByRole("navigation", { name: "Library" }),
    ).toBeVisible();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(await screen.findByText("Library home")).toBeVisible();
  });
  it("renders direct and relational results in entity sections", async () => {
    searchLibrary.mockResolvedValue({
      query: { kind: "text", value: "Sleep Token" },
      artists: [
        {
          artistKey: "artist-id",
          name: "Sleep Token",
          albumCount: 1,
          trackCount: 1,
        },
      ],
      albums: [
        {
          albumKey: "album-id",
          title: "Even in Arcadia",
          albumArtist: "Sleep Token",
          year: 2025,
          trackCount: 10,
          durationMs: 3600000,
          artworkKey: null,
          unknown: false,
        },
      ],
      tracks: [],
      folders: [],
      genres: [],
      playlists: [],
      views: [],
    });

    renderSearch("Sleep Token");

    expect(
      await screen.findByRole("heading", { name: "Artists" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Albums" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /^Sleep Token/ })).toHaveAttribute(
      "href",
      "/artists/artist-id",
    );
    expect(
      screen.getByRole("link", { name: /Even in Arcadia.*Sleep Token/ }),
    ).toBeInTheDocument();
    expect(screen.getByText("Even in Arcadia")).toBeInTheDocument();
  });

  it("renders a specific no-results state after grouped search completes", async () => {
    searchLibrary.mockResolvedValue(emptyResults("Unfindable"));
    renderSearch("Unfindable");
    expect(
      await screen.findByRole("heading", {
        name: "No results for “Unfindable”",
      }),
    ).toBeInTheDocument();
  });

  it("distinguishes a query parse error from a search transport failure", async () => {
    searchLibrary.mockImplementationOnce(async () => {
      await Promise.resolve();
      throw new Error("Unknown field: bogus");
    });
    renderSearch("bogus:value");
    expect(
      await screen.findByRole("heading", {
        name: "Search query is not valid",
      }),
    ).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("Unknown field: bogus");
  });
});

function renderSearch(query: string) {
  return render(
    <MemoryRouter initialEntries={[`/search?q=${encodeURIComponent(query)}`]}>
      <PlayerProvider connect={false}>
        <LibraryContext.Provider
          value={{
            library: {
              libraryId: "library-id",
              rootInstanceHash: "root-hash",
              rootPath: "C:/Music",
              trackCount: 1,
              status: "ready",
            },
            scan: null,
            libraryError: null,
            views: [],
            choosingLibrary: false,
            chooseLibrary: vi.fn(),
            refreshViews: vi.fn(),
            pinned: [],
          }}
        >
          <Routes>
            <Route path="home" element={<p>Library home</p>} />
            <Route path="search" element={<SearchView />} />
          </Routes>
        </LibraryContext.Provider>
      </PlayerProvider>
    </MemoryRouter>,
  );
}

function emptyResults(value: string) {
  return {
    query: { kind: "text" as const, value },
    artists: [],
    albums: [],
    tracks: [],
    folders: [],
    genres: [],
    playlists: [],
    views: [],
  };
}
