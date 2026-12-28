import { tr } from "../../lib/i18n";
import { useEffect, useRef, useState } from "react";
import type {
  Details,
  MetadataQuery,
  Suggestions,
  Suggestion,
  CoverPreview,
} from "../../lib/bindings";
import { fields, keys, patch, value, type Field } from "../../lib/metadata";
import { metadataApi } from "../../lib/tauri";
import { Button, TextInput } from "../ui";

type LookupResult = { row: Details; response?: Suggestions; error?: string };
function queryFor(row: Details): MetadataQuery {
  return {
    title: value(row, "title"),
    artist: value(row, "artist"),
    album: value(row, "album"),
    durationMs: row.durationMs,
  };
}
export function MetadataLookup({
  rows,
  onChange,
  onCover,
}: {
  rows: Details[];
  onChange: (updates: Details[]) => void;
  onCover: (image: CoverPreview) => void;
}) {
  const [results, setResults] = useState<LookupResult[]>([]);
  const [current, setCurrent] = useState(0);
  const [edition, setEdition] = useState(0);
  const [status, setStatus] = useState<"ready" | "running" | "paused" | "done">(
    "ready",
  );
  const [terms, setTerms] = useState(queryFor(rows[0]));
  const [selected, setSelected] = useState<Field[]>([]);
  const [coverBusy, setCoverBusy] = useState(false);
  const [message, setMessage] = useState("");
  const generation = useRef(0);
  const pause = useRef(false);
  const running = useRef(false);
  useEffect(
    () => () => {
      generation.current++;
    },
    [],
  );
  function select(i: number, n = 0) {
    setCurrent(i);
    setEdition(n);
    setSelected([]);
    setMessage("");
  }
  async function start(reload = false) {
    if (running.current) return;
    running.current = true;
    pause.current = false;
    const id = ++generation.current;
    const previous = status === "paused" ? results : [];
    if (!previous.length) {
      setResults([]);
      select(0);
    }
    setStatus("running");
    const out = previous.slice();
    for (const row of rows.slice(previous.length)) {
      let result: LookupResult = { row };
      try {
        result.response = await metadataApi.lookup(
          rows.length === 1 ? terms : queryFor(row),
          reload,
        );
      } catch (e) {
        result = { row, error: e instanceof Error ? e.message : String(e) };
      }
      if (id !== generation.current) return;
      out.push(result);
      setResults(out.slice());
      if (pause.current || result.error) break;
    }
    running.current = false;
    setStatus(out.length === rows.length ? "done" : "paused");
  }
  const item = results[current];
  const row = rows.find((r) => r.id === item?.row.id);
  const picks = item?.response?.items ?? [];
  const choice = picks[edition];
  const release = choice?.fields.releaseId;
  const changes =
    row && choice
      ? keys.filter(
          (k) => choice.fields[k] && choice.fields[k] !== value(row, k),
        )
      : [];
  function addMissing() {
    const populated: Details[] = [];
    for (const r of results) {
      const match = uniqueMatch(r.response?.items ?? []);
      const target = rows.find((t) => t.id === r.row.id);
      if (match && target) {
        const missing = keys.filter(
          (k) => match.fields[k] && !value(target, k),
        );
        if (missing.length)
          populated.push(
            patch(
              target,
              Object.fromEntries(missing.map((k) => [k, match.fields[k]])),
            ),
          );
      }
    }
    onChange(populated);
    setMessage(populated.length + tr(" tracks updated in draft"));
  }
  async function chooseCover() {
    if (!release || !row) return;
    setCoverBusy(true);
    setMessage("");
    const id = generation.current;
    try {
      const result = await metadataApi.lookupCover(release);
      if (id === generation.current) {
        onCover(result);
        setMessage(tr("Cover added to draft"));
      }
    } catch (e) {
      setMessage(e instanceof Error ? e.message : String(e));
    } finally {
      setCoverBusy(false);
    }
  }
  return (
    <details className="metadata-lookup">
      <summary>MusicBrainz</summary>
      {rows.length === 1 && (
        <div className="metadata-fields">
          {(["title", "artist", "album"] as const).map((k) => (
            <label key={k}>
              {fields[k]}
              <TextInput
                value={terms[k]}
                onChange={(e) => setTerms({ ...terms, [k]: e.target.value })}
              />
            </label>
          ))}
        </div>
      )}
      <div className="metadata-tools">
        {status === "running" ? (
          <Button
            onClick={() => {
              pause.current = true;
            }}
          >
            {tr("Pause")}
          </Button>
        ) : (
          <Button disabled={coverBusy} onClick={() => void start()}>
            {status === "paused"
              ? tr("Resume")
              : rows.length === 1
                ? tr("Search MusicBrainz")
                : tr("Search ") + rows.length + tr(" tracks on MusicBrainz")}
          </Button>
        )}
        {status === "done" && (
          <Button variant="text" onClick={() => void start(true)}>
            {tr("Refresh")}
          </Button>
        )}
        {(status === "running" || status === "paused") && (
          <Button
            onClick={() => {
              generation.current++;
              running.current = false;
              setStatus("ready");
              setResults([]);
              select(0);
            }}
          >
            {tr("Cancel search")}
          </Button>
        )}
        {status !== "ready" && (
          <span role="status">
            {results.length} / {rows.length}
          </span>
        )}
        {results.length > 1 && (
          <Button onClick={addMissing}>
            {tr("Fill blanks from unique matches")}
          </Button>
        )}
      </div>
      {results.length > 1 && (
        <select
          className="ui-input"
          aria-label={tr("Track results")}
          value={current}
          onChange={(e) => select(Number(e.target.value))}
        >
          {results.map(({ row, response }, i) => (
            <option key={row.id} value={i}>
              {row.path} · {response?.items.length ?? tr("Failed")}
            </option>
          ))}
        </select>
      )}
      {item?.error && <p role="alert">{item.error}</p>}
      {item?.response && !picks.length && (
        <p role="status">{tr("No matches")}</p>
      )}
      {choice && row && (
        <>
          <select
            className="ui-input"
            aria-label={tr("Recording and edition")}
            value={edition}
            onChange={(e) => select(current, Number(e.target.value))}
          >
            {picks.map((r, i) => (
              <option key={i} value={i}>
                {r.score}/100 · {r.fields.artist} — {r.fields.title} ·{" "}
                {r.edition} {r.fields.releaseId?.slice(0, 8)}
              </option>
            ))}
          </select>
          {item.response?.cached && <small>{tr("Cached result")}</small>}
          {changes.map((k) => (
            <label key={k} className="metadata-diff">
              <span>{fields[k]}</span>
              <del>{value(row, k) || "—"}</del>
              <strong>{choice.fields[k]}</strong>
              <input
                type="checkbox"
                checked={selected.includes(k)}
                onChange={(e) =>
                  setSelected(
                    e.target.checked
                      ? [...selected, k]
                      : selected.filter((f) => k !== f),
                  )
                }
              />
            </label>
          ))}
          <div className="metadata-tools">
            {changes.length ? (
              <>
                <Button onClick={() => setSelected(changes)}>
                  {tr("Select all")}
                </Button>
                <Button
                  onClick={() =>
                    setSelected(changes.filter((k) => !value(row, k)))
                  }
                >
                  {tr("Select blanks")}
                </Button>
                <Button
                  disabled={!selected.length}
                  onClick={() => {
                    onChange([
                      patch(
                        row,
                        Object.fromEntries(
                          selected.map((k) => [k, choice.fields[k]]),
                        ),
                      ),
                    ]);
                    setSelected([]);
                    setMessage(tr("Added to draft"));
                  }}
                >
                  {tr("Use selection")}
                </Button>
              </>
            ) : (
              <span>{tr("No changes")}</span>
            )}
            {release && (
              <Button disabled={coverBusy} onClick={() => void chooseCover()}>
                {rows.length === 1
                  ? tr("Get cover")
                  : tr("Use cover for selection")}
              </Button>
            )}
          </div>
        </>
      )}
      {message && <p role="status">{message}</p>}
    </details>
  );
}
export function uniqueMatch(picks: Suggestion[]) {
  const best = picks[0];
  return best?.score >= 85 && best.score > (picks[1]?.score ?? 0)
    ? best
    : undefined;
}
