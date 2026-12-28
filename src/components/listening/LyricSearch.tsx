import { tr } from "../../lib/i18n";
import { useEffect, useRef, useState } from "react";
import { findLocalLyrics, previewLyrics } from "../../lib/tauri";
import type { LyricHit } from "../../lib/bindings";
import { Button, Toggle } from "../ui";

export function LyricSearch({
  query,
  play,
}: {
  query: string;
  play: (id: string) => void;
}) {
  const generation = useRef(0);
  const [embedded, setEmbedded] = useState(false);
  const [hits, setHits] = useState<LyricHit[]>([]);
  const [status, setStatus] = useState<"idle" | "running" | "more" | "done">(
    "idle",
  );
  const cursor = useRef<string | null>(null);
  const [error, setError] = useState("");
  useEffect(
    () => () => {
      generation.current++;
    },
    [],
  );
  async function run() {
    const id = ++generation.current;
    setStatus("running");
    setError("");
    setHits([]);
    const matches: LyricHit[] = [];
    try {
      do {
        const page = await findLocalLyrics(query, cursor.current, embedded);
        if (id !== generation.current) return;
        cursor.current = page.cursor;
        matches.push(...page.items);
        if (page.items.length) setHits(matches.slice());
      } while (cursor.current && matches.length < 40);
      setStatus(cursor.current ? "more" : "done");
    } catch (e) {
      if (id === generation.current) {
        setError(e instanceof Error ? e.message : String(e));
        setStatus("idle");
      }
    }
  }
  return (
    <details className="metadata-lookup">
      <summary>{tr("Search saved lyrics")}</summary>
      <div className="metadata-tools">
        <Toggle
          checked={embedded}
          disabled={status === "running"}
          onChange={(e) => {
            setEmbedded(e.target.checked);
            cursor.current = null;
            setStatus("idle");
            setHits([]);
          }}
        >
          {tr("Include embedded lyrics")}
        </Toggle>
        {status === "running" ? (
          <Button
            onClick={() => {
              generation.current++;
              setStatus(cursor.current ? "more" : "idle");
            }}
          >
            {tr("Stop search")}
          </Button>
        ) : (
          <Button onClick={() => void run()}>
            {status === "more" ? tr("More matches") : tr("Search lyrics")}
          </Button>
        )}
      </div>
      {error && <p role="alert">{error}</p>}
      {status === "done" && !hits.length && (
        <p role="status">{tr("No more matches")}</p>
      )}
      <div className="lyrics-candidates">
        {hits.map((hit) => (
          <button key={hit.id} onClick={() => play(hit.id)}>
            <strong>
              {hit.title} · {hit.artist}
            </strong>
            <span>{hit.excerpt}</span>
          </button>
        ))}
      </div>
    </details>
  );
}

export function LyricPreview({ id }: { id: number }) {
  const [preview, setPreview] = useState("");
  const [busy, setBusy] = useState(false);
  async function show() {
    if (preview) {
      setPreview("");
      return;
    }
    setBusy(true);
    try {
      const doc = await previewLyrics(id);
      setPreview(
        doc.instrumental
          ? tr("Instrumental")
          : doc.lines.length
            ? doc.lines
                .slice(0, 6)
                .map((l) => l.text)
                .join("\n")
                .slice(0, 500)
            : doc.plainText?.slice(0, 500) || tr("No preview"),
      );
    } catch {
      setPreview(tr("Preview unavailable"));
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <Button
        variant="text"
        size="compact"
        disabled={busy}
        onClick={() => void show()}
      >
        {preview ? tr("Hide preview") : tr("Preview")}
      </Button>
      {preview && <p className="lyrics-preview">{preview}</p>}
    </>
  );
}
