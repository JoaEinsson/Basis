import { tr, viewTitle } from "../../lib/i18n";
import { MetadataEditor } from "../library/MetadataEditor";
import { fieldApi } from "../../lib/tauri";
import {
  ArrowLeft,
  ArrowRight,
  ChartNoAxesColumn,
  ChevronsRight,
  Command,
  FolderOpen,
  ListMusic,
  MoreHorizontal,
  Search,
  Settings2,
} from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import {
  Link,
  NavLink,
  Outlet,
  useLocation,
  useNavigate,
  useNavigationType,
  useSearchParams,
} from "react-router-dom";
import {
  chooseLibraryRoot,
  getLibraryStatus,
  getRecentLibraries,
  listViews,
  onLibraryChanged,
  onLibraryScanProgress,
} from "../../lib/tauri";
import type {
  LibraryScanEvent,
  LibrarySummary,
  NavigationCatalog,
} from "../../lib/types";
import { useNavigationStore } from "../../stores/navigation";
import { Launch } from "../brand/Launch";
import { ThemeScene } from "../../theme/Scene";
import { ThemeProvider } from "../../theme/ThemeProvider";
import { BasisMark } from "../brand/BasisMark";
import { CommandPalette } from "../command-palette/CommandPalette";
import { PlayerBar } from "../player/PlayerBar";
import { PlayerProvider } from "../player/PlayerContext";
import { DesktopProvider } from "../desktop/DesktopContext";
import {
  DesktopPresentation,
  DesktopMenuItems,
} from "../desktop/DesktopControls";
import { QueuePane } from "../player/QueuePane";
import {
  IconButton,
  InlineStatus,
  MenuItem,
  MenuSurface,
  SearchInput,
  Tooltip,
} from "../ui";
import {
  LibraryContext,
  destinations,
  navigationItems,
  type NavigationItem,
} from "./LibraryContext";
import { WindowChrome } from "./WindowChrome";

function libraryKey(library: LibrarySummary) {
  return library.libraryId + ":" + library.rootInstanceHash;
}

export function AppShell() {
  const [launched, setLaunched] = useState(false);
  const [restored, setRestored] = useState(false);
  const finishLaunch = useCallback(() => setLaunched(true), []);
  const location = useLocation();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const [library, setLibrary] = useState<LibrarySummary | null>(null);
  const [scan, setScan] = useState<LibraryScanEvent | null>(null);
  const [libraryError, setLibraryError] = useState<string | null>(null);
  const [{ views, pinned, warnings: viewWarnings }, setCatalog] =
    useState<NavigationCatalog>({
      views: [],
      pinned: [],
      warnings: [],
    });
  const [customFields, setCustomFields] = useState<
    Record<string, import("../../lib/bindings").FieldDefinition>
  >({});
  const [fieldRevision, refreshFields] = useState(0);
  const fieldLibrary = library?.rootInstanceHash;
  useEffect(() => {
    if (!fieldLibrary) return;
    let active = true;
    void fieldApi
      .list()
      .then((fields) => {
        if (active) setCustomFields(fields ?? {});
      })
      .catch(() => {
        if (active) setCustomFields({});
      });
    return () => {
      active = false;
    };
  }, [fieldLibrary, fieldRevision]);
  const [choosingLibrary, setChoosingLibrary] = useState(false);
  const [recentLibraries, setRecentLibraries] = useState<string[]>([]);
  const openedRoot = useRef<string | null>(null);
  const [libraryRevision, setLibraryRevision] = useState(0);
  const canvasRef = useRef<HTMLElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const setPaletteOpen = useNavigationStore((state) => state.setPaletteOpen);
  const searchActive = location.pathname === "/search";
  const indexing =
    scan !== null && !scan.progress.complete && scan.error === null;
  const visibleViewCount = useVisibleViewCount(searchActive, indexing);
  const routeDirection = useRouteDirection(location.key, location.pathname);

  const refreshViews = useCallback(async () => {
    const root = openedRoot.current;
    const next = await listViews();
    if (openedRoot.current === root) setCatalog(next);
  }, []);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    void onLibraryChanged((event) => {
      if (
        !active ||
        (openedRoot.current && openedRoot.current !== libraryKey(event.summary))
      )
        return;
      if (
        event.summary.status === "failed" ||
        event.kinds.some(
          (kind) =>
            kind === "audio" ||
            kind === "events" ||
            kind === "views" ||
            kind === "playlists",
        )
      )
        setLibrary(event.summary);
      setLibraryError(event.error && tr(event.error));
      if (
        event.changedPaths?.includes(".musiclib/fields.json") ||
        (event.kinds.includes("views") && event.kinds.includes("playlists"))
      )
        refreshFields((r) => r + 1);
      if (event.kinds.includes("views") || event.kinds.includes("workspace")) {
        void refreshViews().catch((cause: unknown) => {
          if (active) {
            setLibraryError(
              cause instanceof Error
                ? cause.message
                : tr("Views could not reload."),
            );
          }
        });
      }
      if (event.kinds.includes("audio") || event.kinds.includes("events")) {
        window.dispatchEvent(
          new CustomEvent("basis:library-projection-changed", {
            detail: event,
          }),
        );
      }
      if (event.kinds.includes("playlists")) {
        window.dispatchEvent(
          new CustomEvent("basis:playlists-changed", { detail: event }),
        );
      }
      if (event.kinds.includes("themes") || event.kinds.includes("workspace")) {
        window.dispatchEvent(
          new CustomEvent("basis:themes-changed", { detail: event }),
        );
      }
      if (event.kinds.includes("lyrics")) {
        window.dispatchEvent(
          new CustomEvent("basis:lyrics-changed", { detail: event }),
        );
      }
    }).then((stop) => {
      if (active) unlisten = stop;
      else stop();
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, [refreshViews]);

  useEffect(() => {
    let active = true;
    void getRecentLibraries()
      .then((paths) => {
        if (active && !openedRoot.current) setRecentLibraries(paths);
      })
      .catch(() => {
        if (active && !openedRoot.current)
          setLibraryError(tr("Could not load recent folders."));
      });
    void Promise.allSettled([getLibraryStatus(), listViews()]).then(
      ([libraryResult, viewResult]) => {
        if (!active || openedRoot.current) return;
        setRestored(true);
        if (libraryResult.status === "fulfilled") {
          setLibrary(libraryResult.value);
          if (libraryResult.value?.status === "failed")
            setLibraryError((error) => error ?? tr("Music folder unavailable"));
        } else {
          setLibraryError(tr("Could not restore the music folder."));
        }
        if (viewResult.status === "fulfilled") {
          setCatalog(viewResult.value);
        } else if (viewResult.status === "rejected") {
          setLibraryError(tr("Could not load library navigation."));
        }
      },
    );
    let unlisten: (() => void) | undefined;
    void onLibraryScanProgress((event) => {
      if (
        !active ||
        (openedRoot.current && openedRoot.current !== libraryKey(event.summary))
      )
        return;
      setScan(event);
      setLibrary((previous) =>
        previous?.rootInstanceHash === event.summary.rootInstanceHash &&
        previous.status === event.summary.status &&
        !event.progress.complete &&
        !event.error
          ? previous
          : event.summary,
      );
      if (event.progress.complete)
        window.dispatchEvent(
          new CustomEvent("basis:library-projection-changed"),
        );
      setLibraryError(event.error && tr(event.error));
    }).then((stop) => {
      if (active) unlisten = stop;
      else stop();
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    function handleShortcut(event: KeyboardEvent) {
      if (
        event.defaultPrevented ||
        document.querySelector('[aria-modal="true"]')
      )
        return;
      const editable = isEditable(event.target);
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setPaletteOpen(true);
        return;
      }
      if (
        ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") ||
        (event.key === "/" && !editable)
      ) {
        event.preventDefault();
        if (!searchActive) navigate("/search");
        requestAnimationFrame(() => searchInputRef.current?.focus());
      }
    }
    window.addEventListener("keydown", handleShortcut);
    return () => window.removeEventListener("keydown", handleShortcut);
  }, [navigate, searchActive, setPaletteOpen]);

  useEffect(() => {
    if (!searchActive) return;
    const frame = window.requestAnimationFrame(() =>
      searchInputRef.current?.focus({ preventScroll: true }),
    );
    return () => window.cancelAnimationFrame(frame);
  }, [searchActive]);

  useCanvasRestoration(canvasRef, location.key);

  const chooseLibrary = useCallback(
    async (recent?: string) => {
      setChoosingLibrary(true);
      try {
        const selected = await chooseLibraryRoot(recent);
        if (selected === null) return;
        setCustomFields({});
        openedRoot.current = libraryKey(selected);
        setLibraryError(null);
        setRecentLibraries((paths) =>
          [
            selected.rootPath,
            ...paths.filter((path) => path !== selected.rootPath),
          ].slice(0, 10),
        );
        useNavigationStore.setState(useNavigationStore.getInitialState());
        setLibraryRevision((n) => n + 1);
        setLibrary(selected);
        setScan({
          summary: selected,
          progress: {
            discovered: 0,
            indexed: 0,
            skippedUnchanged: 0,
            failed: 0,
            currentPath: null,
            currentTitle: null,
            complete: false,
          },
          error: null,
        });
        setCatalog({ views: [], pinned: [], warnings: [] });
        navigate("/home");
        await refreshViews();
        // A small index can finish before the command response reaches this window.
        const latest = await getLibraryStatus();
        if (
          latest &&
          libraryKey(latest) === libraryKey(selected) &&
          latest.status !== "scanning"
        ) {
          setLibrary(latest);
          setScan((previous) =>
            previous?.progress.complete || previous?.error ? previous : null,
          );
          if (latest.status === "failed")
            setLibraryError((error) => error ?? tr("Music folder unavailable"));
        }
      } catch (error) {
        setLibraryError(
          error instanceof Error
            ? error.message
            : tr("Basis could not open the selected music folder."),
        );
      } finally {
        setChoosingLibrary(false);
      }
    },
    [navigate, refreshViews],
  );

  const context = useMemo(
    () => ({
      library,
      scan,
      libraryError,
      views,
      customFields,
      viewWarnings,
      choosingLibrary,
      recentLibraries,
      chooseLibrary,
      refreshViews,
      pinned,
    }),
    [
      chooseLibrary,
      choosingLibrary,
      recentLibraries,
      library,
      libraryError,
      refreshViews,
      pinned,
      scan,
      views,
      customFields,
      viewWarnings,
    ],
  );
  const pinnedViews = navigationItems(views, pinned, !!library).filter(
    (view) => view.pin_to_sidebar,
  );
  const endInsights = pinnedViews.at(-1)?.id === "builtin:insights";
  if (endInsights) pinnedViews.pop();
  const visibleViews = pinnedViews.filter(
    (view, index) => "path" in view || index < visibleViewCount,
  );
  const overflowViews = pinnedViews.filter(
    (view, index) => !("path" in view) && index >= visibleViewCount,
  );
  const activeViewId = viewIdForLocation(location.pathname);
  return (
    <LibraryContext.Provider value={context}>
      <ThemeProvider enabled={library !== null} key={libraryRevision}>
        <PlayerProvider>
          <DesktopProvider>
            <DesktopPresentation>
              <div className="app-shell">
                {!launched && (
                  <Launch ready={restored && !library} done={finishLaunch} />
                )}
                <header className="app-toolbar">
                  <Link
                    className="brand-lockup"
                    to="/home"
                    aria-label={tr("Basis library")}
                  >
                    <BasisMark />
                    <span>Basis</span>
                  </Link>
                  <div
                    className="history-controls"
                    aria-label={tr("Navigation history")}
                  >
                    <Tooltip label={tr("Back")}>
                      <IconButton
                        aria-label={tr("Back")}
                        onClick={() => navigate(-1)}
                      >
                        <ArrowLeft aria-hidden="true" size={18} />
                      </IconButton>
                    </Tooltip>
                    <Tooltip label={tr("Forward")}>
                      <IconButton
                        aria-label={tr("Forward")}
                        onClick={() => navigate(1)}
                      >
                        <ArrowRight aria-hidden="true" size={18} />
                      </IconButton>
                    </Tooltip>
                  </div>
                  <PinnedNavigation
                    activeViewId={activeViewId}
                    overflowViews={overflowViews}
                    visibleViews={visibleViews}
                    onNavigate={(path) => navigate(path)}
                  />
                  <WindowChrome>
                    <div className="toolbar-actions">
                      {indexing && (
                        <InlineStatus className="inline-scan-status">
                          {tr("Indexing")} {scan.progress.indexed} {tr("of")}{" "}
                          {scan.progress.discovered}
                        </InlineStatus>
                      )}
                      {endInsights && (
                        <Tooltip label={tr("Insights")}>
                          <NavLink
                            className="toolbar-insights"
                            to="/insights"
                            aria-label={tr("Insights")}
                          >
                            <ChartNoAxesColumn aria-hidden="true" size={19} />
                          </NavLink>
                        </Tooltip>
                      )}
                      <div
                        className="toolbar-search-shell"
                        data-active={searchActive || undefined}
                      >
                        <Search aria-hidden="true" size={18} />
                        {searchActive ? (
                          <label className="toolbar-search-field">
                            <span className="sr-only">
                              {tr("Search library")}
                            </span>
                            <SearchInput
                              ref={searchInputRef}
                              value={searchParams.get("q") ?? ""}
                              onChange={(event) => {
                                const query = event.target.value;
                                navigate(
                                  query
                                    ? `/search?q=${encodeURIComponent(query)}`
                                    : "/search",
                                  {
                                    replace: true,
                                  },
                                );
                              }}
                              placeholder={tr("Search")}
                            />
                            <kbd>Esc</kbd>
                          </label>
                        ) : (
                          <button
                            className="toolbar-search-trigger"
                            type="button"
                            aria-label={tr("Search")}
                            onClick={() => navigate("/search")}
                          >
                            <span>{tr("Search")}</span>
                          </button>
                        )}
                      </div>
                      <ToolbarMenu
                        ariaLabel={tr("Application menu")}
                        align="end"
                      >
                        {(close) => (
                          <>
                            <MenuItem
                              onClick={() => {
                                close();
                                setPaletteOpen(true);
                              }}
                            >
                              <Command aria-hidden="true" size={16} />{" "}
                              {tr("Command palette")}
                              <kbd>Ctrl K</kbd>
                            </MenuItem>
                            <MenuItem
                              disabled={choosingLibrary}
                              onClick={() => {
                                close();
                                void chooseLibrary();
                              }}
                            >
                              <FolderOpen aria-hidden="true" size={16} />
                              {choosingLibrary
                                ? tr("Opening…")
                                : library
                                  ? tr("Change music folder…")
                                  : tr("Add music folder…")}
                            </MenuItem>
                            <MenuItem
                              onClick={() => {
                                close();
                                navigate("/settings");
                              }}
                            >
                              <Settings2 aria-hidden="true" size={16} />{" "}
                              {tr("Settings")}
                            </MenuItem>
                            {library &&
                              destinations
                                .filter((item) => !pinned.includes(item.id))
                                .map((item) => (
                                  <MenuItem
                                    key={item.id}
                                    onClick={() => {
                                      close();
                                      navigate(item.path);
                                    }}
                                  >
                                    {item.name}
                                  </MenuItem>
                                ))}
                            <DesktopMenuItems close={close} />
                          </>
                        )}
                      </ToolbarMenu>
                    </div>
                  </WindowChrome>
                </header>

                <div className="shell-workspace">
                  <ThemeScene stage={location.pathname === "/now-playing"} />
                  <main className="main-canvas" ref={canvasRef} tabIndex={-1}>
                    {libraryError && location.pathname !== "/onboarding" && (
                      <div className="shell-error-banner" role="alert">
                        <span>{libraryError}</span>
                        {library?.status === "failed" && (
                          <button
                            type="button"
                            disabled={choosingLibrary}
                            onClick={() => void chooseLibrary(library.rootPath)}
                          >
                            {tr("Retry")}
                          </button>
                        )}
                        <button
                          type="button"
                          disabled={choosingLibrary}
                          onClick={() => void chooseLibrary()}
                        >
                          {tr("Choose folder")}
                        </button>
                      </div>
                    )}
                    <div
                      className="route-stage"
                      data-direction={routeDirection}
                      key={location.pathname}
                    >
                      <Outlet />
                    </div>
                  </main>
                  <QueuePane />
                </div>
                <PlayerBar />
                <CommandPalette />
                <MetadataEditor />
              </div>
            </DesktopPresentation>
          </DesktopProvider>
        </PlayerProvider>
      </ThemeProvider>
    </LibraryContext.Provider>
  );
}

function PinnedNavigation({
  activeViewId,
  onNavigate,
  overflowViews,
  visibleViews,
}: {
  activeViewId: string | null;
  onNavigate: (path: string) => void;
  overflowViews: NavigationItem[];
  visibleViews: NavigationItem[];
}) {
  const navigationRef = useRef<HTMLElement>(null);
  const linkRefs = useRef<Array<HTMLAnchorElement | null>>([]);
  const [indicator, setIndicator] = useState({ left: 0, width: 0 });
  const activeIndex = visibleViews.findIndex(
    (view) => view.id === activeViewId,
  );
  const overflowActive = overflowViews.some((view) => view.id === activeViewId);

  useLayoutEffect(() => {
    const measure = () => {
      const link = linkRefs.current[activeIndex];
      if (!link) {
        setIndicator({ left: 0, width: 0 });
        return;
      }
      setIndicator({ left: link.offsetLeft, width: link.offsetWidth });
    };
    measure();
    if (typeof ResizeObserver === "undefined" || !navigationRef.current) return;
    const observer = new ResizeObserver(measure);
    observer.observe(navigationRef.current);
    const active = linkRefs.current[activeIndex];
    if (active) observer.observe(active);
    return () => observer.disconnect();
  }, [activeIndex, visibleViews]);

  return (
    <nav
      ref={navigationRef}
      className="primary-navigation"
      aria-label={tr("Library Views")}
      data-has-active={activeIndex >= 0 || undefined}
      style={
        {
          "--mv-navigation-indicator-left": `${indicator.left}px`,
          "--mv-navigation-indicator-width": `${indicator.width}px`,
        } as CSSProperties
      }
    >
      <span className="primary-navigation-indicator" aria-hidden="true" />
      {visibleViews.map((view, index) => (
        <NavLink
          ref={(element) => {
            linkRefs.current[index] = element;
          }}
          key={view.id}
          to={"path" in view ? view.path : viewPath(view.id)}
          className={
            view.id === "builtin:playlists"
              ? "toolbar-playlists"
              : view.id === "builtin:insights"
                ? "toolbar-insights"
                : undefined
          }
          aria-label={viewTitle(view)}
          title={viewTitle(view)}
        >
          {view.id === "builtin:insights" ? (
            <ChartNoAxesColumn aria-hidden="true" size={19} />
          ) : view.id === "builtin:playlists" ? (
            <>
              <ListMusic aria-hidden="true" size={18} />
              <span>{viewTitle(view)}</span>
            </>
          ) : (
            viewTitle(view)
          )}
        </NavLink>
      ))}
      {overflowViews.length > 0 && (
        <ToolbarMenu
          active={overflowActive}
          ariaLabel={tr("More library Views")}
        >
          {(close) => (
            <>
              {overflowViews.map((view) => (
                <MenuItem
                  key={view.id}
                  data-active={view.id === activeViewId || undefined}
                  onClick={() => {
                    close();
                    onNavigate(viewPath(view.id));
                  }}
                >
                  {viewTitle(view)}
                </MenuItem>
              ))}
            </>
          )}
        </ToolbarMenu>
      )}
    </nav>
  );
}

function ToolbarMenu({
  active,
  align = "start",
  ariaLabel,
  children,
}: {
  active?: boolean;
  align?: "end" | "start";
  ariaLabel: string;
  children: (close: () => void) => ReactNode;
}) {
  const triggerRef = useRef<HTMLButtonElement>(null);
  const [position, setPosition] = useState<{ x: number; y: number } | null>(
    null,
  );
  const close = () => setPosition(null);
  const toggle = () => {
    if (position) {
      close();
      return;
    }
    const bounds = triggerRef.current?.getBoundingClientRect();
    if (!bounds) return;
    setPosition({
      x: align === "end" ? bounds.right : bounds.left,
      y: bounds.bottom + 4,
    });
  };

  return (
    <span className="toolbar-menu">
      <Tooltip label={ariaLabel}>
        <IconButton
          ref={triggerRef}
          aria-label={ariaLabel}
          aria-haspopup="menu"
          aria-expanded={position !== null}
          data-active={active || undefined}
          onClick={toggle}
        >
          {align === "start" ? (
            <ChevronsRight aria-hidden="true" size={18} />
          ) : (
            <MoreHorizontal aria-hidden="true" size={19} />
          )}
        </IconButton>
      </Tooltip>
      {position && (
        <MenuSurface
          align={align}
          ariaLabel={ariaLabel}
          position={position}
          onClose={close}
        >
          {children(close)}
        </MenuSurface>
      )}
    </span>
  );
}

function useVisibleViewCount(searchActive: boolean, indexing: boolean) {
  function count() {
    // CSS zoom can leave the layout narrower than the reported window.
    const width = document.body.clientWidth || window.innerWidth;
    if (width < 800) return 0;
    // Reserve space for the expanding search field and the wide-window scan label.
    const search = searchActive ? Math.min(width * 0.25, 384) - 108 : 0;
    const available = width - search - (indexing && width >= 1200 ? 228 : 0);
    if (available >= 1120) return 6;
    if (available >= 940) return 4;
    if (available >= 850) return 3;
    if (available >= 770) return 2;
    if (available >= 680) return 1;
    return 0;
  }
  const [visible, setVisible] = useState(count);
  useLayoutEffect(() => {
    const update = () => setVisible(count());
    update();
    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(update);
    observer?.observe(document.body);
    window.addEventListener("resize", update);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", update);
    };
  }, [searchActive, indexing]);
  return visible;
}

function viewPath(id: string) {
  return id === "builtin:home" ? "/home" : `/views/${encodeURIComponent(id)}`;
}

function viewIdForLocation(pathname: string) {
  const link = destinations.find(
    (item) => pathname === item.path || pathname.startsWith(item.path + "/"),
  );
  if (link) return link.id;
  if (pathname === "/home") return "builtin:home";
  if (!pathname.startsWith("/views/")) return null;
  try {
    return decodeURIComponent(pathname.slice("/views/".length));
  } catch {
    return pathname.slice("/views/".length);
  }
}

function useRouteDirection(historyKey: string, pathname: string) {
  const navigationType = useNavigationType();
  const state = useRef({
    direction: "none" as "back" | "forward" | "none",
    index: 0,
    key: historyKey,
    keys: [historyKey],
    pathname,
  });
  const current = state.current;
  if (current.key !== historyKey) {
    const previousPathname = current.pathname;
    const existing = current.keys.indexOf(historyKey);
    if (existing >= 0) {
      current.direction =
        pathname === previousPathname
          ? "none"
          : existing < current.index
            ? "back"
            : "forward";
      current.index = existing;
    } else if (navigationType === "REPLACE") {
      current.keys[current.index] = historyKey;
      current.direction = "none";
    } else {
      current.keys.splice(current.index + 1);
      current.keys.push(historyKey);
      current.index = current.keys.length - 1;
      current.direction = pathname === previousPathname ? "none" : "forward";
    }
    current.key = historyKey;
    current.pathname = pathname;
  }
  return current.direction;
}

function useCanvasRestoration(
  canvasRef: React.RefObject<HTMLElement | null>,
  historyKey: string,
) {
  const saveScroll = useNavigationStore((state) => state.saveScroll);
  const saveFocus = useNavigationStore((state) => state.saveFocus);

  useLayoutEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const navigation = useNavigationStore.getState();
    const savedPosition = navigation.scrollPositions[historyKey] ?? 0;
    const savedFocus = navigation.focusTargets[historyKey] ?? null;
    // The route may already have collapsed the scroll range by cleanup.
    let lastPosition: number | undefined;
    const rememberScroll = () => {
      lastPosition = canvas.scrollTop;
    };
    canvas.addEventListener("scroll", rememberScroll, { passive: true });
    const stage = canvas.querySelector(".route-stage") ?? canvas;
    let restored = false;
    let frame = 0;
    let resize: ResizeObserver | undefined;
    let mutations: MutationObserver | undefined;
    const stopRestoring = () => {
      window.cancelAnimationFrame(frame);
      resize?.disconnect();
      mutations?.disconnect();
    };
    const restore = () => {
      frame = 0;
      if (!restored) {
        canvas.scrollTop = savedPosition;
        restored = Math.abs(canvas.scrollTop - savedPosition) < 1;
        if (!restored) return;
      }
      if (
        !savedFocus ||
        (document.activeElement !== document.body &&
          document.activeElement !== canvas) ||
        restoreFocus(canvas, savedFocus)
      )
        stopRestoring();
    };
    const schedule = () => {
      if (!frame) frame = window.requestAnimationFrame(restore);
    };
    if (savedPosition || savedFocus) {
      // The stage is viewport-sized. Its children arrive asynchronously,
      // including spacers and the focus target in a virtualized grid.
      if (typeof ResizeObserver !== "undefined") {
        resize = new ResizeObserver(schedule);
        if (stage.firstElementChild) resize.observe(stage.firstElementChild);
      }
      mutations = new MutationObserver(() => {
        if (stage.firstElementChild) resize?.observe(stage.firstElementChild);
        schedule();
      });
      mutations.observe(stage, { childList: true, subtree: true });
    }
    schedule();
    const stop = window.setTimeout(stopRestoring, 2000);
    const rememberFocus = (event: FocusEvent) => {
      const target = event.target;
      if (target instanceof HTMLElement) {
        saveFocus(historyKey, focusTargetFor(target));
      }
    };
    canvas.addEventListener("focusin", rememberFocus);
    return () => {
      stopRestoring();
      window.clearTimeout(stop);
      canvas.removeEventListener("scroll", rememberScroll);
      canvas.removeEventListener("focusin", rememberFocus);
      const active = document.activeElement;
      if (active instanceof HTMLElement && canvas.contains(active)) {
        saveFocus(historyKey, focusTargetFor(active));
      }
      saveScroll(historyKey, lastPosition ?? canvas.scrollTop);
    };
  }, [canvasRef, historyKey, saveFocus, saveScroll]);
}

function focusTargetFor(element: HTMLElement) {
  for (const attribute of [
    "id",
    "data-focus-key",
    "href",
    "aria-label",
  ] as const) {
    const value = element.getAttribute(attribute);
    if (value) return { attribute, value };
  }
  return null;
}

function restoreFocus(
  canvas: HTMLElement,
  target: ReturnType<typeof focusTargetFor>,
) {
  if (!target) return;
  const match = Array.from(
    canvas.querySelectorAll<HTMLElement>(`[${target.attribute}]`),
  ).find((element) => element.getAttribute(target.attribute) === target.value);
  match?.focus({ preventScroll: true });
  return !!match;
}

function isEditable(target: EventTarget | null) {
  return (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    (target instanceof HTMLElement && target.isContentEditable)
  );
}
