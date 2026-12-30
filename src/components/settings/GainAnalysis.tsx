import { useEffect, useRef, useState } from "react";
import type {
  GainAction,
  GainProgress,
  LibrarySummary,
} from "../../lib/bindings";
import { tr, message } from "../../lib/i18n";
import { playerAnalyzeGain } from "../../lib/tauri";
import { Button } from "../ui";

export function GainAnalysis({ library }: { library: LibrarySummary }) {
  const { libraryId, rootInstanceHash, status, trackCount } = library;
  const [progress, setProgress] = useState<GainProgress>();
  const [error, setError] = useState(false);
  const [busy, setBusy] = useState(false);
  const request = useRef(0);
  const [action, setAction] = useState<{ kind: GainAction }>({
    kind: "status",
  });
  useEffect(() => {
    const id = ++request.current;
    let timer: number | undefined;
    async function send(kind: GainAction) {
      try {
        const result = await playerAnalyzeGain(
          libraryId,
          rootInstanceHash,
          kind,
        );
        if (request.current !== id) return;
        setProgress(result);
        setError(result.error);
        if (result.running)
          timer = window.setTimeout(() => void send("status"), 650);
      } catch {
        if (request.current === id) setError(true);
      } finally {
        if (request.current === id) setBusy(false);
      }
    }
    void send(action.kind);
    return () => {
      ++request.current;
      window.clearTimeout(timer);
    };
  }, [action, libraryId, rootInstanceHash]);
  const running = progress?.running;
  const empty = status === "ready" && !trackCount;
  return (
    <div className="gain-actions">
      {error ? (
        <span className="inline-error" role="alert">
          {tr("Volume analysis failed")}
        </span>
      ) : running ? (
        <>
          <progress
            aria-label={tr("Volume analysis")}
            max={progress.total || 1}
            value={progress.processed}
          />
          <span>
            {progress.processed} / {progress.total}
          </span>
        </>
      ) : (
        <span role="status">
          {empty
            ? tr("No tracks")
            : progress?.cancelled
              ? tr("Analysis cancelled")
              : progress?.failed
                ? message("Failed tracks: {0}", progress.failed)
                : progress?.total
                  ? progress.analyzed
                    ? message("Analyzed tracks: {0}", progress.analyzed)
                    : tr("Volume up to date")
                  : null}
        </span>
      )}
      <Button
        disabled={busy || (!running && (empty || status !== "ready"))}
        onClick={() => {
          setBusy(true);
          setAction({ kind: running ? "cancel" : "start" });
        }}
      >
        {running ? tr("Cancel") : tr("Analyze volume")}
      </Button>
    </div>
  );
}
