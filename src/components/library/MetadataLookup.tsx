import { Disc3, Search, AudioLines } from "lucide-react";
import { AlbumLookup } from "./AlbumLookup";
import { message as formatMessage, tr } from "../../lib/i18n";
import { useEffect, useRef, useState } from "react";
import type {
  Details,
  MetadataQuery,
  Suggestions,
  Suggestion,
  CoverPreview,
} from "../../lib/bindings";
import { fields, patch, value, type Field } from "../../lib/metadata";
import { acousticApi, metadataApi } from "../../lib/tauri";
import type { LibrarySummary } from "../../lib/types";
import { Button, TextInput, Toggle } from "../ui";

type LookupResult = { row: Details; response?: Suggestions; error?: string };
type Selection = { edition: number; excluded: Field[] };
const musicBrainzFields: Field[] = [
  "title",
  "artist",
  "album",
  "albumArtist",
  "date",
  "track",
  "disc",
  "recordingId",
  "releaseId",
  "artistId",
];

function differences(target: Details, suggestion: Suggestion) {
  return musicBrainzFields.filter((key) => {
    const next = suggestion.fields[key];
    return next?.trim() && next !== value(target, key);
  });
}

function applyFields(target: Details, source: Suggestion, selected: Field[]) {
  return patch(
    target,
    Object.fromEntries(selected.map((k) => [k, source.fields[k]])),
  );
}

function queryFor(row: Details): MetadataQuery {
  return {
    title: value(row, "title"),
    artist: value(row, "artist"),
    album: value(row, "album"),
    durationMs: row.durationMs,
  };
}
export function MetadataLookup({
  library,
  rows,
  onChange,
  onCover,
}: {
  library?: LibrarySummary | null;
  rows: Details[];
  onChange: (updates: Details[]) => void;
  onCover: (image: CoverPreview) => void;
}) {
  const [albumMode, setAlbumMode] = useState(false);
  const [byAudio, setByAudio] = useState(false);
  const [results, setResults] = useState<LookupResult[]>([]);
  const [current, setCurrent] = useState(0);
  const [selections, setSelections] = useState(new Map<string, Selection>());
  const [status, setStatus] = useState<"ready" | "running" | "paused" | "done">(
    "ready",
  );
  const [terms, setTerms] = useState(queryFor(rows[0]));
  const [replaceExisting, setReplaceExisting] = useState(false);
  const [coverBusy, setCoverBusy] = useState(false);
  const [message, setMessage] = useState("");
  const generation = useRef(0);
  const pause = useRef(false);
  const running = useRef(false);
  const fingerprint = useRef<string | null>(null);
  function stopFingerprint() {
    const id = fingerprint.current;
    fingerprint.current = null;
    if (id) void acousticApi.cancel(id).catch(() => {});
  }
  useEffect(
    () => () => {
      generation.current++;
      stopFingerprint();
    },
    [],
  );
  function select(i: number) {
    setCurrent(i);
    setMessage("");
  }
  async function start(reload = false, acoustic = false) {
    if (running.current || (acoustic && (!library || rows.length !== 1)))
      return;
    setByAudio(acoustic);
    running.current = true;
    pause.current = false;
    const id = ++generation.current;
    const previous = status === "paused" ? results : [];
    if (!previous.length) {
      setResults([]);
      setSelections(new Map());
      setReplaceExisting(false);
      select(0);
    }
    setStatus("running");
    const out = previous.slice();
    for (const row of rows.slice(previous.length)) {
      let result: LookupResult = { row };
      try {
        if (acoustic && library) {
          const requestId = crypto.randomUUID();
          fingerprint.current = requestId;
          result.response = await acousticApi.identify(
            library,
            row.id,
            row.path,
            requestId,
          );
        } else {
          result.response = await metadataApi.lookup(
            rows.length === 1 ? terms : queryFor(row),
            reload,
          );
        }
      } catch (e) {
        result = { row, error: e instanceof Error ? e.message : String(e) };
      }
      if (id !== generation.current) return;
      fingerprint.current = null;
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
  const { edition, excluded } = selections.get(item?.row.id) ?? {
    edition: 0,
    excluded: [],
  };
  function setSelection(next: Selection) {
    setSelections((previous) => new Map(previous).set(item.row.id, next));
    setMessage("");
  }
  const choice = picks[edition];
  const release = choice?.fields.releaseId;
  const changes = row && choice ? differences(row, choice) : [];
  function canFill(target: Details, original: Details, k: Field) {
    const currentValue = value(target, k);
    return (
      currentValue === value(original, k) && (replaceExisting || !currentValue)
    );
  }
  const eligible = row ? changes.filter((k) => canFill(row, item.row, k)) : [];
  const selected = eligible.filter((k) => !excluded.includes(k));
  const allSelected =
    eligible.length > 0 && selected.length === eligible.length;
  function useFields() {
    if (!row || !choice || !selected.length) return;
    onChange([applyFields(row, choice, selected)]);
    setMessage(tr("Added to draft"));
  }
  function prepareMatches() {
    const populated: Details[] = [];
    const byId = new Map(rows.map((r) => [r.id, r]));
    let skipped = 0;
    for (const r of results) {
      const match = uniqueMatch(r.response?.items ?? []);
      const target = byId.get(r.row.id);
      const selection = selections.get(r.row.id);
      if (
        !match ||
        !target ||
        selection?.edition ||
        (["recordingId", "releaseId"] as const).some(
          (key) =>
            value(target, key) && value(target, key) !== match.fields[key],
        ) ||
        (["title", "artist", "album"] as const).some(
          (key) => value(target, key) !== value(r.row, key),
        )
      ) {
        skipped++;
        continue;
      }
      const updates = differences(target, match).filter(
        (k) => canFill(target, r.row, k) && !selection?.excluded.includes(k),
      );
      if (updates.length) populated.push(applyFields(target, match, updates));
    }
    return { populated, skipped };
  }
  const prepared =
    rows.length > 1 && status === "done" ? prepareMatches() : null;
  function fillMatches() {
    if (!prepared) return;
    const { populated, skipped } = prepared;
    if (populated.length) onChange(populated);
    setMessage(
      !populated.length && !skipped
        ? tr("No changes")
        : formatMessage(
            "Updated: {0} · Skipped: {1}",
            populated.length,
            skipped,
          ),
    );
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
      <summary>
        <Search size={16} aria-hidden />
        MusicBrainz
      </summary>
      <div className="metadata-tools">
        <Button
          size="compact"
          variant={albumMode ? "text" : "default"}
          aria-pressed={!albumMode}
          onClick={() => setAlbumMode(false)}
        >
          {tr("Tracks")}
        </Button>
        <Button
          size="compact"
          variant={albumMode ? "default" : "text"}
          disabled={status === "running" || coverBusy}
          aria-pressed={albumMode}
          onClick={() => setAlbumMode(true)}
        >
          <Disc3 aria-hidden size={16} />
          {tr("Album editions")}
        </Button>
      </div>
      {albumMode ? (
        <AlbumLookup rows={rows} onChange={onChange} onCover={onCover} />
      ) : (
        <>
          {rows.length === 1 && (
            <div className="metadata-fields">
              {(["title", "artist", "album"] as const).map((k) => (
                <label key={k}>
                  {fields[k]}
                  <TextInput
                    value={terms[k]}
                    onChange={(e) =>
                      setTerms({ ...terms, [k]: e.target.value })
                    }
                  />
                </label>
              ))}
            </div>
          )}
          <div className="metadata-tools">
            {status === "running" ? (
              byAudio ? null : (
                <Button
                  onClick={() => {
                    pause.current = true;
                  }}
                >
                  {tr("Pause")}
                </Button>
              )
            ) : (
              <Button
                variant="primary"
                disabled={coverBusy}
                onClick={() => void start()}
              >
                {status === "paused"
                  ? tr("Resume")
                  : rows.length === 1
                    ? tr("Search MusicBrainz")
                    : tr("Search ") +
                      rows.length +
                      tr(" tracks on MusicBrainz")}
              </Button>
            )}
            {library && rows.length === 1 && status !== "running" && (
              <Button
                disabled={coverBusy}
                onClick={() => void start(false, true)}
              >
                <AudioLines size={16} aria-hidden />
                {tr("Identify with AcoustID")}
              </Button>
            )}
            {status === "done" && !byAudio && (
              <Button variant="text" onClick={() => void start(true)}>
                {tr("Refresh")}
              </Button>
            )}
            {(status === "running" || status === "paused") && (
              <Button
                onClick={() => {
                  generation.current++;
                  stopFingerprint();
                  running.current = false;
                  setStatus("ready");
                  setResults([]);
                  select(0);
                }}
              >
                {tr("Cancel search")}
              </Button>
            )}
            {byAudio && status === "running" && (
              <span role="status">{tr("Identifying…")}</span>
            )}
            {!byAudio && status !== "ready" && (
              <span role="status">
                {results.length} / {rows.length}
              </span>
            )}
          </div>
          {results.some((r) => r.response?.items.length) && (
            <div className="metadata-tools">
              <Toggle
                checked={replaceExisting}
                onChange={(event) => {
                  setReplaceExisting(event.target.checked);
                  setMessage("");
                }}
              >
                {tr("Replace existing values")}
              </Toggle>
              {rows.length > 1 && status === "done" && (
                <>
                  {!message && prepared && (
                    <span role="status">
                      {formatMessage(
                        "{0} ready · {1} skipped",
                        prepared.populated.length,
                        prepared.skipped,
                      )}
                    </span>
                  )}
                  <Button
                    disabled={!prepared?.populated.length}
                    onClick={fillMatches}
                  >
                    {tr("Autofill matched tracks")}
                  </Button>
                </>
              )}
              {rows.length > 1 && message && (
                <span role="status">{message}</span>
              )}
            </div>
          )}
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
                onChange={(e) =>
                  setSelection({
                    edition: Number(e.target.value),
                    excluded: [],
                  })
                }
              >
                {picks.map((r, i) => (
                  <option key={i} value={i}>
                    {r.score}/100 · {r.fields.artist} — {r.fields.title} ·{" "}
                    {r.edition}{" "}
                    {(byAudio
                      ? r.fields.recordingId
                      : r.fields.releaseId
                    )?.slice(0, 8)}
                  </option>
                ))}
              </select>

              {changes.map((k) => (
                <label key={k} className="metadata-diff">
                  <span>{fields[k]}</span>
                  {selected.includes(k) ? (
                    <del>{value(row, k) || "—"}</del>
                  ) : (
                    <span>{value(row, k) || "—"}</span>
                  )}
                  <strong>{choice.fields[k]}</strong>
                  <input
                    type="checkbox"
                    disabled={!eligible.includes(k)}
                    checked={selected.includes(k)}
                    onChange={(e) =>
                      setSelection({
                        edition,
                        excluded: e.target.checked
                          ? excluded.filter((f) => k !== f)
                          : [...excluded, k],
                      })
                    }
                  />
                </label>
              ))}
              <div className="metadata-tools">
                {changes.length ? (
                  <>
                    <Button
                      variant="text"
                      disabled={!eligible.length}
                      onClick={() =>
                        setSelection({
                          edition,
                          excluded: allSelected
                            ? changes
                            : excluded.filter((k) => !eligible.includes(k)),
                        })
                      }
                    >
                      {allSelected ? tr("Clear selection") : tr("Select all")}
                    </Button>
                    <Button
                      variant="primary"
                      disabled={!selected.length}
                      onClick={useFields}
                    >
                      {tr("Use selection")}
                    </Button>
                  </>
                ) : (
                  <span>{tr("No changes")}</span>
                )}
                {release && (
                  <Button
                    disabled={coverBusy}
                    onClick={() => void chooseCover()}
                  >
                    {rows.length === 1
                      ? tr("Get cover")
                      : tr("Use cover for selection")}
                  </Button>
                )}
              </div>
            </>
          )}
          {rows.length === 1 && message && <p role="status">{message}</p>}
        </>
      )}
    </details>
  );
}
export function uniqueMatch(picks: Suggestion[]) {
  const best = picks[0];
  return best?.score >= 85 && best.score > (picks[1]?.score ?? 0)
    ? best
    : undefined;
}
