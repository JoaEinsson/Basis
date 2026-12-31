import { ImagePlus, WandSparkles } from "lucide-react";
import { tr, message } from "../../lib/i18n";
import { MetadataLookup } from "./MetadataLookup";
import { PersonalFields } from "./PersonalFields";
import { Credits } from "./Credits";
import { useLibraryContext } from "../shell/LibraryContext";
import { FilenameTool } from "./FilenameTool";
import { useEffect, useState } from "react";
import type { Sheet, Details, CoverPreview } from "../../lib/bindings";
import {
  editorEvent,
  creditsEvent,
  keys,
  fields,
  patch,
  titleCase,
  splitGuests,
  value,
  changedFields,
  type Field,
} from "../../lib/metadata";
import { metadataApi } from "../../lib/tauri";
import { Button, Dialog, TextInput, TextArea } from "../ui";
import { ArtworkPlaceholder } from "./ArtworkPlaceholder";

export function MetadataEditor() {
  const [ids, setIds] = useState<string[]>([]);
  const [direct, setDirect] = useState(false);
  useEffect(() => {
    const open = (e: Event) => {
      setDirect(false);
      setIds((e as CustomEvent<string[]>).detail);
    };
    const show = (e: Event) => {
      setDirect(true);
      setIds([(e as CustomEvent<string>).detail]);
    };
    window.addEventListener(editorEvent, open);
    window.addEventListener(creditsEvent, show);
    return () => {
      window.removeEventListener(editorEvent, open);
      window.removeEventListener(creditsEvent, show);
    };
  }, []);
  return ids.length ? (
    <Editor
      key={ids.join() + direct}
      ids={ids}
      direct={direct}
      close={() => setIds([])}
    />
  ) : null;
}

function Editor({
  ids,
  close,
  direct,
}: {
  ids: string[];
  close: () => void;
  direct: boolean;
}) {
  const { library } = useLibraryContext();
  const [credits, setCredits] = useState(direct);
  const [sheet, setSheet] = useState<Sheet>();
  const [rows, setRows] = useState<Details[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [preview, setPreview] = useState<CoverPreview>();
  const [review, setReview] = useState(false);
  const [filesPage, setFilesPage] = useState(0);
  const [page, setPage] = useState(0);
  const [index, setIndex] = useState(-1);
  const [discard, setDiscard] = useState(false);
  const [personal, setPersonal] = useState(false);
  function load(s: Sheet) {
    setSheet(s);
    setRows(s.tracks);
    setReview(false);
    setPreview(undefined);
    setIndex(-1);
    setPage(0);
    setFilesPage(0);
  }
  useEffect(() => {
    let active = true;
    metadataApi
      .read(ids)
      .then((s) => {
        if (active) load(s);
      })
      .catch((e) => {
        if (active) setError(String(e.message ?? e));
      });
    return () => {
      active = false;
    };
  }, [ids]);
  const group = index < 0 ? rows : rows.slice(index, index + 1);
  const first = group[0];
  const diffs = rows.flatMap((row, i) => {
    const before = sheet!.tracks[i],
      changes = changedFields(before, row);
    return changes.length ? [{ before, row, changes, i }] : [];
  });
  const dirty = diffs.length > 0;
  // Only combine identical before/after pairs across the entire selection.
  // A per-track exception must keep its own path and undo action.
  const shared =
    review && rows.length > 1 && diffs.length === rows.length
      ? diffs[0].changes.filter((k) =>
          diffs.every(
            (d) =>
              d.changes.includes(k) &&
              d.before.changes[k] === diffs[0].before.changes[k] &&
              d.row.changes[k] === diffs[0].row.changes[k] &&
              value(d.before, k) === value(diffs[0].before, k) &&
              value(d.row, k) === value(diffs[0].row, k) &&
              (k !== "cover" ||
                d.before.artworkKey === diffs[0].before.artworkKey),
          ),
        )
      : [];
  const individual = review
    ? diffs
        .map((d) => ({
          ...d,
          changes: d.changes.filter((k) => !shared.includes(k)),
        }))
        .filter((d) => d.changes.length)
    : [];
  const reviewPage = Math.min(
    page,
    Math.max(0, Math.ceil(individual.length / 12) - 1),
  );
  function undoField(k: Field, only?: number) {
    if (!sheet) return;
    const next = rows.map((r, i) =>
      only === undefined || i === only
        ? patch(r, { [k]: sheet.tracks[i].changes[k] ?? null })
        : r,
    );
    setRows(next);
    if (!next.some((r, i) => changedFields(sheet.tracks[i], r).length))
      setReview(false);
  }
  function diffLine(before: Details, row: Details, k: Field, i?: number) {
    return (
      <div key={k} className="metadata-diff">
        <span>{fields[k]}</span>
        <del>{describe(before, k)}</del>
        <strong>{describe(row, k)}</strong>
        <Button
          size="compact"
          variant="text"
          aria-label={message(
            "Undo {0} for {1}",
            fields[k],
            i === undefined ? tr("All tracks") : row.path,
          )}
          onClick={() => undoField(k, i)}
        >
          {tr("Undo")}
        </Button>
      </div>
    );
  }
  function exit() {
    if (!busy) {
      if (dirty && !discard) setDiscard(true);
      else close();
    }
  }
  function transform(fn: (r: Details, i: number) => Details) {
    setRows((current) =>
      current.map((r, i) => (index < 0 || i === index ? fn(r, i) : r)),
    );
    setError("");
  }
  function change(k: Field, next: string | null) {
    transform((r) => patch(r, { [k]: next }));
  }
  function input(k: Field) {
    const v = value(first, k),
      mixed = group.some((r) => value(r, k) !== v);
    const props = {
      value: mixed ? "" : v,
      spellCheck: k === "comment",
      placeholder: mixed
        ? tr("Mixed values")
        : k === "date"
          ? "YYYY-MM-DD"
          : k === "genres" || k === "guests"
            ? tr("Separate with ;")
            : undefined,
      onChange: (
        e: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>,
      ) => change(k, e.target.value),
    };
    return (
      <div key={k}>
        <label>
          {fields[k]}
          {k === "comment" ? <TextArea {...props} /> : <TextInput {...props} />}
        </label>
        {group.some((r) => k in r.changes) && (
          <Button
            size="compact"
            variant="text"
            aria-label={tr("Restore ") + fields[k]}
            onClick={() => change(k, null)}
          >
            {tr("Restore")}
          </Button>
        )}
      </div>
    );
  }
  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }
  function save(undo: boolean) {
    if (!sheet) return;
    void run(async () => {
      const result = await metadataApi.save(rows, sheet.revision, undo);
      if (undo) load(result);
      else close();
    });
  }
  const cover = first?.changes.cover;
  if (credits && first)
    return (
      <Credits rows={group} back={direct ? close : () => setCredits(false)} />
    );
  if (personal)
    return <PersonalFields rows={group} back={() => setPersonal(false)} />;
  return (
    <Dialog
      ariaLabelledBy="metadata-title"
      step={
        !sheet
          ? "loading"
          : discard
            ? "discard"
            : review
              ? `review-${reviewPage}-${filesPage}`
              : index
      }
      origin="center"
      className="metadata-editor track-metadata-editor"
      onClose={exit}
      dismissible={!busy}
    >
      <h2 id="metadata-title">
        {discard
          ? tr("Discard changes?")
          : review
            ? tr("Review changes")
            : ids.length > 1
              ? message("Edit {0} tracks", ids.length)
              : tr("Edit details")}
      </h2>
      {discard ? (
        <div className="ui-dialog-actions">
          <Button onClick={() => setDiscard(false)}>
            {tr("Keep editing")}
          </Button>
          <Button variant="destructive" onClick={close}>
            {tr("Discard")}
          </Button>
        </div>
      ) : (
        <>
          {sheet && first ? (
            <div
              data-dialog-content
              key={review ? "review" : "edit"}
              className="metadata-scroll"
            >
              <fieldset className="metadata-body" disabled={busy}>
                {review ? (
                  <>
                    {shared.length > 0 && (
                      <section className="shared-changes">
                        <h3>{message("All {0} tracks", rows.length)}</h3>
                        {shared.map((k) =>
                          diffLine(diffs[0].before, diffs[0].row, k),
                        )}
                        <details>
                          <summary>{tr("Files to review")}</summary>
                          {rows
                            .slice(filesPage * 12, filesPage * 12 + 12)
                            .map((r) => (
                              <div key={r.id}>{r.path}</div>
                            ))}
                          {rows.length > 12 && (
                            <div className="metadata-tools">
                              <Button
                                variant="text"
                                disabled={!filesPage}
                                onClick={() => setFilesPage(filesPage - 1)}
                              >
                                {tr("Previous")}
                              </Button>
                              <span>
                                {filesPage + 1} / {Math.ceil(rows.length / 12)}
                              </span>
                              <Button
                                variant="text"
                                disabled={(filesPage + 1) * 12 >= rows.length}
                                onClick={() => setFilesPage(filesPage + 1)}
                              >
                                {tr("Next")}
                              </Button>
                            </div>
                          )}
                        </details>
                      </section>
                    )}
                    {individual
                      .slice(reviewPage * 12, reviewPage * 12 + 12)
                      .map(({ before, row, changes, i }) => (
                        <section key={row.id}>
                          <Button
                            variant="text"
                            onClick={() => {
                              setIndex(i);
                              setReview(false);
                            }}
                          >
                            {row.path}
                          </Button>
                          {changes.map((k) => diffLine(before, row, k, i))}
                        </section>
                      ))}
                    {individual.length > 12 && (
                      <div className="ui-dialog-actions">
                        <Button
                          disabled={!reviewPage}
                          onClick={() => setPage(reviewPage - 1)}
                        >
                          {tr("Previous")}
                        </Button>
                        {reviewPage + 1} / {Math.ceil(individual.length / 12)}
                        <Button
                          disabled={(reviewPage + 1) * 12 >= individual.length}
                          onClick={() => setPage(reviewPage + 1)}
                        >
                          {tr("Next")}
                        </Button>
                      </div>
                    )}
                  </>
                ) : (
                  <>
                    {rows.length > 1 ? (
                      <select
                        className="ui-input"
                        aria-label={tr("Edit selection")}
                        value={index}
                        onChange={(e) => setIndex(Number(e.target.value))}
                      >
                        <option value={-1}>{tr("All tracks")}</option>
                        {rows.map((r, i) => (
                          <option key={r.id} value={i}>
                            {r.path}
                          </option>
                        ))}
                      </select>
                    ) : (
                      <p>{first.path}</p>
                    )}

                    <div className="metadata-tools">
                      {preview && cover === preview.digest ? (
                        <img
                          width={72}
                          height={72}
                          src={preview.image}
                          alt={tr("Selected cover")}
                        />
                      ) : (
                        <ArtworkPlaceholder
                          title={value(first, "album")}
                          artworkKey={cover === "" ? null : first.artworkKey}
                          className="metadata-cover"
                          dimension={128}
                        />
                      )}
                      <Button
                        onClick={() =>
                          void run(async () => {
                            const result = await metadataApi.cover();
                            if (result) {
                              setPreview(result);
                              change("cover", result.digest);
                            }
                          })
                        }
                      >
                        <ImagePlus size={16} aria-hidden />
                        {tr("Choose cover")}
                      </Button>
                      <Button
                        variant="text"
                        onClick={() => change("cover", "")}
                      >
                        {tr("Remove cover")}
                      </Button>
                      {group.some((r) => "cover" in r.changes) && (
                        <Button
                          variant="text"
                          onClick={() => change("cover", null)}
                        >
                          {tr("Restore cover")}
                        </Button>
                      )}
                      <Button variant="text" onClick={() => setCredits(true)}>
                        {tr("Credits")}
                      </Button>
                      <Button variant="text" onClick={() => setPersonal(true)}>
                        {tr("Custom fields")}
                      </Button>
                    </div>
                    <div className="lookup-tools">
                      <MetadataLookup
                        key={index}
                        rows={group}
                        library={library}
                        onCover={(image) => {
                          setPreview(image);
                          change("cover", image.digest);
                        }}
                        onChange={(updates) => {
                          const byId = new Map(updates.map((r) => [r.id, r]));
                          transform((r) => byId.get(r.id) ?? r);
                        }}
                      />
                      <details className="batch-tools">
                        <summary>
                          <WandSparkles size={15} />
                          {tr("Tools")}
                        </summary>
                        <div className="metadata-tools">
                          <Button
                            size="compact"
                            onClick={() => transform(titleCase)}
                          >
                            {tr("Title case")}
                          </Button>
                          <Button
                            size="compact"
                            onClick={() => transform(splitGuests)}
                          >
                            {tr("Split featured artists")}
                          </Button>
                          {group.length > 1 && (
                            <Button
                              size="compact"
                              onClick={() =>
                                transform((r, i) =>
                                  patch(r, { track: String(i + 1) }),
                                )
                              }
                            >
                              {tr("Renumber tracks")}
                            </Button>
                          )}
                        </div>
                        <FilenameTool
                          key={index}
                          rows={group}
                          apply={(updates) =>
                            transform((row) => updates.get(row.id) ?? row)
                          }
                        />
                      </details>
                    </div>
                    <div className="metadata-fields">
                      {keys
                        .filter(
                          (k) =>
                            ![
                              "recordingId",
                              "releaseId",
                              "artistId",
                              "cover",
                            ].includes(k),
                        )
                        .map(input)}
                    </div>
                    <details>
                      <summary>{tr("MusicBrainz IDs")}</summary>
                      <div className="metadata-fields">
                        {keys.slice(11, 14).map(input)}
                      </div>
                    </details>
                    <Button
                      variant="text"
                      onClick={() => transform((r) => ({ ...r, changes: {} }))}
                    >
                      {tr("Restore file tags")}
                    </Button>
                  </>
                )}
              </fieldset>
            </div>
          ) : (
            !error && <p role="status">{tr("Reading tags…")}</p>
          )}
          {error && (
            <p role="alert" className="inline-error">
              {error}
            </p>
          )}
          <div className="ui-dialog-actions">
            {dirty && (
              <span className="draft-count">
                {message("{0} changed", diffs.length)}
              </span>
            )}
            {sheet?.canUndo && !dirty && (
              <Button disabled={busy} onClick={() => save(true)}>
                {tr("Undo last edit")}
              </Button>
            )}
            <Button
              variant="text"
              disabled={busy}
              onClick={review ? () => setReview(false) : exit}
            >
              {review ? tr("Back") : tr("Cancel")}
            </Button>
            <Button
              disabled={!dirty || busy}
              variant="primary"
              onClick={
                review
                  ? () => save(false)
                  : () => {
                      setPage(0);
                      setFilesPage(0);
                      setReview(true);
                    }
              }
            >
              {review ? tr("Save changes") : tr("Review")}
            </Button>
          </div>
        </>
      )}
    </Dialog>
  );
}

function describe(r: Details, k: Field) {
  if (k === "cover")
    return r.changes.cover === undefined
      ? tr("File cover")
      : r.changes.cover
        ? tr("Custom cover")
        : tr("No cover");
  return value(r, k) || "—";
}
