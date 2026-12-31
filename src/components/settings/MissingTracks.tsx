import { useState, useEffect, useRef } from "react";
import { FileSearch, FolderOpen, Check } from "lucide-react";
import { tr, message } from "../../lib/i18n";
import { choosePlaylistTrack, libraryData } from "../../lib/tauri";
import type { LibrarySummary, MissingPage } from "../../lib/types";
import { Button, Dialog, DialogActions } from "../ui";

type Props = {
  library: LibrarySummary;
  disabled: boolean;
  onComplete: (saved: string, count: number) => void;
};

export function MissingTracks({ library, disabled, onComplete }: Props) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        className="missing-launch"
        variant="text"
        disabled={disabled}
        onClick={() => setOpen(true)}
      >
        <FileSearch size={16} aria-hidden />
        {tr("Check for missing tracks")}
      </Button>
      {open && (
        <Review
          library={library}
          disabled={disabled}
          onComplete={onComplete}
          close={() => setOpen(false)}
        />
      )}
    </>
  );
}

function Review({
  library,
  disabled,
  onComplete,
  close,
}: Props & { close: () => void }) {
  const [page, setPage] = useState<MissingPage | null>(null);
  const [cursors, setCursors] = useState<(string | null)[]>([null]);
  const [selected, setSelected] = useState(new Map<string, string>());
  const [busy, setBusy] = useState<"loading" | "choosing" | "saving" | null>(
    "loading",
  );
  const [error, setError] = useState<string | null>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const initialLibrary = useRef(library);
  const [attempt, setAttempt] = useState(0);
  const cursor = cursors[cursors.length - 1];
  useEffect(() => {
    let alive = true;
    void libraryData
      .missing(initialLibrary.current, cursor)
      .then((result) => {
        if (alive) setPage(result);
      })
      .catch((err: unknown) => {
        if (alive) setError(errorText(err));
      })
      .finally(() => {
        if (alive) setBusy(null);
      });
    return () => {
      alive = false;
    };
  }, [cursor, attempt]);
  function load(next: (string | null)[]) {
    setPage(null);
    setError(null);
    setBusy("loading");
    setCursors(next);
    setAttempt((n) => n + 1);
  }
  function select(from: string, to: string | null) {
    const next = new Map(selected);
    if (!to || selected.get(from) === to) next.delete(from);
    else next.set(from, to);
    setSelected(next);
    setError(null);
  }
  async function browse(from: string) {
    setBusy("choosing");
    try {
      const item = await choosePlaylistTrack();
      if (item && selected.get(from) !== item.path) select(from, item.path);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }
  async function save() {
    setBusy("saving");
    setError(null);
    try {
      const path = await libraryData.reconnect(
        library,
        Array.from(selected, ([from, to]) => ({ from, to })),
      );
      onComplete(path, selected.size);
      close();
    } catch (e) {
      setError(errorText(e));
      setBusy(null);
    }
  }
  const duplicate = new Set(selected.values()).size !== selected.size;
  const paging = page && (page.more || cursors.length > 1);
  return (
    <Dialog
      ariaLabelledBy="missing-title"
      initialFocusRef={title}
      className="small-dialog missing-review"
      step={page ? cursors.length : "loading"}
      dismissible={busy !== "saving"}
      onClose={close}
    >
      <h2 id="missing-title" ref={title} tabIndex={-1}>
        {tr("Missing tracks")}
      </h2>
      {busy === "loading" && <span role="status">{tr("Loading…")}</span>}
      {page?.tracks.length === 0 && (
        <p role="status">{tr("No missing tracks found.")}</p>
      )}
      {page && page.tracks.length > 0 && (
        <div data-dialog-content className="missing-list">
          {page.tracks.map(({ path, candidates }) => {
            const choice = selected.get(path);
            const options =
              choice && !candidates.includes(choice)
                ? [...candidates, choice]
                : candidates;
            return (
              <div role="group" aria-label={path} key={path}>
                <div className="missing-heading">
                  <strong>{path}</strong>
                  <Button
                    variant="text"
                    disabled={!!busy}
                    aria-label={message("Choose a file for {0}", path)}
                    onClick={() => void browse(path)}
                  >
                    <FolderOpen size={15} aria-hidden />
                    {tr("Choose file…")}
                  </Button>
                </div>
                {options.map((to) => (
                  <Button
                    className="missing-choice"
                    key={to}
                    aria-pressed={choice === to}
                    disabled={!!busy}
                    variant="text"
                    onClick={() => select(path, to)}
                  >
                    <Check size={15} aria-hidden />
                    <span>{to}</span>
                  </Button>
                ))}
              </div>
            );
          })}
        </div>
      )}
      {(error || duplicate) && (
        <p role="alert" className="inline-error">
          {error ?? tr("Each file can only be selected once.")}
        </p>
      )}
      <DialogActions>
        {!page && error && (
          <Button onClick={() => load(cursors)}>{tr("Try again")}</Button>
        )}
        {paging && !selected.size && (
          <>
            <Button
              variant="text"
              disabled={!!busy || cursors.length <= 1}
              onClick={() => load(cursors.slice(0, -1))}
            >
              {tr("Previous")}
            </Button>
            <Button
              variant="text"
              disabled={!!busy || !page.more}
              onClick={() =>
                load([...cursors, page.tracks[page.tracks.length - 1].path])
              }
            >
              {tr("Next")}
            </Button>
          </>
        )}
        {selected.size > 0 && (
          <Button
            variant="text"
            disabled={!!busy}
            onClick={() => {
              setSelected(new Map());
              setError(null);
            }}
          >
            {tr("Clear selection")}
          </Button>
        )}
        <Button disabled={busy === "saving"} onClick={close}>
          {tr(selected.size ? "Cancel" : "Close")}
        </Button>
        {!!page?.tracks.length && (
          <Button
            variant="primary"
            disabled={disabled || !!busy || duplicate || !selected.size}
            onClick={() => void save()}
          >
            {busy === "saving"
              ? tr("Reconnecting…")
              : message("Reconnect ({0})", selected.size)}
          </Button>
        )}
      </DialogActions>
    </Dialog>
  );
}

function errorText(cause: unknown) {
  return cause instanceof Error
    ? cause.message
    : tr("Could not access library data.");
}
