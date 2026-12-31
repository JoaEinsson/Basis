import { PlayingWave } from "../components/player/PlayingWave";
import { message } from "../lib/i18n";
import { tr, viewTitle } from "../lib/i18n";
import { SelectionActions } from "../components/library/SelectionActions";
import { RecentFolders } from "../components/library/RecentFolders";
import {
  SlidersHorizontal,
  Grid2X2,
  List,
  MoreHorizontal,
  Plus,
  Save,
  TableProperties,
  X,
} from "lucide-react";
import {
  useEffect,
  useMemo,
  useState,
  useRef,
  type CSSProperties,
  type DragEvent,
  type MouseEvent,
  type ReactNode,
} from "react";
import {
  Link,
  useLocation,
  useNavigate,
  useParams,
  useSearchParams,
} from "react-router-dom";
import { useGridWindow } from "../components/library/useGridWindow";
import { ArtworkPlaceholder } from "../components/library/ArtworkPlaceholder";
import {
  displayTrackTitle,
  formatDuration,
} from "../components/library/format";
import { AlbumGrid } from "../components/library/AlbumGrid";
import { ArtistGrid } from "../components/library/ArtistGrid";
import { TrackActionMenu } from "../components/library/TrackActionMenu";
import { TrackList } from "../components/library/TrackList";
import { PlaylistPicker } from "../components/playlists/PlaylistPicker";
import {
  Button,
  Checkbox,
  Dialog,
  DialogActions,
  EmptyState,
  FilterChip,
  IconButton,
  LocalErrorState,
  Popover,
  RangeInput,
  SegmentedControl,
  SelectInput,
  Skeleton,
} from "../components/ui";
import {
  duplicateView,
  executeLibraryQuery,
  saveView,
  setFavorite,
} from "../lib/tauri";
import type {
  AlbumDto,
  ArtistDto,
  Expr,
  FolderDto,
  GenreDto,
  QueryField,
  QueryItems,
  QuerySort,
  TrackDto,
  ViewDefinition,
} from "../lib/types";
import { queryGroup } from "../lib/libraryCache";
import { useNavigationStore, type ViewEntryState } from "../stores/navigation";
import { useLibraryContext } from "../components/shell/LibraryContext";
import { customLabel, fieldKeys, columnText } from "../lib/customFields";
import { usePlayer } from "../components/player/PlayerContext";

import { RuleBuilder, describeRule } from "../components/library/RuleBuilder";
const VISIBLE_TRACK_FIELDS: QueryField[] = [
  "artist",
  "album",
  "year",
  "genre",
  "duration",
  "codec",
];

function fieldLabel(field: QueryField) {
  if (field === "addedAt") return tr("Date added");
  if (field === "lastRecent") return tr("Last listened");
  const label = field.replace(/[A-Z]/g, (c) => " " + c.toLowerCase());
  return tr(label.charAt(0).toUpperCase() + label.slice(1));
}

export function GenericView() {
  const { viewId = "" } = useParams();
  const decodedViewId = decodeURIComponent(viewId);
  const location = useLocation();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const { library, views, refreshViews, customFields } = useLibraryContext();
  const view = views.find((candidate) => candidate.id === decodedViewId);
  const extra = view?.entity === "track" ? fieldKeys(customFields) : [];
  const storedEntry = useNavigationStore(
    (state) => state.viewEntries[location.key],
  );
  const setViewEntry = useNavigationStore((state) => state.setViewEntry);
  const entry = useMemo(
    () => (view ? (storedEntry ?? entryFromView(view)) : null),
    [storedEntry, view],
  );
  const [items, setItems] = useState<QueryItems | null>(null);
  const generation = useRef(0);
  const libraryKey = library?.rootInstanceHash;
  const lastRequest = useRef<string | null>(null);
  const [page, setPage] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [filterOpen, setFilterOpen] = useState(false);
  const filters = entry?.filters ?? [];
  const [saveName, setSaveName] = useState<string | null>(null);
  const [projectionRevision, setProjectionRevision] = useState(0);
  const activeQuery = entry?.query;
  const activeSort = entry?.sort;
  const facetSelection = useMemo(
    () => facetSelectionFromSearch(view?.entity, searchParams),
    [searchParams, view?.entity],
  );
  const executionQuery = useMemo(
    () =>
      activeQuery && facetSelection
        ? combineExpressions(
            activeQuery,
            facetPredicate(facetSelection.kind, facetSelection.value),
          )
        : activeQuery,
    [activeQuery, facetSelection],
  );
  const executionEntity = facetSelection ? "track" : view?.entity;
  const executionSort = useMemo(
    () =>
      facetSelection
        ? ([{ field: "path", direction: "asc" }] satisfies QuerySort[])
        : activeSort,
    [activeSort, facetSelection],
  );

  useEffect(() => {
    if (view && !storedEntry) {
      setViewEntry(location.key, entryFromView(view));
    }
  }, [location.key, setViewEntry, storedEntry, view]);

  useEffect(() => {
    if (
      !view ||
      !executionEntity ||
      !executionQuery ||
      !executionSort ||
      libraryKey === undefined
    )
      return;
    let active = true;
    setLoading(true);
    setError(null);
    const request = {
      entity: executionEntity,
      query: executionQuery,
      sort: executionSort,
      pageSize: 100,
    };
    const key = JSON.stringify([location.key, libraryKey, request]);
    if (lastRequest.current !== key) {
      setPage(0);
      setItems(null);
      setHasMore(false);
    }
    lastRequest.current = key;
    const target =
      useNavigationStore.getState().viewEntries[location.key]?.lastPage ?? 0;
    async function refreshPages() {
      let combined: QueryItems | null = null;
      for (let index = 0; index <= target; index++) {
        const result = await executeLibraryQuery({ ...request, page: index });
        if (!active) return;
        combined = appendItems(combined, result.items);
        if (index === target || !result.hasMore) {
          setPage(index);
          setItems(combined);
          setHasMore(result.hasMore);
          break;
        }
      }
    }
    void refreshPages()
      .catch((cause: unknown) => {
        if (active)
          setError(
            cause instanceof Error
              ? cause.message
              : tr("The View could not be loaded."),
          );
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
      generation.current++;
    };
  }, [
    executionEntity,
    executionQuery,
    executionSort,
    libraryKey,
    location.key,
    projectionRevision,
    view,
  ]);

  useEffect(() => {
    const refresh = (event: Event) => {
      const kinds = (event as CustomEvent<{ kinds?: string[] }>).detail?.kinds;
      if (
        kinds?.includes("events") &&
        !kinds.includes("audio") &&
        executionEntity &&
        executionQuery &&
        executionSort &&
        queryGroup({
          entity: executionEntity,
          query: executionQuery,
          sort: executionSort,
        }) === "catalog"
      )
        return;
      setProjectionRevision((revision) => revision + 1);
    };
    window.addEventListener("basis:library-projection-changed", refresh);
    return () =>
      window.removeEventListener("basis:library-projection-changed", refresh);
  }, [executionEntity, executionQuery, executionSort]);

  if (library === null) {
    return <LibraryRequired />;
  }
  if (!view || !entry) {
    return (
      <section className="page quiet-state" role="alert">
        <h1>{tr("View unavailable")}</h1>
        <p>{tr("This View is missing or no longer available.")}</p>
      </section>
    );
  }

  const itemCount = items?.items.length ?? 0;

  function updateEntry(next: Partial<ViewEntryState>) {
    if (!entry) return;
    setViewEntry(location.key, {
      ...entry,
      ...(next.query || next.sort ? { lastPage: 0 } : {}),
      ...next,
    });
  }

  async function loadMore() {
    if (
      !entry ||
      !executionEntity ||
      !executionQuery ||
      !executionSort ||
      loading ||
      !hasMore
    )
      return;
    const request = generation.current;
    const nextPage = page + 1;
    setLoading(true);
    try {
      const result = await executeLibraryQuery({
        entity: executionEntity,
        query: executionQuery,
        sort: executionSort,
        page: nextPage,
        pageSize: 100,
      });
      if (request !== generation.current) return;
      setItems((current) => appendItems(current, result.items));
      setPage(nextPage);
      const currentEntry =
        useNavigationStore.getState().viewEntries[location.key];
      if (currentEntry)
        setViewEntry(location.key, { ...currentEntry, lastPage: nextPage });
      setHasMore(result.hasMore);
    } catch (cause) {
      if (request !== generation.current) return;
      setError(
        cause instanceof Error
          ? cause.message
          : tr("More results could not be loaded."),
      );
    } finally {
      if (request === generation.current) setLoading(false);
    }
  }

  function applyFilters(next: Expr[]) {
    if (!view) return;
    updateEntry({
      query: filteredQuery(view, next),
      selectedIds: [],
      filters: next,
    });
    setFilterOpen(false);
  }

  async function persistCurrentView(name: string) {
    if (!view || !entry) return;
    try {
      const target = view.id.startsWith("builtin:")
        ? await duplicateView(view.id, name)
        : { ...view, name };
      await saveView({
        ...target,
        name,
        query: entry.query,
        group_by: entry.groupBy,
        sort: entry.sort,
        layout: {
          ...target.layout,
          kind: entry.layout,
          density: entry.density,
          cover_size: entry.coverSize,
          visible_fields: entry.visibleFields,
        },
      });
      await refreshViews();
      setSaveName(null);
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tr("The View could not be saved."),
      );
    }
  }

  function openFacet(kind: FacetKind, value: string) {
    const next = new URLSearchParams();
    next.set(kind, value);
    navigate({ pathname: location.pathname, search: next.toString() });
  }

  if (facetSelection) {
    const tracks = items?.kind === "tracks" ? items.items : [];
    return (
      <section
        className="page library-view facet-detail"
        aria-labelledby="facet-title"
        onContextMenu={suppressNativeContextMenu}
      >
        <FacetBreadcrumb
          selection={facetSelection}
          onRoot={() => navigate({ pathname: location.pathname })}
          onOpen={(value) => openFacet(facetSelection.kind, value)}
        />
        <div className="page-heading">
          <div>
            <h1 id="facet-title">
              {(facetSelection.kind === "folder"
                ? facetSelection.value.split("/").at(-1)
                : facetSelection.value) || tr("Library root")}
            </h1>
            <p className="entity-subtitle">
              {tracks.length}
              {hasMore ? "+" : ""} {tr("tracks")}
            </p>
          </div>
        </div>
        {error && tracks.length > 0 && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        {error && tracks.length === 0 && (
          <LocalErrorState
            title={tr("Tracks could not be loaded")}
            onRetry={() => setProjectionRevision((revision) => revision + 1)}
          >
            <p>{error}</p>
          </LocalErrorState>
        )}
        {loading && tracks.length === 0 && (
          <ViewLoadingState label={tr("Loading tracks")} />
        )}
        {tracks.length > 0 && (
          <PlayableTracks
            tracks={tracks}
            entry={{
              ...entry,
              layout: "table",
              groupBy: [],
            }}
            onSelectionChange={(selectedIds) => updateEntry({ selectedIds })}
          />
        )}
        {!loading && tracks.length === 0 && !error && (
          <EmptyState title={tr("No tracks")}>
            <p>
              {tr("This")} {facetSelection.kind} {tr("has no indexed tracks.")}
            </p>
          </EmptyState>
        )}
        {hasMore && (
          <button
            className="load-more"
            type="button"
            disabled={loading}
            onClick={() => void loadMore()}
          >
            {loading ? tr("Loading…") : tr("Load more")}
          </button>
        )}
      </section>
    );
  }

  const saveLabel = view.id.startsWith("builtin:")
    ? tr("Save as View")
    : tr("Save changes");
  return (
    <section
      className="page library-view"
      aria-labelledby="view-title"
      onContextMenu={suppressNativeContextMenu}
    >
      <div className="page-heading">
        <div>
          <h1 id="view-title">{viewTitle(view)}</h1>
        </div>
      </div>

      <div
        className="view-toolbar"
        aria-label={message("{0} controls", viewTitle(view))}
      >
        <span>
          {itemCount}
          {hasMore ? "+" : ""}{" "}
          {itemCount === 1 && !hasMore ? tr("result") : tr("results")}
        </span>
        {filters.map((rule, index) => (
          <FilterChip
            key={index}
            className="filter-chip"
            active
            onClick={() => applyFilters(filters.filter((_, i) => i !== index))}
          >
            <span title={describeRule(rule, customFields)}>
              {describeRule(rule, customFields)}
            </span>
            <X aria-hidden="true" size={14} />
          </FilterChip>
        ))}
        <Popover
          ariaLabel={tr("Add filter")}
          open={filterOpen}
          onOpenChange={setFilterOpen}
          className="filter-builder"
          trigger={
            <Button>
              <Plus aria-hidden="true" size={15} /> {tr("Add filter")}
            </Button>
          }
        >
          <RuleBuilder
            action={tr("Apply")}
            onAdd={(rule) => applyFilters([...filters, rule])}
          />
        </Popover>
        <SegmentedControl
          ariaLabel={tr("Representation")}
          className="segmented-control"
          value={entry.layout}
          onChange={(layout) => updateEntry({ layout })}
          options={[
            {
              label: tr("Grid"),
              value: "grid",
              content: <Grid2X2 aria-hidden="true" size={16} />,
            },
            {
              label: tr("List"),
              value: "list",
              content: <List aria-hidden="true" size={16} />,
            },
            {
              label: tr("Table"),
              value: "table",
              content: <TableProperties aria-hidden="true" size={16} />,
            },
          ]}
        />
        <Popover
          className="view-options"
          ariaLabel={tr("View options")}
          trigger={
            <IconButton
              aria-label={tr("View options")}
              title={tr("View options")}
            >
              <SlidersHorizontal size={17} />
            </IconButton>
          }
        >
          <label className="compact-control">
            {tr("Sort")}
            <SelectInput
              value={entry.sort[0]?.field ?? "title"}
              onChange={(event) =>
                updateEntry({
                  sort: [sortFor(event.target.value as QueryField, entry.sort)],
                })
              }
            >
              {[...sortFieldsFor(view.entity), ...extra].map((field) => (
                <option key={field} value={field}>
                  {customLabel(field, customFields) ?? fieldLabel(field)}
                </option>
              ))}
            </SelectInput>
          </label>
          <label className="compact-control">
            {tr("Group")}
            <SelectInput
              value={entry.groupBy[0] ?? ""}
              onChange={(event) =>
                updateEntry({
                  groupBy: event.target.value
                    ? [event.target.value as QueryField]
                    : [],
                })
              }
            >
              <option value="">{tr("None")}</option>
              {[...sortFieldsFor(view.entity), ...extra].map((field) => (
                <option key={field} value={field}>
                  {customLabel(field, customFields) ?? fieldLabel(field)}
                </option>
              ))}
            </SelectInput>
          </label>
          <label className="compact-control">
            {tr("Density")}
            <SelectInput
              value={entry.density}
              onChange={(event) =>
                updateEntry({
                  density: event.target.value as ViewEntryState["density"],
                })
              }
            >
              <option value="compact">{tr("Compact")}</option>
              <option value="comfortable">{tr("Comfortable")}</option>
              <option value="spacious">{tr("Spacious")}</option>
            </SelectInput>
          </label>
          {entry.layout === "grid" &&
            (view.entity === "album" || view.entity === "track") && (
              <label className="cover-size-control">
                {tr("Cover size")}
                <RangeInput
                  min="128"
                  max="280"
                  value={entry.coverSize ?? 192}
                  onChange={(event) =>
                    updateEntry({ coverSize: Number(event.target.value) })
                  }
                />
              </label>
            )}
          {view.entity === "track" && entry.layout === "table" && (
            <span
              role="group"
              aria-label={tr("Track columns")}
              className="column-picker"
            >
              {[...VISIBLE_TRACK_FIELDS, ...extra].map((field) => (
                <Checkbox
                  key={field}
                  checked={entry.visibleFields.includes(field)}
                  onChange={() =>
                    updateEntry({
                      visibleFields: toggleField(entry.visibleFields, field),
                    })
                  }
                >
                  {customLabel(field, customFields) ?? fieldLabel(field)}
                </Checkbox>
              ))}
            </span>
          )}
        </Popover>
        <IconButton
          aria-label={saveLabel}
          title={saveLabel}
          onClick={() => setSaveName(viewTitle(view))}
        >
          <Save size={17} />
        </IconButton>
      </div>

      {error && itemCount > 0 && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {error && itemCount === 0 && (
        <LocalErrorState
          title={message("{0} could not be loaded", viewTitle(view))}
          onRetry={() => setProjectionRevision((revision) => revision + 1)}
        >
          <p>{error}</p>
        </LocalErrorState>
      )}
      {items && (
        <ViewItems
          items={items}
          entry={entry}
          onSelectionChange={(selectedIds) => updateEntry({ selectedIds })}
          onOpenFacet={openFacet}
        />
      )}
      {!loading &&
        items &&
        itemCount === 0 &&
        (view.id === "builtin:favorites" && filters.length === 0 ? (
          <EmptyState
            title={tr("No favorites yet")}
            action={
              <Link to="/views/builtin%3Atracks">{tr("Browse tracks")}</Link>
            }
          />
        ) : (
          <EmptyState title={tr("No results")} />
        ))}
      {loading && itemCount === 0 && !error && (
        <ViewLoadingState
          label={message("Loading {0}", viewTitle(view).toLocaleLowerCase())}
        />
      )}
      {hasMore && (
        <button
          className="load-more"
          type="button"
          disabled={loading}
          onClick={() => void loadMore()}
        >
          {loading ? tr("Loading…") : tr("Load more")}
        </button>
      )}

      {saveName !== null && (
        <Dialog
          className="small-dialog"
          ariaLabel={
            view.id.startsWith("builtin:")
              ? tr("Save a custom View")
              : tr("Save View")
          }
          onClose={() => setSaveName(null)}
        >
          <form
            className="ui-dialog-form"
            onSubmit={(event) => {
              event.preventDefault();
              void persistCurrentView(saveName);
            }}
          >
            <h2>
              {view.id.startsWith("builtin:")
                ? tr("Save a custom View")
                : tr("Save View")}
            </h2>
            <label>
              {tr("Name")}
              <input
                autoFocus
                value={saveName}
                onChange={(event) => setSaveName(event.target.value)}
              />
            </label>
            <DialogActions>
              <button type="button" onClick={() => setSaveName(null)}>
                {tr("Cancel")}
              </button>
              <Button
                type="submit"
                variant="primary"
                disabled={!saveName.trim()}
              >
                {tr("Save")}
              </Button>
            </DialogActions>
          </form>
        </Dialog>
      )}
    </section>
  );
}

function ViewItems({
  items,
  entry,
  onSelectionChange,
  onOpenFacet,
}: {
  items: QueryItems;
  entry: ViewEntryState;
  onSelectionChange: (ids: string[]) => void;
  onOpenFacet: (kind: FacetKind, value: string) => void;
}) {
  if (entry.groupBy.length > 0) {
    return (
      <GroupedItems
        items={items}
        entry={entry}
        fields={entry.groupBy}
        onSelectionChange={onSelectionChange}
        onOpenFacet={onOpenFacet}
      />
    );
  }
  return (
    <NaturalItems
      items={items}
      entry={entry}
      onSelectionChange={onSelectionChange}
      onOpenFacet={onOpenFacet}
    />
  );
}

export function NaturalItems({
  items,
  entry,
  onSelectionChange,
  onOpenFacet,
}: {
  items: QueryItems;
  entry: ViewEntryState;
  onSelectionChange: (ids: string[]) => void;
  onOpenFacet: (kind: FacetKind, value: string) => void;
}) {
  switch (items.kind) {
    case "albums": {
      if (entry.layout === "grid") {
        return (
          <AlbumGrid
            albums={items.items}
            coverSize={entry.coverSize}
            density={entry.density}
          />
        );
      }
      if (entry.layout === "table") {
        return <AlbumTable albums={items.items} density={entry.density} />;
      }
      return (
        <div className="entity-list" data-density={entry.density}>
          {items.items.map((album) => (
            <Link
              className="list-entity"
              to={`/albums/${album.albumKey}`}
              key={album.albumKey}
            >
              <span>
                <span className="entity-title">{album.title}</span>
                <span className="entity-subtitle">{album.albumArtist}</span>
              </span>
              <span className="entity-subtitle">
                {album.year ?? tr("Unknown year")} · {album.trackCount}{" "}
                {tr("tracks")}
              </span>
            </Link>
          ))}
        </div>
      );
    }
    case "artists": {
      if (entry.layout === "grid") {
        return <ArtistGrid artists={items.items} density={entry.density} />;
      }
      if (entry.layout === "table") {
        return <ArtistTable artists={items.items} density={entry.density} />;
      }
      return (
        <div className="entity-list" data-density={entry.density}>
          {items.items.map((artist) => (
            <Link
              className="list-entity"
              to={`/artists/${artist.artistKey}`}
              key={artist.artistKey}
            >
              <span className="entity-title">{artist.name}</span>
              <span className="entity-subtitle">
                {artist.albumCount} {tr("albums ·")} {artist.trackCount}{" "}
                {tr("tracks")}
              </span>
            </Link>
          ))}
        </div>
      );
    }
    case "tracks":
      return (
        <PlayableTracks
          tracks={items.items}
          entry={entry}
          onSelectionChange={onSelectionChange}
        />
      );
    case "folders": {
      if (entry.layout === "table") {
        return (
          <FolderTable
            folders={items.items}
            density={entry.density}
            onOpen={(path) => onOpenFacet("folder", path)}
          />
        );
      }
      return entry.layout === "grid" ? (
        <div className="facet-list" data-density={entry.density}>
          {items.items.map((folder) => (
            <button
              type="button"
              className="facet-entity"
              key={folder.path}
              onClick={() => onOpenFacet("folder", folder.path)}
            >
              {folder.name}
              <small>
                {folder.trackCount} {tr("tracks")}
              </small>
            </button>
          ))}
        </div>
      ) : (
        <div className="entity-list" data-density={entry.density}>
          {items.items.map((folder) => (
            <button
              type="button"
              className="list-entity"
              key={folder.path}
              onClick={() => onOpenFacet("folder", folder.path)}
            >
              <span className="entity-title">{folder.name}</span>
              <span className="entity-subtitle">
                {folder.path} · {folder.trackCount} {tr("tracks")}
              </span>
            </button>
          ))}
        </div>
      );
    }
    case "genres": {
      if (entry.layout === "table") {
        return (
          <GenreTable
            genres={items.items}
            density={entry.density}
            onOpen={(name) => onOpenFacet("genre", name)}
          />
        );
      }
      return entry.layout === "grid" ? (
        <div className="facet-list" data-density={entry.density}>
          {items.items.map((genre) => (
            <button
              type="button"
              className="facet-entity"
              key={genre.name}
              onClick={() => onOpenFacet("genre", genre.name)}
            >
              {genre.name}
              <small>
                {genre.trackCount} {tr("tracks")}
              </small>
            </button>
          ))}
        </div>
      ) : (
        <div className="entity-list" data-density={entry.density}>
          {items.items.map((genre) => (
            <button
              type="button"
              className="list-entity"
              key={genre.name}
              onClick={() => onOpenFacet("genre", genre.name)}
            >
              <span className="entity-title">{genre.name}</span>
              <span className="entity-subtitle">
                {genre.trackCount} {tr("tracks")}
              </span>
            </button>
          ))}
        </div>
      );
    }
  }
}

function AlbumTable({
  albums,
  density,
}: {
  albums: AlbumDto[];
  density: ViewEntryState["density"];
}) {
  return (
    <EntityTable
      density={density}
      label={tr("Albums")}
      headings={[
        tr("Album"),
        tr("Artist"),
        tr("Year"),
        tr("Tracks"),
        tr("Duration"),
      ]}
    >
      {albums.map((album) => (
        <tr key={album.albumKey}>
          <td>
            <Link
              className="table-entity-action"
              to={`/albums/${album.albumKey}`}
            >
              {album.title}
            </Link>
          </td>
          <td>{album.albumArtist}</td>
          <td>{album.year ?? "—"}</td>
          <td>{album.trackCount}</td>
          <td>{formatDuration(album.durationMs)}</td>
        </tr>
      ))}
    </EntityTable>
  );
}

function ArtistTable({
  artists,
  density,
}: {
  artists: ArtistDto[];
  density: ViewEntryState["density"];
}) {
  return (
    <EntityTable
      density={density}
      label={tr("Artists")}
      headings={[tr("Artist"), tr("Albums"), tr("Tracks")]}
    >
      {artists.map((artist) => (
        <tr key={artist.artistKey}>
          <td>
            <Link
              className="table-entity-action"
              to={`/artists/${artist.artistKey}`}
            >
              {artist.name}
            </Link>
          </td>
          <td>{artist.albumCount}</td>
          <td>{artist.trackCount}</td>
        </tr>
      ))}
    </EntityTable>
  );
}

function FolderTable({
  folders,
  density,
  onOpen,
}: {
  folders: FolderDto[];
  density: ViewEntryState["density"];
  onOpen: (path: string) => void;
}) {
  return (
    <EntityTable
      density={density}
      label={tr("Folders")}
      headings={[tr("Folder"), tr("Path"), tr("Tracks")]}
    >
      {folders.map((folder) => (
        <tr key={folder.path}>
          <td>
            <button
              className="table-entity-action"
              type="button"
              onClick={() => onOpen(folder.path)}
            >
              {folder.name}
            </button>
          </td>
          <td>{folder.path}</td>
          <td>{folder.trackCount}</td>
        </tr>
      ))}
    </EntityTable>
  );
}

function GenreTable({
  genres,
  density,
  onOpen,
}: {
  genres: GenreDto[];
  density: ViewEntryState["density"];
  onOpen: (name: string) => void;
}) {
  return (
    <EntityTable
      density={density}
      label={tr("Genres")}
      headings={[tr("Genre"), tr("Tracks")]}
    >
      {genres.map((genre) => (
        <tr key={genre.name}>
          <td>
            <button
              className="table-entity-action"
              type="button"
              onClick={() => onOpen(genre.name)}
            >
              {genre.name}
            </button>
          </td>
          <td>{genre.trackCount}</td>
        </tr>
      ))}
    </EntityTable>
  );
}

function EntityTable({
  density,
  label,
  headings,
  children,
}: {
  density: ViewEntryState["density"];
  label: string;
  headings: string[];
  children: ReactNode;
}) {
  return (
    <div className="entity-table-viewport">
      <table className="entity-table" data-density={density} aria-label={label}>
        <thead>
          <tr>
            {headings.map((heading) => (
              <th key={heading} scope="col">
                {heading}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>{children}</tbody>
      </table>
    </div>
  );
}

function PlayableTracks({
  tracks,
  entry,
  onSelectionChange,
}: {
  tracks: TrackDto[];
  entry: ViewEntryState;
  onSelectionChange: (ids: string[]) => void;
}) {
  const navigate = useNavigate();
  const player = usePlayer();
  const [playlistTracks, setPlaylistTracks] = useState<TrackDto[] | null>(null);
  const selectionAnchorRef = useRef<number | null>(null);
  const prevSelectedCountRef = useRef(entry.selectedIds.length);
  if (prevSelectedCountRef.current > 0 && entry.selectedIds.length === 0) {
    selectionAnchorRef.current = null;
  }
  prevSelectedCountRef.current = entry.selectedIds.length;
  const [contextMenu, setContextMenu] = useState<{
    trackId: string;
    x: number;
    y: number;
  } | null>(null);
  const grid = useGridWindow(
    entry.layout === "grid" ? tracks.length : 0,
    entry.density + entry.coverSize,
  );
  const selectionIds = new Set(entry.selectedIds);
  const selectedTracks = selectionIds.size
    ? tracks.filter((t) => selectionIds.has(t.id))
    : [];

  async function playNow(startTrackId: string) {
    const started = await player.playCollection(
      tracks.map((track) => track.id),
      startTrackId,
    );
    if (started) navigate("/now-playing");
  }

  function selectTrack(
    index: number,
    trackId: string,
    event: MouseEvent<HTMLButtonElement>,
  ) {
    if (event.shiftKey) {
      const anchor = selectionAnchorRef.current ?? index;
      if (selectionAnchorRef.current === null) {
        selectionAnchorRef.current = index;
      }
      const first = Math.min(anchor, index);
      const last = Math.max(anchor, index);
      const next =
        event.ctrlKey || event.metaKey
          ? new Set(entry.selectedIds)
          : new Set<string>();
      for (let cursor = first; cursor <= last; cursor += 1) {
        next.add(tracks[cursor].id);
      }
      onSelectionChange([...next]);
      return;
    }
    selectionAnchorRef.current = index;
    const selected = entry.selectedIds.includes(trackId);
    if (event.ctrlKey || event.metaKey) {
      onSelectionChange(
        selected
          ? entry.selectedIds.filter((id) => id !== trackId)
          : [...entry.selectedIds, trackId],
      );
      return;
    }
    onSelectionChange(
      selected && entry.selectedIds.length === 1 ? [] : [trackId],
    );
  }

  async function toggleFavoriteTracks(targets: TrackDto[], value: boolean) {
    const updatedIds: string[] = [];
    for (const track of targets) {
      if (track.favorite === value) continue;
      await setFavorite(track.id, value);
      updatedIds.push(track.id);
    }
    if (!value && updatedIds.length > 0) {
      const removed = new Set(updatedIds);
      const remaining = entry.selectedIds.filter((id) => !removed.has(id));
      if (remaining.length !== entry.selectedIds.length) {
        onSelectionChange(remaining);
      }
    }
  }

  function renderSelectionActions() {
    return (
      <SelectionActions
        tracks={selectedTracks}
        clear={() => onSelectionChange([])}
        addToPlaylist={setPlaylistTracks}
        favorite={toggleFavoriteTracks}
      />
    );
  }

  if (entry.layout === "grid") {
    return (
      <>
        {renderSelectionActions()}
        <div
          ref={grid.ref}
          className="track-grid"
          data-density={entry.density}
          style={
            entry.coverSize
              ? ({
                  "--mv-view-cover-size": `${entry.coverSize}px`,
                } as CSSProperties)
              : undefined
          }
        >
          {grid.top > 0 && (
            <div
              data-grid-spacer
              aria-hidden="true"
              style={{ gridColumn: "1 / -1", height: grid.top }}
            />
          )}
          {tracks.slice(grid.start, grid.end).map((track, localIndex) => {
            const index = localIndex + grid.start;
            const selected = entry.selectedIds.includes(track.id);
            const playing =
              player.snapshot?.currentTrack?.track.id === track.id;
            return (
              <div
                className="track-tile"
                data-selected={selected || undefined}
                data-playing={playing || undefined}
                key={track.id}
                role="option"
                aria-selected={selected}
                aria-current={playing ? "true" : undefined}
                onContextMenu={(event) => {
                  event.preventDefault();
                  setContextMenu({
                    trackId: track.id,
                    x: event.clientX,
                    y: event.clientY,
                  });
                }}
              >
                <button
                  className="track-tile-main"
                  type="button"
                  draggable
                  onDragStart={(event) => setTrackDragData(event, track)}
                  onClick={(event) => {
                    if (event.ctrlKey || event.metaKey || event.shiftKey) {
                      selectTrack(index, track.id, event);
                    } else {
                      void playNow(track.id);
                    }
                  }}
                >
                  <ArtworkPlaceholder
                    title={displayTrackTitle(track.title, track.relPath)}
                    artworkKey={track.artworkKey}
                    seed={track.relPath}
                  />
                  <span className="entity-title">
                    {playing && (
                      <PlayingWave
                        active={player.snapshot?.status === "playing"}
                      />
                    )}
                    {displayTrackTitle(track.title, track.relPath)}
                  </span>
                  <span className="entity-subtitle">
                    {track.artist ?? tr("Unknown artist")}
                  </span>
                </button>
                <button
                  className="track-tile-actions"
                  type="button"
                  aria-label={message(
                    "Actions for {0}",
                    displayTrackTitle(track.title, track.relPath),
                  )}
                  onClick={(event) => {
                    const bounds = event.currentTarget.getBoundingClientRect();
                    setContextMenu({
                      trackId: track.id,
                      x: Math.max(bounds.left, bounds.right - 192),
                      y: bounds.bottom,
                    });
                  }}
                >
                  <MoreHorizontal aria-hidden="true" size={17} />
                </button>
              </div>
            );
          })}
          {grid.bottom > 0 && (
            <div
              data-grid-spacer
              aria-hidden="true"
              style={{ gridColumn: "1 / -1", height: grid.bottom }}
            />
          )}
        </div>
        {contextMenu &&
          tracks.find((track) => track.id === contextMenu.trackId) && (
            <TrackActionMenu
              track={tracks.find((track) => track.id === contextMenu.trackId)!}
              position={contextMenu}
              onClose={() => setContextMenu(null)}
              onPlayTrack={(track) => void playNow(track.id)}
              onPlayNext={(track) =>
                void player.playCollection([track.id], track.id, "next")
              }
              onAddToQueue={(track) =>
                void player.playCollection([track.id], track.id, "append")
              }
              onAddToPlaylist={(track) => setPlaylistTracks([track])}
              onFavorite={(track, value) =>
                void toggleFavoriteTracks([track], value)
              }
              onSelectOnly={(track) => {
                const selectedIndex = tracks.findIndex(
                  (candidate) => candidate.id === track.id,
                );
                selectionAnchorRef.current =
                  selectedIndex >= 0 ? selectedIndex : null;
                onSelectionChange([track.id]);
              }}
              onClearSelection={
                entry.selectedIds.length > 0
                  ? () => {
                      selectionAnchorRef.current = null;
                      onSelectionChange([]);
                    }
                  : undefined
              }
            />
          )}
        {playlistTracks && (
          <PlaylistPicker
            tracks={playlistTracks}
            onClose={() => setPlaylistTracks(null)}
          />
        )}
      </>
    );
  }

  return (
    <>
      {renderSelectionActions()}
      <TrackList
        tracks={tracks}
        playingTrackId={player.snapshot?.currentTrack?.track.id}
        playing={player.snapshot?.status === "playing"}
        density={entry.density}
        layout={entry.layout}
        visibleFields={
          entry.layout === "list"
            ? entry.visibleFields.filter((field) =>
                [
                  "title",
                  "artist",
                  "lastPlayed",
                  "lastRecent",
                  "playCount",
                ].includes(field),
              )
            : entry.visibleFields
        }
        selectedIds={entry.selectedIds}
        onSelectionChange={onSelectionChange}
        onPlayTrack={(track) => void playNow(track.id)}
        onPlayNext={(track) =>
          void player.playCollection([track.id], track.id, "next")
        }
        onAddToQueue={(track) =>
          void player.playCollection([track.id], track.id, "append")
        }
        onAddToPlaylist={(track) => setPlaylistTracks([track])}
        onFavorite={(track, value) => void toggleFavoriteTracks([track], value)}
      />
      {playlistTracks && (
        <PlaylistPicker
          tracks={playlistTracks}
          onClose={() => setPlaylistTracks(null)}
        />
      )}
    </>
  );
}

function GroupedItems({
  items,
  entry,
  fields,
  onSelectionChange,
  onOpenFacet,
}: {
  items: QueryItems;
  entry: ViewEntryState;
  fields: QueryField[];
  onSelectionChange: (ids: string[]) => void;
  onOpenFacet: (kind: FacetKind, value: string) => void;
}) {
  switch (items.kind) {
    case "albums":
      return (
        <GroupedEntities
          items={items.items}
          fields={fields}
          keyFor={(album, field) => albumGroupKey(album, field)}
          render={(albums) => (
            <NaturalItems
              items={{ kind: "albums", items: albums }}
              entry={entry}
              onSelectionChange={onSelectionChange}
              onOpenFacet={onOpenFacet}
            />
          )}
        />
      );
    case "artists":
      return (
        <GroupedEntities
          items={items.items}
          fields={fields}
          keyFor={(artist, field) =>
            field === "artist"
              ? artist.name.slice(0, 1).toLocaleUpperCase() || tr("Other")
              : tr("Other")
          }
          render={(artists) => (
            <NaturalItems
              items={{ kind: "artists", items: artists }}
              entry={entry}
              onSelectionChange={onSelectionChange}
              onOpenFacet={onOpenFacet}
            />
          )}
        />
      );
    case "tracks":
      return (
        <GroupedEntities
          items={items.items}
          fields={fields}
          keyFor={(track, field) => trackGroupKey(track, field)}
          render={(tracks) => (
            <NaturalItems
              items={{ kind: "tracks", items: tracks }}
              entry={entry}
              onSelectionChange={onSelectionChange}
              onOpenFacet={onOpenFacet}
            />
          )}
        />
      );
    case "folders":
      return (
        <GroupedEntities
          items={items.items}
          fields={fields}
          keyFor={(folder, field) =>
            field === "path"
              ? folder.path.split("/")[0] || tr("Root")
              : tr("Other")
          }
          render={(folders) => (
            <NaturalItems
              items={{ kind: "folders", items: folders }}
              entry={entry}
              onSelectionChange={onSelectionChange}
              onOpenFacet={onOpenFacet}
            />
          )}
        />
      );
    case "genres":
      return (
        <GroupedEntities
          items={items.items}
          fields={fields}
          keyFor={(genre, field) =>
            field === "genre"
              ? genre.name.slice(0, 1).toLocaleUpperCase() || tr("Other")
              : tr("Other")
          }
          render={(genres) => (
            <NaturalItems
              items={{ kind: "genres", items: genres }}
              entry={entry}
              onSelectionChange={onSelectionChange}
              onOpenFacet={onOpenFacet}
            />
          )}
        />
      );
  }
}

function GroupedEntities<T>({
  items,
  fields,
  keyFor,
  render,
}: {
  items: T[];
  fields: QueryField[];
  keyFor: (item: T, field: QueryField) => string;
  render: (items: T[]) => ReactNode;
}) {
  const [field, ...remaining] = fields;
  if (!field) return render(items);
  const groups = new Map<string, T[]>();
  for (const item of items) {
    const key = keyFor(item, field) || tr("Other");
    groups.set(key, [...(groups.get(key) ?? []), item]);
  }
  return (
    <div className="view-groups">
      {[...groups.entries()].map(([key, groupedItems]) => (
        <section className="view-group" key={`${field}:${key}`}>
          <h2>{key}</h2>
          <GroupedEntities
            items={groupedItems}
            fields={remaining}
            keyFor={keyFor}
            render={render}
          />
        </section>
      ))}
    </div>
  );
}

function LibraryRequired() {
  const { chooseLibrary, choosingLibrary, recentLibraries } =
    useLibraryContext();
  return (
    <section className="page quiet-state">
      <h1>{tr("Library")}</h1>
      <h2>
        {recentLibraries?.length
          ? tr("Music folder unavailable")
          : tr("No music folder added.")}
      </h2>
      <RecentFolders />
      <button
        type="button"
        onClick={() => void chooseLibrary()}
        disabled={choosingLibrary}
      >
        {choosingLibrary ? tr("Opening…") : tr("Add folder")}
      </button>
    </section>
  );
}

function FacetBreadcrumb({
  selection,
  onRoot,
  onOpen,
}: {
  selection: FacetSelection;
  onRoot: () => void;
  onOpen: (value: string) => void;
}) {
  const segments =
    selection.kind === "folder"
      ? selection.value.split("/").filter(Boolean)
      : [selection.value];
  return (
    <nav
      className="facet-breadcrumb"
      aria-label={message("{0} path", selection.kind)}
    >
      <button type="button" onClick={onRoot}>
        {selection.kind === "folder" ? tr("Folders") : tr("Genres")}
      </button>
      {segments.map((segment, index) => {
        const value = segments.slice(0, index + 1).join("/");
        const current = index === segments.length - 1;
        return (
          <span key={value || segment}>
            <span aria-hidden="true">/</span>
            <button
              type="button"
              aria-current={current ? "page" : undefined}
              disabled={current}
              onClick={() => onOpen(value)}
            >
              {segment || tr("Library root")}
            </button>
          </span>
        );
      })}
    </nav>
  );
}

function ViewLoadingState({ label }: { label: string }) {
  return (
    <div className="view-loading-state" aria-label={label}>
      <Skeleton label={label} />
      <Skeleton label={label} />
      <Skeleton label={label} />
    </div>
  );
}

export function savedFilters(
  view: Pick<ViewDefinition, "id" | "query">,
): Expr[] {
  if (view.id.startsWith("builtin:")) return [];
  const query = view.query;
  return query.kind === "and"
    ? query.items.filter((rule) => rule.kind !== "and" || rule.items.length > 0)
    : [query];
}
export function filteredQuery(
  view: Pick<ViewDefinition, "id" | "query">,
  filters: Expr[],
): Expr {
  const base = view.id.startsWith("builtin:") ? [view.query] : [];
  const items = [...base, ...filters];
  return items.length === 1 ? items[0] : { kind: "and", items };
}

function entryFromView(view: ViewDefinition): ViewEntryState {
  return {
    layout: view.layout.kind,
    density: view.layout.density,
    query: view.query,
    filters: savedFilters(view),
    sort: view.sort,
    groupBy: view.group_by,
    visibleFields: view.layout.visible_fields,
    coverSize: view.layout.cover_size,
    selectedIds: [],
  };
}

function combineExpressions(base: Expr, filter: Expr): Expr {
  if (base.kind === "and" && base.items.length === 0) return filter;
  return { kind: "and", items: [base, filter] };
}

function appendItems(current: QueryItems | null, next: QueryItems): QueryItems {
  if (current === null || current.kind !== next.kind) return next;
  switch (current.kind) {
    case "tracks":
      return {
        kind: "tracks",
        items: [
          ...current.items,
          ...(next.kind === "tracks" ? next.items : []),
        ],
      };
    case "albums":
      return {
        kind: "albums",
        items: [
          ...current.items,
          ...(next.kind === "albums" ? next.items : []),
        ],
      };
    case "artists":
      return {
        kind: "artists",
        items: [
          ...current.items,
          ...(next.kind === "artists" ? next.items : []),
        ],
      };
    case "folders":
      return {
        kind: "folders",
        items: [
          ...current.items,
          ...(next.kind === "folders" ? next.items : []),
        ],
      };
    case "genres":
      return {
        kind: "genres",
        items: [
          ...current.items,
          ...(next.kind === "genres" ? next.items : []),
        ],
      };
  }
}

function sortFieldsFor(entity: ViewDefinition["entity"]): QueryField[] {
  switch (entity) {
    case "album":
      return ["album", "albumArtist", "year"];
    case "artist":
      return ["artist"];
    case "folder":
      return ["path"];
    case "genre":
      return ["genre"];
    case "track":
      return [
        "title",
        "artist",
        "album",
        "year",
        "duration",
        "addedAt",
        "lastPlayed",
        "lastRecent",
        "playCount",
      ];
  }
}

function sortFor(field: QueryField, current: QuerySort[]): QuerySort {
  return {
    field,
    direction: current[0]?.field === field ? current[0].direction : "asc",
  };
}

function toggleField(fields: QueryField[], field: QueryField) {
  return fields.includes(field)
    ? fields.filter((candidate) => candidate !== field)
    : [...fields, field];
}

function albumGroupKey(album: AlbumDto, field: QueryField) {
  switch (field) {
    case "album":
      return album.title.slice(0, 1).toLocaleUpperCase() || tr("Other");
    case "albumArtist":
    case "artist":
      return album.albumArtist || tr("Unknown artist");
    case "year":
      return album.year?.toString() ?? tr("Unknown year");
    default:
      return tr("Other");
  }
}

function trackGroupKey(track: TrackDto, field: QueryField) {
  if (field.startsWith("custom:")) return columnText(track, field);
  switch (field) {
    case "title":
      return displayTrackTitle(track.title, track.relPath)
        .slice(0, 1)
        .toLocaleUpperCase();
    case "artist":
      return track.artist ?? tr("Unknown artist");
    case "album":
      return track.album ?? tr("Unknown album");
    case "albumArtist":
      return track.albumArtist ?? tr("Unknown album artist");
    case "year":
      return track.year?.toString() ?? tr("Unknown year");
    case "genre":
      return track.genres[0] ?? tr("Unknown genre");
    case "codec":
      return track.codec?.toLocaleUpperCase() ?? tr("Unknown codec");
    default:
      return tr("Other");
  }
}

type FacetKind = "folder" | "genre";

type FacetSelection = {
  kind: FacetKind;
  value: string;
};

function facetSelectionFromSearch(
  entity: ViewDefinition["entity"] | undefined,
  searchParams: URLSearchParams,
): FacetSelection | null {
  if (entity === "folder" && searchParams.has("folder")) {
    return { kind: "folder", value: searchParams.get("folder") ?? "" };
  }
  if (entity === "genre" && searchParams.has("genre")) {
    return { kind: "genre", value: searchParams.get("genre") ?? "" };
  }
  return null;
}

export function facetPredicate(kind: FacetKind, value: string): Expr {
  if (kind === "folder") {
    return value
      ? {
          kind: "predicate",
          field: "path",
          op: "startsWith",
          value: `${value}/`,
        }
      : {
          kind: "not",
          item: {
            kind: "predicate",
            field: "path",
            op: "contains",
            value: "/",
          },
        };
  }
  return {
    kind: "predicate",
    field: "genre",
    op: "eq",
    value,
  };
}

function suppressNativeContextMenu(event: MouseEvent<HTMLElement>) {
  const target = event.target;
  if (
    target instanceof HTMLElement &&
    (target.matches("input, textarea, [contenteditable='true']") ||
      target.closest("input, textarea, [contenteditable='true']"))
  ) {
    return;
  }
  event.preventDefault();
}

function setTrackDragData(event: DragEvent<HTMLElement>, track: TrackDto) {
  event.dataTransfer.effectAllowed = "copy";
  event.dataTransfer.setData(
    "application/x-basis-track",
    JSON.stringify(track),
  );
  event.dataTransfer.setData("text/plain", track.relPath);
}
