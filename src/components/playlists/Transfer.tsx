import { useEffect, useState } from "react";
import { FileDown, FileUp, HardDrive, FolderOpen } from "lucide-react";
import { message, tr } from "../../lib/i18n";
import {
  copyPlaylist,
  exchangePlaylist,
  previewImport,
  finishImport,
} from "../../lib/tauri";
import type { CopyStatus, ImportPreview } from "../../lib/bindings";
import { Button, Dialog, DialogActions, SelectInput } from "../ui";

function problem(e: unknown) {
  return tr(e instanceof Error ? e.message : String(e));
}

export function ImportPlaylist({
  onImport,
  onError,
}: {
  onImport: (skipped: number) => Promise<void>;
  onError: (value: string | null) => void;
}) {
  const [preview, setPreview] = useState<ImportPreview>();
  const [index, select] = useState(0);
  const [busy, working] = useState(false);
  const choice = preview?.lists[index];
  async function open() {
    onError(null);
    working(true);
    try {
      const data = await previewImport();
      if (data) {
        select(0);
        setPreview(data);
      }
    } catch (e) {
      onError(problem(e));
    } finally {
      working(false);
    }
  }
  async function finish(accept: boolean) {
    if (!preview || !choice || busy) return;
    working(true);
    try {
      const id = await finishImport(preview.token, accept ? index : null);
      if (id) await onImport(choice.skipped);
    } catch (e) {
      onError(problem(e));
    } finally {
      working(false);
      setPreview(undefined);
    }
  }
  return (
    <>
      <Button disabled={busy} onClick={() => void open()}>
        <FileUp aria-hidden size={16} />
        {tr("Import Playlist")}
      </Button>
      {choice && preview && (
        <Dialog
          className="small-dialog"
          ariaLabel={tr("Import Playlist")}
          onClose={() => void finish(false)}
        >
          <h2>{tr("Import Playlist")}</h2>
          {preview.lists.length > 1 ? (
            <SelectInput
              aria-label={tr("Playlist")}
              value={index}
              onChange={(e) => select(Number(e.target.value))}
              disabled={busy}
            >
              {preview.lists.map((list, i) => (
                <option value={i} key={i}>
                  {list.name}
                </option>
              ))}
            </SelectInput>
          ) : (
            <strong className="transfer-path">{choice.name}</strong>
          )}
          <p role="status">
            {choice.matched
              ? message(
                  "{0} matched · {1} unavailable",
                  choice.matched,
                  choice.skipped,
                )
              : tr("No tracks found in this library")}
          </p>
          {choice.sample.map((path, i) => (
            <div className="transfer-path" title={path} key={i}>
              {path}
            </div>
          ))}
          <DialogActions>
            <Button
              disabled={busy}
              variant="text"
              onClick={() => void finish(false)}
            >
              {tr("Cancel")}
            </Button>
            <Button
              variant="primary"
              disabled={busy || !choice.matched}
              onClick={() => void finish(true)}
            >
              {tr("Import")}
            </Button>
          </DialogActions>
        </Dialog>
      )}
    </>
  );
}
export function ExportPlaylist({ id }: { id: string }) {
  const [open, show] = useState(false);
  const [copy, setCopy] = useState<CopyStatus | null>(null);
  const [busy, working] = useState(false);
  const [error, fail] = useState("");
  useEffect(() => {
    if (!open || !copy?.running) return;
    let active = true;
    const timer = setTimeout(
      () =>
        void copyPlaylist(id, "status")
          .then((result) => {
            if (active) setCopy(result);
          })
          .catch((e) => {
            if (active) {
              fail(problem(e));
              setCopy(null);
            }
          }),
      600,
    );
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [open, id, copy]);
  async function run(
    action: "status" | "start" | "cancel" | "reveal" | "export",
  ) {
    working(true);
    fail("");
    try {
      if (action === "export") {
        await exchangePlaylist(id);
        show(false);
      } else setCopy(await copyPlaylist(id, action));
    } catch (e) {
      fail(problem(e));
    } finally {
      working(false);
    }
  }
  return (
    <>
      <Button
        onClick={() => {
          show(true);
          void run("status");
        }}
      >
        <FileDown aria-hidden size={16} />
        {tr("Export Playlist")}
      </Button>
      {open && (
        <Dialog
          ariaLabel={tr("Export Playlist")}
          className="small-dialog"
          onClose={() => show(false)}
        >
          <h2>{tr("Export Playlist")}</h2>
          {copy?.running ? (
            <div role="status">
              <p>{message("Copying {0} of {1}", copy.done, copy.total)}</p>
              <progress
                max={copy.total || 1}
                value={copy.total ? copy.done : undefined}
              />
            </div>
          ) : (
            <>
              <div className="metadata-tools">
                <Button disabled={busy} onClick={() => void run("export")}>
                  <FileDown size={16} aria-hidden />
                  M3U8
                </Button>
                <Button
                  disabled={busy}
                  variant="primary"
                  onClick={() => void run("start")}
                >
                  <HardDrive size={16} aria-hidden />
                  {tr("Copy to device")}
                </Button>
              </div>
              {copy?.folder && (
                <Button
                  variant="text"
                  disabled={busy}
                  onClick={() => void run("reveal")}
                >
                  <FolderOpen size={16} aria-hidden />
                  {tr("Open copied playlist folder")}
                </Button>
              )}
            </>
          )}
          {(error || copy?.error) && (
            <p role="alert">{error || tr(copy?.error ?? "")}</p>
          )}
          <DialogActions>
            {copy?.running && (
              <Button disabled={busy} onClick={() => void run("cancel")}>
                {tr("Cancel copy")}
              </Button>
            )}
            <Button variant="text" onClick={() => show(false)}>
              {tr("Close")}
            </Button>
          </DialogActions>
        </Dialog>
      )}
    </>
  );
}
