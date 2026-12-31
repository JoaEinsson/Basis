import { useEffect, useState } from "react";
import { Plus } from "lucide-react";
import { tr, message } from "../../lib/i18n";
import { executeLibraryQuery } from "../../lib/tauri";
import type { TrackDto, QueryPage } from "../../lib/types";
import { Button, Dialog, DialogActions } from "../ui";
import { displayTrackTitle } from "../library/format";

export function AddTracksDialog({
  onAdd,
  onClose,
}: {
  onAdd: (tracks: TrackDto[]) => Promise<boolean | void>;
  onClose: () => void;
}) {
  const [filter, setFilter] = useState("");
  const [page, setPage] = useState(0);
  const [result, setResult] = useState<QueryPage>();
  const [retry, setRetry] = useState(0);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const [chosen, setChosen] = useState(new Map<string, TrackDto>());
  useEffect(() => {
    let active = true;
    setResult(undefined);
    setError("");
    const value = filter.trim();
    const timer = window.setTimeout(
      () => {
        void executeLibraryQuery({
          entity: "track",
          query: value ? { kind: "text", value } : { kind: "and", items: [] },
          sort: [{ field: "title", direction: "asc" }],
          page,
          pageSize: 40,
        })
          .then((data) => {
            if (active) setResult(data);
          })
          .catch(() => {
            if (active) setError(tr("Could not load tracks."));
          });
      },
      value ? 180 : 0,
    );
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [filter, page, retry]);
  const rows = result?.items.kind === "tracks" ? result.items.items : [];
  async function save() {
    if (saving || !chosen.size) return;
    setSaving(true);
    try {
      if ((await onAdd([...chosen.values()])) !== false) {
        onClose();
        return;
      }
      setError(tr("Playlist could not be saved."));
    } catch (e) {
      setError(
        e instanceof Error ? e.message : tr("Playlist could not be saved."),
      );
    } finally {
      setSaving(false);
    }
  }
  return (
    <Dialog
      className="small-dialog add-tracks"
      step={page}
      ariaLabelledBy="add-tracks-heading"
      onClose={onClose}
      dismissible={!saving}
    >
      <h2 id="add-tracks-heading">{tr("Add tracks")}</h2>
      <input
        type="search"
        className="ui-input"
        aria-label={tr("Search tracks")}
        placeholder={tr("Search tracks")}
        disabled={saving}
        value={filter}
        onChange={(e) => {
          setFilter(e.target.value);
          setPage(0);
        }}
      />
      <div
        className="picker-results"
        data-dialog-content
        key={page + ":" + filter}
        aria-busy={!result && !error}
      >
        {!result && !error && <p role="status">{tr("Loading tracks")}</p>}
        {result && !rows.length && <p role="status">{tr("No tracks")}</p>}
        {rows.map((t) => (
          <label key={t.id}>
            <input
              type="checkbox"
              checked={chosen.has(t.id)}
              disabled={saving}
              onChange={() =>
                setChosen((prev) => {
                  const next = new Map(prev);
                  if (next.has(t.id)) next.delete(t.id);
                  else next.set(t.id, t);
                  return next;
                })
              }
            />
            <span>
              <strong>{displayTrackTitle(t.title, t.relPath)}</strong>
              <small>
                {[t.artist, t.album].filter(Boolean).join(" · ") || t.relPath}
              </small>
            </span>
          </label>
        ))}
      </div>
      {error && (
        <div role="alert">
          {error}{" "}
          {!result && (
            <Button onClick={() => setRetry((n) => n + 1)}>
              {tr("Retry")}
            </Button>
          )}
        </div>
      )}
      <DialogActions>
        {(page > 0 || result?.hasMore) && (
          <div className="picker-pages">
            <Button
              size="compact"
              disabled={saving || !page}
              onClick={() => setPage(page - 1)}
            >
              {tr("Previous")}
            </Button>
            <Button
              size="compact"
              disabled={saving || !result?.hasMore}
              onClick={() => setPage(page + 1)}
            >
              {tr("Next")}
            </Button>
          </div>
        )}
        <Button variant="text" disabled={saving} onClick={onClose}>
          {tr("Cancel")}
        </Button>
        <Button
          variant="primary"
          disabled={!chosen.size || saving}
          onClick={() => void save()}
        >
          <Plus size={15} />
          {chosen.size ? message("Add ({0})", chosen.size) : tr("Add tracks")}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
