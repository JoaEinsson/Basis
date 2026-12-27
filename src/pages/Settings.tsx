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
import { deleteView, saveView, setPinnedViews } from "../lib/tauri";
import type { ViewDefinition } from "../lib/types";

const sections = [
  "Library",
  "Appearance",
  "Navigation",
  "Lyrics",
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
          : "Primary navigation could not be updated.",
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
          : "The View could not be renamed.",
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
          : "The View could not be deleted.",
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="page settings-page" aria-labelledby="settings-title">
      <div className="page-heading">
        <div>
          <h1 id="settings-title">Settings</h1>
        </div>
      </div>
      <nav className="settings-nav" aria-label="Settings sections">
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
            {name}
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
              <h2 id="music-folder-settings">Music folder</h2>
              <p>
                {library
                  ? displayPath(library.rootPath)
                  : "Choose the folder that contains your music."}
              </p>
            </div>
            <button
              type="button"
              disabled={choosingLibrary}
              onClick={() => void chooseLibrary()}
            >
              <FolderOpen aria-hidden="true" size={16} />
              {choosingLibrary
                ? "Opening…"
                : library
                  ? "Change folder…"
                  : "Add folder…"}
            </button>
          </div>
          {scan && !scan.progress.complete && !scan.error && (
            <div className="settings-scan-status" role="status">
              <span>
                Indexing {scan.progress.indexed} of {scan.progress.discovered}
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
            <h2 id="navigation-settings">Primary navigation</h2>
          </div>
          {library === null && (
            <p className="inline-error">
              Add a music folder to edit navigation.
            </p>
          )}
          {error && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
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
                    <span className="entity-title">{view.name}</span>
                  </span>
                  <span className="row-actions">
                    {view.pin_to_sidebar && (
                      <>
                        <button
                          type="button"
                          aria-label={`Move ${view.name} earlier`}
                          disabled={busy || pinnedIndex === 0}
                          onClick={() => movePinned(view, -1)}
                        >
                          <ArrowUp aria-hidden="true" size={16} />
                        </button>
                        <button
                          type="button"
                          aria-label={`Move ${view.name} later`}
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
                        aria-label={`Rename ${view.name}`}
                        disabled={busy}
                        onClick={() => setRenaming(view)}
                      >
                        <Pencil aria-hidden="true" size={16} />
                      </button>
                    )}
                    {custom && (
                      <button
                        type="button"
                        aria-label={`Delete ${view.name}`}
                        disabled={busy}
                        onClick={() => setDeleting(view)}
                      >
                        <Trash2 aria-hidden="true" size={16} />
                      </button>
                    )}
                    <Toggle
                      aria-label={`Show ${view.name} in toolbar`}
                      checked={view.pin_to_sidebar}
                      disabled={busy || library === null}
                      onChange={() => togglePinned(view)}
                    >
                      <span className="sr-only">{view.name}</span>
                    </Toggle>
                  </span>
                </div>
              );
            })}
          </div>
        </section>
      </div>
      <div id="panel-Lyrics" hidden={current !== "Lyrics"}>
        <LyricsSettings />
      </div>
      <div id="panel-Updates" hidden={current !== "Updates"}>
        <UpdatePanel />
      </div>

      {renaming && (
        <NameDialog
          title="Rename View"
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
          <h2 id="delete-view-title">Delete “{deleting.name}”?</h2>
          <DialogActions>
            <Button onClick={() => setDeleting(null)}>Cancel</Button>
            <Button
              variant="destructive"
              disabled={busy}
              onClick={() => void confirmDelete()}
            >
              Delete View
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
          Name
          <input
            autoFocus
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        <DialogActions>
          <button type="button" onClick={onCancel}>
            Cancel
          </button>
          <button type="submit" disabled={busy || !name.trim()}>
            Save
          </button>
        </DialogActions>
      </form>
    </Dialog>
  );
}
