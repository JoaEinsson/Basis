import { useEffect, useRef, useState } from "react";
import { Archive, ArchiveRestore, ListChecks, RefreshCw } from "lucide-react";
import { libraryData, rebuildLibrary } from "../../lib/tauri";
import { message, tr } from "../../lib/i18n";
import type {
  BackupPreview,
  IntegrityReport,
  LibrarySummary,
} from "../../lib/types";
import { Button, Dialog, DialogActions } from "../ui";
import { displayPath } from "../library/RecentFolders";
import { MissingTracks } from "./MissingTracks";

const activity = {
  check: "Checking library…",
  rebuild: "Rebuilding index…",
  backup: "Creating backup…",
  select: "Choosing backup…",
  restore: "Restoring backup…",
};

type Action = keyof typeof activity;
type Result =
  | { report: IntegrityReport }
  | { path: string; restored: boolean; reconnected?: number }
  | { error: string };

export function LibraryData({
  library,
  disabled,
}: {
  library: LibrarySummary;
  disabled: boolean;
}) {
  const [busy, setBusy] = useState<Action | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [preview, setPreview] = useState<BackupPreview | null>(null);
  const blocked = disabled || !!busy;
  const outcome = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (result) outcome.current?.scrollIntoView?.({ block: "nearest" });
  }, [result]);

  async function run(action: Action) {
    if (blocked) return;
    setBusy(action);
    try {
      switch (action) {
        case "check":
          setResult({ report: await libraryData.check() });
          break;
        case "rebuild":
          await rebuildLibrary();
          setResult(null);
          break;
        case "select":
          setPreview(await libraryData.select(library));
          break;
        case "backup":
        case "restore": {
          const restored = action === "restore";
          if (restored && !preview) return;
          const path =
            restored && preview
              ? await libraryData.restore(preview.token, true)
              : await libraryData.backup(library);
          if (path) setResult({ path, restored });
          break;
        }
      }
    } catch (cause) {
      setResult({
        error:
          cause instanceof Error
            ? cause.message
            : tr("Could not access library data."),
      });
    } finally {
      if (action === "restore") setPreview(null);
      setBusy(null);
    }
  }

  function cancel() {
    if (!preview || busy) return;
    setPreview(null);
    void libraryData.restore(preview.token, false).catch(() => {});
  }

  return (
    <section
      className="settings-section library-data"
      aria-labelledby="library-data-title"
    >
      <h2 id="library-data-title">{tr("Maintenance")}</h2>
      <div className="library-tools">
        <Button disabled={blocked} onClick={() => void run("check")}>
          <ListChecks size={16} aria-hidden />
          {tr("Check integrity")}
        </Button>
        <Button disabled={blocked} onClick={() => void run("rebuild")}>
          <RefreshCw size={15} aria-hidden />
          {tr("Rebuild index")}
        </Button>
      </div>
      <MissingTracks
        library={library}
        disabled={blocked}
        onComplete={(path, reconnected) =>
          setResult({ path, restored: false, reconnected })
        }
      />
      <h2>{tr("Backup and restore")}</h2>
      <div className="library-tools">
        <Button disabled={blocked} onClick={() => void run("backup")}>
          <Archive size={15} aria-hidden />
          {tr("Create backup…")}
        </Button>
        <Button disabled={blocked} onClick={() => void run("select")}>
          <ArchiveRestore size={15} aria-hidden />
          {tr("Restore backup…")}
        </Button>
      </div>
      {busy && !preview ? (
        <span role="status">{tr(activity[busy])}</span>
      ) : (
        result &&
        !busy && (
          <div ref={outcome} className="library-result">
            <Outcome result={result} />
          </div>
        )
      )}
      {preview && (
        <Dialog
          ariaLabelledBy="restore-backup-title"
          className="small-dialog library-restore"
          dismissible={!busy}
          onClose={cancel}
        >
          <h2 id="restore-backup-title">{tr("Restore library data?")}</h2>
          <dl>
            <dt>{tr("Backup")}</dt>
            <dd>{displayPath(preview.path)}</dd>
            <dt>{tr("Music folder")}</dt>
            <dd>{displayPath(library.rootPath)}</dd>
          </dl>
          <p>
            {tr(
              "This replaces playlists, edits, history and settings. The current data will be saved separately. Audio files stay unchanged.",
            )}
          </p>
          <DialogActions>
            <Button disabled={!!busy} onClick={cancel}>
              {tr("Cancel")}
            </Button>
            <Button
              variant="destructive"
              disabled={blocked}
              onClick={() => void run("restore")}
            >
              {busy ? tr(activity.restore) : tr("Restore")}
            </Button>
          </DialogActions>
        </Dialog>
      )}
    </section>
  );
}

function Outcome({ result }: { result: Result }) {
  if ("error" in result)
    return (
      <p className="inline-error" role="alert">
        {result.error}
      </p>
    );
  if ("path" in result)
    return (
      <div role="status">
        <strong>
          {result.reconnected
            ? message(
                "Reconnected · {0}. Previous data saved in",
                result.reconnected,
              )
            : tr(
                result.restored
                  ? "Restored. Previous data saved in"
                  : "Backup saved in",
              )}
        </strong>
        <div>{displayPath(result.path)}</div>
      </div>
    );
  const { files, issues, scanFailures } = result.report;
  return (
    <div role="status">
      <strong>
        {issues.length
          ? tr("Files to review")
          : message("No issues found in {0} data files.", files)}
      </strong>
      {scanFailures > 0 && (
        <div>{message("Unreadable tracks · {0}", scanFailures)}</div>
      )}
      {!!issues.length && (
        <ul>
          {issues.map((issue, index) => (
            <li key={index}>{issue}</li>
          ))}
        </ul>
      )}
    </div>
  );
}
