import { useEffect, useMemo, useState, useRef } from "react";
import { Plus, Pencil, Trash2, Undo2 } from "lucide-react";
import { useLibraryContext } from "../shell/LibraryContext";
import { Button, Dialog, TextInput } from "../ui";
import { fieldApi } from "../../lib/tauri";
import { tr, message } from "../../lib/i18n";
import { displayValue } from "../../lib/customFields";
import type {
  Details,
  FieldAction,
  FieldInfo,
  FieldKind,
  FieldSheet,
  FieldValue,
} from "../../lib/bindings";

const kinds = {
  text: "Text",
  number: "Number",
  date: "Date",
  list: "List",
  boolean: "Yes / No",
} as const;
type Draft = {
  mode: "create" | "assign" | "update" | "remove";
  info?: FieldInfo;
  name: string;
  kind: FieldKind;
  raw: string;
  mixed: boolean;
};

function parsed({ kind, raw }: Draft): FieldValue {
  if (!raw.trim()) return null;
  if (kind === "boolean") return raw === "yes";
  if (kind === "number") return Number(raw);
  if (kind === "list")
    return raw
      .split(";")
      .map((v) => v.trim())
      .filter(Boolean);
  return raw.trim();
}
function valid(v: FieldValue) {
  if (Array.isArray(v))
    return (
      v.length > 0 &&
      v.length <= 64 &&
      new Set(v.map((s) => s.toLowerCase())).size === v.length
    );
  return typeof v !== "number" || Number.isFinite(v);
}
function current(sheet: FieldSheet, id: string) {
  const values = sheet.values.map((row) => row[id] ?? null);
  const mixed = values.some(
    (v) => JSON.stringify(v) !== JSON.stringify(values[0]),
  );
  const v = values[0];
  const raw =
    mixed || v == null
      ? ""
      : typeof v === "boolean"
        ? v
          ? "yes"
          : "no"
        : displayValue(v);
  return { mixed, raw, label: mixed ? tr("Mixed values") : displayValue(v) };
}

export function PersonalFields({
  rows,
  back,
}: {
  rows: Details[];
  back: () => void;
}) {
  const { library } = useLibraryContext();
  const ids = useMemo(() => rows.map((row) => row.id), [rows]);
  const [sheet, setSheet] = useState<FieldSheet>();
  const [draft, setDraft] = useState<Draft>();
  const [review, setReview] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [page, setPage] = useState(0);
  const [undo, setUndo] = useState(false);
  const [retry, setRetry] = useState(0);
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    let active = true;
    void fieldApi
      .read(ids)
      .then((s) => {
        if (active) setSheet(s);
      })
      .catch((e) => {
        if (active) setError(String(e.message ?? e));
      });
    return () => {
      active = false;
    };
  }, [ids, retry]);
  useEffect(() => {
    title.current?.focus();
  }, [draft?.mode, review, undo]);
  const def = draft?.info?.definition;
  const destructive =
    draft &&
    (draft.mode === "remove" ||
      (draft.mode === "update" && def?.kind !== draft.kind));
  const blocked =
    destructive && !!(draft.info?.playlists.length || draft.info?.views.length);
  const val = draft ? parsed(draft) : null;
  const before = draft?.info?.id;
  const changes =
    sheet?.values.flatMap((v, i) => {
      const old = before ? (v[before] ?? null) : null;
      return JSON.stringify(old) !== JSON.stringify(val) ? [{ old, i }] : [];
    }) ?? [];
  const duplicate = sheet?.fields.some(
    (f) =>
      f.id !== before &&
      f.definition.name.toLowerCase() === draft?.name.trim().toLowerCase(),
  );
  const canReview =
    !!draft &&
    !blocked &&
    !duplicate &&
    !!draft.name.trim() &&
    valid(val) &&
    (draft.mode === "assign"
      ? !draft.mixed && !!changes.length
      : draft.mode !== "update" ||
        draft.name.trim() !== def?.name ||
        draft.kind !== def.kind);
  function reset() {
    setDraft(undefined);
    setReview(false);
    setUndo(false);
    setPage(0);
    setError("");
  }
  function cancel() {
    if (busy) return;
    if (review) {
      setReview(false);
      return;
    }
    if (draft || undo) reset();
    else back();
  }
  async function apply() {
    if (!library || !sheet || busy) return;
    let action: FieldAction;
    if (undo) action = { action: "undo" };
    else if (draft && canReview) {
      const definition = { name: draft.name.trim(), kind: draft.kind };
      switch (draft.mode) {
        case "create":
          action = { action: "create", definition, value: val };
          break;
        case "assign":
          action = { action: "assign", id: draft.info!.id, value: val };
          break;
        case "update":
          action = { action: "update", id: draft.info!.id, definition };
          break;
        case "remove":
          action = { action: "remove", id: draft.info!.id };
          break;
      }
    } else return;
    setBusy(true);
    setError("");
    try {
      setSheet(await fieldApi.apply(library, ids, sheet.revision, action));
      reset();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }
  const heading = undo
    ? message("Undo changes to {0}?", sheet?.undo ?? "")
    : review
      ? tr("Review changes")
      : draft?.mode === "create"
        ? tr("New field")
        : draft?.mode === "update"
          ? tr("Edit field")
          : draft?.mode === "remove"
            ? tr("Delete field")
            : (draft?.name ?? tr("Custom fields"));
  return (
    <Dialog
      className="metadata-editor personal-fields"
      origin="center"
      ariaLabelledBy="personal-title"
      step={
        !sheet
          ? "loading"
          : undo
            ? "undo"
            : review
              ? `review-${page}`
              : (draft?.mode ?? "list")
      }
      onClose={cancel}
      initialFocusRef={title}
      dismissible={!busy}
    >
      <h2 id="personal-title" ref={title} tabIndex={-1}>
        {heading}
      </h2>
      <fieldset data-dialog-content className="metadata-body" disabled={busy}>
        {sheet && !draft && !undo && (
          <>
            <div className="personal-heading">
              <span>
                {rows.length === 1
                  ? rows[0].path
                  : message("{0} tracks", rows.length)}
              </span>
              <Button
                size="compact"
                onClick={() =>
                  setDraft({
                    mode: "create",
                    kind: "text",
                    name: "",
                    raw: "",
                    mixed: false,
                  })
                }
              >
                <Plus size={15} aria-hidden />
                {tr("New field")}
              </Button>
            </div>
            {sheet.fields.map((info) => {
              const { name, kind } = info.definition;
              const { raw, mixed, label } = current(sheet, info.id);
              function start(mode: Draft["mode"]) {
                setDraft({
                  mode,
                  kind,
                  name,
                  raw: mode === "assign" ? raw : "",
                  mixed,
                  info,
                });
              }
              return (
                <div className="personal-row" key={info.id}>
                  <button
                    type="button"
                    className="personal-value"
                    onClick={() => start("assign")}
                  >
                    <strong>{name}</strong>
                    <span>{label}</span>
                  </button>
                  <Button
                    variant="text"
                    size="compact"
                    aria-label={message("Edit field {0}", name)}
                    title={tr("Edit field")}
                    onClick={() => start("update")}
                  >
                    <Pencil size={15} aria-hidden />
                  </Button>
                  <Button
                    variant="text"
                    size="compact"
                    aria-label={message("Delete field {0}", name)}
                    title={tr("Delete field")}
                    onClick={() => start("remove")}
                  >
                    <Trash2 size={15} aria-hidden />
                  </Button>
                </div>
              );
            })}
          </>
        )}
        {!sheet && !error && <p role="status">{tr("Loading…")}</p>}
        {draft && (
          <>
            {!review &&
              (draft.mode === "update" || draft.mode === "create") && (
                <div className="metadata-fields">
                  <label>
                    {tr("Name")}
                    <TextInput
                      value={draft.name}
                      maxLength={128}
                      onChange={(e) =>
                        setDraft({ ...draft, name: e.target.value })
                      }
                    />
                  </label>
                  <label>
                    {tr("Type")}
                    <select
                      className="ui-input"
                      value={draft.kind}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          kind: e.target.value as FieldKind,
                          raw: "",
                        })
                      }
                    >
                      {Object.entries(kinds).map(([k, v]) => (
                        <option value={k} key={k}>
                          {tr(v)}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>
              )}
            {duplicate && (
              <p role="alert">{tr("A field with this name already exists.")}</p>
            )}
            {!review &&
              (draft.mode === "assign" || draft.mode === "create") && (
                <div className="metadata-fields">
                  <div>
                    <label>
                      {tr("Value")}
                      {draft.kind === "boolean" ? (
                        <select
                          className="ui-input"
                          value={draft.mixed ? "mixed" : draft.raw}
                          onChange={(e) =>
                            setDraft({
                              ...draft,
                              raw: e.target.value,
                              mixed: false,
                            })
                          }
                        >
                          {draft.mixed && (
                            <option disabled value="mixed">
                              {tr("Mixed values")}
                            </option>
                          )}
                          <option value="">{tr("Not set")}</option>
                          <option value="yes">{tr("Yes")}</option>
                          <option value="no">{tr("No")}</option>
                        </select>
                      ) : (
                        <TextInput
                          type={
                            draft.kind === "number"
                              ? "number"
                              : draft.kind === "date"
                                ? "date"
                                : "text"
                          }
                          step={draft.kind === "number" ? "any" : undefined}
                          placeholder={
                            draft.mixed
                              ? tr("Mixed values")
                              : draft.kind === "list"
                                ? tr("Separate with ;")
                                : undefined
                          }
                          value={draft.raw}
                          onChange={(e) =>
                            setDraft({
                              ...draft,
                              raw: e.target.value,
                              mixed: false,
                            })
                          }
                        />
                      )}
                    </label>
                    {draft.mode === "assign" && (draft.raw || draft.mixed) && (
                      <Button
                        size="compact"
                        variant="text"
                        onClick={() =>
                          setDraft({ ...draft, raw: "", mixed: false })
                        }
                      >
                        {tr("Clear")}
                      </Button>
                    )}
                  </div>
                </div>
              )}
            {!valid(val) && (
              <p role="alert">{tr("Check for repeated or invalid values.")}</p>
            )}
            {review && (
              <p>
                <strong>
                  {def && draft.mode === "update" ? def.name + " → " : ""}
                  {draft.name.trim()}
                </strong>{" "}
                · {tr(kinds[draft.kind])}
              </p>
            )}
            {review && (draft.mode === "create" || draft.mode === "assign") && (
              <>
                {changes.slice(page * 10, page * 10 + 10).map(({ i, old }) => (
                  <div className="personal-diff" key={rows[i].id}>
                    <span>{rows[i].path}</span>
                    <del>{displayValue(old)}</del>
                    <strong>{displayValue(val)}</strong>
                  </div>
                ))}
                {changes.length > 10 && (
                  <div className="ui-dialog-actions">
                    <Button disabled={!page} onClick={() => setPage(page - 1)}>
                      {tr("Previous")}
                    </Button>
                    {page + 1} / {Math.ceil(changes.length / 10)}
                    <Button
                      disabled={(page + 1) * 10 >= changes.length}
                      onClick={() => setPage(page + 1)}
                    >
                      {tr("Next")}
                    </Button>
                  </div>
                )}
              </>
            )}
            {destructive && draft.info && (
              <>
                {!review && <strong>{draft.name}</strong>}
                {!!draft.info.views.length && (
                  <p>
                    {tr("Views")} · {draft.info.views.join(", ")}
                  </p>
                )}
                {!!draft.info.playlists.length && (
                  <p>
                    {tr("Playlists")} · {draft.info.playlists.join(", ")}
                  </p>
                )}
                {blocked ? (
                  <p role="alert">
                    {tr(
                      "Remove the field from saved views and playlists first.",
                    )}
                  </p>
                ) : (
                  draft.info.used > 0 && (
                    <p>
                      {message(
                        "Values will be cleared on {0} tracks.",
                        draft.info.used,
                      )}
                    </p>
                  )
                )}
              </>
            )}
          </>
        )}
        {error && (
          <p role="alert" className="inline-error">
            {error}
          </p>
        )}
      </fieldset>
      <div className="ui-dialog-actions">
        {sheet?.undo && !draft && !undo && (
          <Button variant="text" onClick={() => setUndo(true)}>
            <Undo2 size={16} aria-hidden />
            {tr("Undo")}
          </Button>
        )}
        <Button disabled={busy} variant="text" onClick={cancel}>
          {review || (!draft && !undo) ? tr("Back") : tr("Cancel")}
        </Button>
        {!sheet && error && (
          <Button
            onClick={() => {
              setError("");
              setRetry(retry + 1);
            }}
          >
            {tr("Retry")}
          </Button>
        )}
        {draft && !review && !blocked && (
          <Button
            variant="primary"
            disabled={!canReview}
            onClick={() => {
              setPage(0);
              setReview(true);
            }}
          >
            {tr("Review")}
          </Button>
        )}
        {(review || undo) && (
          <Button
            disabled={busy}
            variant={destructive ? "destructive" : "primary"}
            onClick={() => void apply()}
          >
            {undo
              ? tr("Undo")
              : draft?.mode === "remove"
                ? tr("Delete")
                : tr("Save changes")}
          </Button>
        )}
      </div>
    </Dialog>
  );
}
