import { RefreshCw } from "lucide-react";
import { message } from "../lib/i18n";
import { tr, viewTitle } from "../lib/i18n";
import { AudioSettings } from "../components/settings/AudioSettings";
import { Connections } from "../components/settings/Connections";
import { ArrowDown, ArrowUp, FolderOpen, Pencil, Trash2 } from "lucide-react";
import { useSearchParams } from "react-router-dom";
import { useState } from "react";
import { AppearanceEditor } from "../components/settings/AppearanceEditor";
import { LinuxDesktopIntegration } from "../components/settings/LinuxDesktopIntegration";
import { LyricsSettings } from "../components/settings/LyricsSettings";
import { DesktopSettings } from "../components/settings/DesktopSettings";
import { UpdatePanel } from "../components/settings/UpdatePanel";
import {
  navigationItems,
  useLibraryContext,
  type NavigationItem,
} from "../components/shell/LibraryContext";
import { Button, Dialog, DialogActions, Toggle } from "../components/ui";
import {
  rebuildLibrary,
  deleteView,
  saveView,
  setPinnedViews,
} from "../lib/tauri";
import type { ViewDefinition } from "../lib/types";

const sections = [
  "Library",
  "Appearance",
  "Navigation",
  "Audio",
  "Lyrics",
  "Connections",
  "Desktop",
  "Updates",
];

function displayPath(path: string) {
  return path
    .replace(/^\\\\\?\\UNC\\/i, "\\\\")
    .replace(/^\\\\\?\\(?=[A-Za-z]:\\)/, "");
}

export function Settings() {
  const [params, setParams] = useSearchParams();
  const current =
    sections.find((name) => name.toLowerCase() === params.get("section")) ??
    sections[0];
  const {
    library,
    scan,
    libraryError,
    views,
    pinned: pinnedIds,
    viewWarnings,
    refreshViews,
    chooseLibrary,
    choosingLibrary,
  } = useLibraryContext();
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [renaming, setRenaming] = useState<ViewDefinition | null>(null);
  const [deleting, setDeleting] = useState<ViewDefinition | null>(null);
  const navigation = navigationItems(views, pinnedIds, !!library);
  const pinned = navigation.filter((view) => view.pin_to_sidebar);

  async function persistOrder(ids: string[]) {
    setBusy(true);
    setError(null);
    try {
      await setPinnedViews(ids);
      await refreshViews();
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tr("Primary navigation could not be updated."),
      );
    } finally {
      setBusy(false);
    }
  }

  function togglePinned(view: NavigationItem) {
    const ids = pinned.map((candidate) => candidate.id);
    void persistOrder(
      view.pin_to_sidebar
        ? ids.filter((id) => id !== view.id)
        : [...ids, view.id],
    );
  }

  function movePinned(view: NavigationItem, direction: -1 | 1) {
    const ids = pinned.map((candidate) => candidate.id);
    const index = ids.indexOf(view.id);
    const nextIndex = index + direction;
    if (index < 0 || nextIndex < 0 || nextIndex >= ids.length) return;
    [ids[index], ids[nextIndex]] = [ids[nextIndex], ids[index]];
    void persistOrder(ids);
  }

  async function renameView(name: string) {
    if (!renaming) return;
    setBusy(true);
    setError(null);
    try {
      await saveView({ ...renaming, name: name.trim() });
      await refreshViews();
      setRenaming(null);
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tr("The View could not be renamed."),
      );
    } finally {
      setBusy(false);
    }
  }

  async function confirmDelete() {
    if (!deleting) return;
    setBusy(true);
    setError(null);
    try {
      await deleteView(deleting.id);
      await refreshViews();
      setDeleting(null);
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tr("The View could not be deleted."),
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="page settings-page" aria-labelledby="settings-title">
      <div className="page-heading">
        <div>
          <h1 id="settings-title">{tr("Settings")}</h1>
        </div>
      </div>
      <nav className="settings-nav" aria-label={tr("Settings sections")}>
        {sections.map((name) => (
          <button
            key={name}
            type="button"
            aria-current={current === name ? "page" : undefined}
            aria-controls={`panel-${name}`}
            onClick={(event) => {
              const canvas = event.currentTarget.closest(".main-canvas");
              if (canvas) canvas.scrollTop = 0;
              setParams({ section: name.toLowerCase() }, { replace: true });
            }}
          >
            {tr(name)}
          </button>
        ))}
      </nav>
      <div id="panel-Library" hidden={current !== "Library"}>
        <section
          className="settings-section"
          id="settings-library"
          aria-labelledby="music-folder-settings"
        >
          <div className="settings-section-heading">
            <div>
              <h2 id="music-folder-settings">{tr("Music folder")}</h2>
              <p>
                {library
                  ? displayPath(library.rootPath)
                  : tr("Choose the folder that contains your music.")}
              </p>
            </div>
            <div className="library-actions">
              <Button
                disabled={choosingLibrary}
                onClick={() => void chooseLibrary()}
              >
                <FolderOpen aria-hidden="true" size={16} />
                {choosingLibrary
                  ? tr("Opening…")
                  : library
                    ? tr("Change folder…")
                    : tr("Add folder…")}
              </Button>
              {library && (
                <Button
                  disabled={
                    busy || library.status === "scanning" || choosingLibrary
                  }
                  onClick={async () => {
                    setBusy(true);
                    setError(null);
                    try {
                      await rebuildLibrary();
                    } catch (e) {
                      setError(
                        e instanceof Error
                          ? e.message
                          : tr("Could not rebuild the index."),
                      );
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  <RefreshCw size={15} aria-hidden />
                  {tr("Rebuild index")}
                </Button>
              )}
            </div>
          </div>
          {error && current === "Library" && (
            <p role="alert" className="inline-error">
              {error}
            </p>
          )}
          {scan && !scan.progress.complete && !scan.error && (
            <div className="settings-scan-status" role="status">
              <span>
                {tr("Indexing")} {scan.progress.indexed} {tr("of")}{" "}
                {scan.progress.discovered}
              </span>
              {scan.progress.currentTitle && (
                <small>{scan.progress.currentTitle}</small>
              )}
            </div>
          )}
          {libraryError && (
            <p className="inline-error" role="alert">
              {libraryError}
            </p>
          )}
        </section>
      </div>
      <div id="panel-Appearance" hidden={current !== "Appearance"}>
        <AppearanceEditor libraryReady={library !== null} />
      </div>
      <div id="panel-Desktop" hidden={current !== "Desktop"}>
        <DesktopSettings />
        <LinuxDesktopIntegration />
      </div>
      <div id="panel-Navigation" hidden={current !== "Navigation"}>
        <section
          className="settings-section"
          id="settings-navigation"
          aria-labelledby="navigation-settings"
        >
          <div>
            <h2 id="navigation-settings">{tr("Primary navigation")}</h2>
          </div>
          {library === null && (
            <p className="inline-error">
              {tr("Add a music folder to edit navigation.")}
            </p>
          )}
          {error && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
          {viewWarnings?.map((message) => (
            <p className="inline-error" role="alert" key={message}>
              {message}
            </p>
          ))}
          <div className="view-settings-list">
            {navigation.map((view) => {
              const pinnedIndex = pinned.findIndex(
                (candidate) => candidate.id === view.id,
              );
              const custom =
                "entity" in view && !view.id.startsWith("builtin:");
              return (
                <div className="view-setting-row" key={view.id}>
                  <span>
                    <span className="entity-title">{viewTitle(view)}</span>
                  </span>
                  <span className="row-actions">
                    {view.pin_to_sidebar && (
                      <>
                        <button
                          type="button"
                          aria-label={message(
                            "Move {0} earlier",
                            viewTitle(view),
                          )}
                          disabled={busy || pinnedIndex === 0}
                          onClick={() => movePinned(view, -1)}
                        >
                          <ArrowUp aria-hidden="true" size={16} />
                        </button>
                        <button
                          type="button"
                          aria-label={message(
                            "Move {0} later",
                            viewTitle(view),
                          )}
                          disabled={busy || pinnedIndex === pinned.length - 1}
                          onClick={() => movePinned(view, 1)}
                        >
                          <ArrowDown aria-hidden="true" size={16} />
                        </button>
                      </>
                    )}
                    {custom && (
                      <button
                        type="button"
                        aria-label={message("Rename {0}", viewTitle(view))}
                        disabled={busy}
                        onClick={() => setRenaming(view)}
                      >
                        <Pencil aria-hidden="true" size={16} />
                      </button>
                    )}
                    {custom && (
                      <button
                        type="button"
                        aria-label={message("Delete {0}", viewTitle(view))}
                        disabled={busy}
                        onClick={() => setDeleting(view)}
                      >
                        <Trash2 aria-hidden="true" size={16} />
                      </button>
                    )}
                    <Toggle
                      aria-label={message(
                        "Show {0} in toolbar",
                        viewTitle(view),
                      )}
                      checked={view.pin_to_sidebar}
                      disabled={busy || library === null}
                      onChange={() => togglePinned(view)}
                    >
                      <span className="sr-only">{viewTitle(view)}</span>
                    </Toggle>
                  </span>
                </div>
              );
            })}
          </div>
        </section>
      </div>
      <div id="panel-Audio" hidden={current !== "Audio"}>
        {current === "Audio" && <AudioSettings />}
      </div>
      <div id="panel-Lyrics" hidden={current !== "Lyrics"}>
        <LyricsSettings />
      </div>
      <div id="panel-Connections" hidden={current !== "Connections"}>
        {current === "Connections" && <Connections />}
      </div>
      <div id="panel-Updates" hidden={current !== "Updates"}>
        <UpdatePanel />
      </div>

      {renaming && (
        <NameDialog
          title={tr("Rename View")}
          initialName={renaming.name}
          busy={busy}
          onCancel={() => setRenaming(null)}
          onSave={(name) => void renameView(name)}
        />
      )}
      {deleting && (
        <Dialog
          className="small-dialog"
          ariaLabelledBy="delete-view-title"
          dismissible={!busy}
          onClose={() => setDeleting(null)}
        >
          <h2 id="delete-view-title">
            {tr("Delete “")}
            {deleting.name}”?
          </h2>
          <DialogActions>
            <Button onClick={() => setDeleting(null)}>{tr("Cancel")}</Button>
            <Button
              variant="destructive"
              disabled={busy}
              onClick={() => void confirmDelete()}
            >
              {tr("Delete View")}
            </Button>
          </DialogActions>
        </Dialog>
      )}
    </section>
  );
}

function NameDialog({
  title,
  initialName,
  busy,
  onCancel,
  onSave,
}: {
  title: string;
  initialName: string;
  busy: boolean;
  onCancel: () => void;
  onSave: (name: string) => void;
}) {
  const [name, setName] = useState(initialName);
  return (
    <Dialog
      className="small-dialog"
      ariaLabel={title}
      dismissible={!busy}
      onClose={onCancel}
    >
      <form
        className="ui-dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (name.trim()) onSave(name.trim());
        }}
      >
        <h2>{title}</h2>
        <label>
          {tr("Name")}
          <input
            autoFocus
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        <DialogActions>
          <button type="button" onClick={onCancel}>
            {tr("Cancel")}
          </button>
          <button type="submit" disabled={busy || !name.trim()}>
            {tr("Save")}
          </button>
        </DialogActions>
      </form>
    </Dialog>
  );
}
