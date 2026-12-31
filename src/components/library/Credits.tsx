import { useEffect, useRef, useState } from "react";
import { Check, Pencil, Plus, Search, Trash2, Undo2 } from "lucide-react";
import { useLibraryContext } from "../shell/LibraryContext";
import { Button, Dialog, TextInput } from "../ui";
import type {
  CreditSheet,
  Details,
  TrackCredit,
  Suggestion,
} from "../../lib/bindings";
import { creditApi, metadataApi } from "../../lib/tauri";
import { message, tr } from "../../lib/i18n";
import { value } from "../../lib/metadata";

const roles: Record<string, string> = {
  artist: "Artist",
  composer: "Composer",
  producer: "Producer",
  lyricist: "Lyricist",
  writer: "Writer",
  arranger: "Arranger",
  vocal: "Vocals",
  instrument: "Instrument",
  performer: "Performer",
  conductor: "Conductor",
  engineer: "Engineer",
  mix: "Mixing",
  mastering: "Mastering",
  remixer: "Remixer",
};
const roleName = (role: string) =>
  Object.hasOwn(roles, role) ? tr(roles[role]) : role;
const blank: TrackCredit = {
  name: "",
  role: "composer",
  detail: "",
  artistId: null,
};
const key = (c: TrackCredit) =>
  JSON.stringify(
    [c.name, c.role, c.detail].map((s) =>
      s.trim().replace(/\s+/g, " ").normalize("NFKC").toLowerCase(),
    ),
  );
const same = (a: TrackCredit, b: TrackCredit) =>
  a.name === b.name &&
  a.role === b.role &&
  a.detail === b.detail &&
  a.artistId === b.artistId;
function Info({ item }: { item: TrackCredit }) {
  return (
    <span className="credit-info">
      <strong>{item.name}</strong>
      <span>
        {[roleName(item.role), item.detail].filter(Boolean).join(" · ")}
      </span>
    </span>
  );
}
type Screen = "list" | "form" | "suggestions" | "review" | "undo" | "discard";
export function Credits({ rows, back }: { rows: Details[]; back: () => void }) {
  const { library } = useLibraryContext();
  const [index, setIndex] = useState(0);
  const row = rows[index];
  const [sheet, setSheet] = useState<CreditSheet>();
  const [items, setItems] = useState<TrackCredit[]>([]);
  const [screen, setScreen] = useState<Screen>("list");
  const [form, setForm] = useState(blank);
  const [editing, setEditing] = useState(-1);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [retry, setRetry] = useState(0);
  const [suggestions, setSuggestions] = useState<TrackCredit[]>();
  const [recordings, setRecordings] = useState<Suggestion[]>();
  const [chosen, setChosen] = useState<number[]>([]);
  const [custom, setCustom] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const body = useRef<HTMLFieldSetElement>(null);
  const libraryId = library?.libraryId,
    rootHash = library?.rootInstanceHash;
  const active = useRef(0);
  function load(s: CreditSheet) {
    setSheet(s);
    setItems(s.items);
    setScreen("list");
  }
  useEffect(() => {
    const id = ++active.current;
    setSheet(undefined);
    setItems([]);
    setError("");
    setScreen("list");
    setBusy(false);
    if (!libraryId || !rootHash) {
      setError(tr("Choose a library"));
      return;
    }
    void creditApi
      .read(libraryId, rootHash, row.id)
      .then((s) => {
        if (id !== active.current) return;
        if (s.path !== row.path)
          throw Error(tr("Credits changed. Reopen the editor."));
        load(s);
      })
      .catch((e) => {
        if (id === active.current) setError(String(e.message ?? e));
      });
    return () => {
      active.current++;
    };
  }, [libraryId, rootHash, row.id, row.path, retry]);
  useEffect(() => {
    heading.current?.focus();
    if (body.current) body.current.scrollTop = 0;
  }, [screen]);
  const dirty =
    !!sheet &&
    (sheet.items.length !== items.length ||
      items.some((c, i) => !same(c, sheet.items[i])));
  const reviewing = screen === "review" || screen === "undo";
  const after = screen === "undo" ? (sheet?.undo ?? []) : items;
  const before = sheet?.items ?? [];
  const removed = before.filter((c) => !after.some((next) => same(c, next)));
  const added = after.filter((c) => !before.some((old) => same(c, old)));
  function cancel() {
    if (busy) return;
    setError("");
    if (screen !== "list") setScreen("list");
    else if (dirty) setScreen("discard");
    else back();
  }
  function edit(i: number) {
    const item = items[i] ?? blank;
    setForm(item);
    setCustom(!Object.hasOwn(roles, item.role));
    setEditing(i);
    setScreen("form");
    setError("");
  }
  const candidate = {
    ...form,
    name: form.name.trim(),
    role: form.role.trim(),
    detail: form.detail.trim(),
    artistId:
      editing >= 0 && items[editing].name === form.name.trim()
        ? form.artistId
        : null,
  };
  const duplicate = items.some(
    (c, i) => i !== editing && key(c) === key(candidate),
  );
  const canAdd =
    candidate.name &&
    candidate.role &&
    !duplicate &&
    (editing < 0 || !same(items[editing], candidate));
  async function request<T>(task: () => Promise<T>, done: (v: T) => void) {
    const id = active.current;
    setBusy(true);
    setError("");
    try {
      const result = await task();
      if (id === active.current) done(result);
    } catch (e) {
      if (id === active.current)
        setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (id === active.current) setBusy(false);
    }
  }
  function find(recording: string) {
    setScreen("suggestions");
    setChosen([]);
    setSuggestions(undefined);
    if (recording) {
      void request(
        () => creditApi.lookup(recording),
        (credits) => {
          const existing = new Set(items.map(key));
          setSuggestions(credits.filter((c) => !existing.has(key(c))));
        },
      );
    } else {
      setRecordings(undefined);
      void request(
        () =>
          metadataApi.lookup({
            title: value(row, "title"),
            artist: value(row, "artist"),
            album: value(row, "album"),
            durationMs: row.durationMs,
          }),
        (result) => {
          const seen = new Set<string>();
          setRecordings(
            result.items.filter((r) => {
              const id = r.fields.recordingId;
              if (!id || seen.has(id)) return false;
              seen.add(id);
              return true;
            }),
          );
        },
      );
    }
  }
  const title =
    screen === "discard"
      ? tr("Discard changes?")
      : reviewing
        ? tr("Review changes")
        : screen === "form"
          ? editing < 0
            ? tr("Add credit")
            : tr("Edit credit")
          : screen === "suggestions"
            ? tr("MusicBrainz credits")
            : tr("Credits");
  return (
    <Dialog
      origin="center"
      className="metadata-editor personal-fields credits"
      ariaLabelledBy="credits-title"
      step={
        screen === "list"
          ? sheet
            ? `track-${index}`
            : "loading"
          : screen === "suggestions" && suggestions
            ? "selection"
            : screen
      }
      initialFocusRef={heading}
      onClose={cancel}
      dismissible={!busy}
    >
      <h2 id="credits-title" ref={heading} tabIndex={-1}>
        {title}
      </h2>
      <fieldset
        data-dialog-content
        className="metadata-body"
        disabled={busy}
        ref={body}
      >
        {rows.length > 1 && screen === "list" ? (
          <select
            className="ui-input"
            aria-label={tr("Track")}
            value={index}
            onChange={(e) => setIndex(Number(e.target.value))}
            disabled={dirty}
          >
            {rows.map((t, i) => (
              <option key={t.id} value={i}>
                {t.path}
              </option>
            ))}
          </select>
        ) : (
          <p className="credit-title">{value(row, "title") || row.path}</p>
        )}
        {(busy || (!sheet && !error)) && <p role="status">{tr("Loading…")}</p>}
        {sheet && screen === "list" && (
          <>
            <div className="metadata-tools">
              <Button
                size="compact"
                disabled={items.length >= 128}
                onClick={() => edit(-1)}
              >
                <Plus aria-hidden size={16} />
                {tr("Add credit")}
              </Button>
              <Button
                size="compact"
                variant="text"
                disabled={items.length >= 128}
                onClick={() => {
                  setRecordings(undefined);
                  find(value(row, "recordingId"));
                }}
              >
                <Search aria-hidden size={16} />
                MusicBrainz
              </Button>
            </div>
            {!items.length && (
              <p className="credit-title">{tr("No credits yet")}</p>
            )}
            {items.map((item, i) => (
              <div className="personal-row" key={i}>
                <Info item={item} />
                <Button
                  variant="text"
                  size="compact"
                  aria-label={message("Edit credit for {0}", item.name)}
                  onClick={() => edit(i)}
                >
                  <Pencil size={15} aria-hidden />
                </Button>
                <Button
                  variant="text"
                  size="compact"
                  aria-label={message("Remove credit for {0}", item.name)}
                  onClick={() => {
                    setItems(items.filter((_, j) => i !== j));
                    setError("");
                  }}
                >
                  <Trash2 size={15} aria-hidden />
                </Button>
              </div>
            ))}
          </>
        )}
        {screen === "form" && (
          <div className="metadata-fields">
            <label>
              {tr("Name")}
              <TextInput
                maxLength={512}
                value={form.name}
                onChange={(e) => setForm({ ...form, name: e.target.value })}
              />
            </label>
            <label>
              {tr("Role")}
              <select
                className="ui-input"
                value={custom ? "" : form.role}
                onChange={(e) => {
                  setCustom(!e.target.value);
                  setForm({ ...form, role: e.target.value });
                }}
              >
                {Object.keys(roles).map((k) => (
                  <option key={k} value={k}>
                    {roleName(k)}
                  </option>
                ))}
                <option value="">{tr("Other")}</option>
              </select>
            </label>
            {custom && (
              <label>
                {tr("Custom role")}
                <TextInput
                  maxLength={128}
                  value={form.role}
                  onChange={(e) => setForm({ ...form, role: e.target.value })}
                />
              </label>
            )}
            <label>
              {tr("Instrument or detail")}
              <TextInput
                maxLength={512}
                value={form.detail}
                onChange={(e) => setForm({ ...form, detail: e.target.value })}
              />
            </label>
            {duplicate && <p role="alert">{tr("Credit already listed.")}</p>}
          </div>
        )}
        {screen === "suggestions" && (
          <>
            {recordings?.length === 0 && (
              <p role="status">{tr("No matches")}</p>
            )}
            {recordings &&
              !suggestions &&
              recordings.map((r) => (
                <div key={r.fields.recordingId} className="personal-row">
                  <Button
                    className="personal-value"
                    variant="text"
                    onClick={() => find(r.fields.recordingId)}
                  >
                    {[
                      r.fields.artist,
                      r.fields.title,
                      r.edition,
                      r.fields.recordingId.slice(0, 8),
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </Button>
                </div>
              ))}
            {suggestions?.length === 0 && (
              <p role="status">{tr("No new credits")}</p>
            )}
            {suggestions?.map((c, i) => (
              <label className="personal-row" key={i}>
                <input
                  type="checkbox"
                  checked={chosen.includes(i)}
                  disabled={
                    !chosen.includes(i) && chosen.length + items.length >= 128
                  }
                  onChange={(e) =>
                    setChosen(
                      e.target.checked
                        ? [...chosen, i]
                        : chosen.filter((j) => j !== i),
                    )
                  }
                />
                <Info item={c} />
              </label>
            ))}
          </>
        )}
        {reviewing && (
          <>
            {removed.map((c, i) => (
              <div key={"old" + i} className="personal-row">
                <span>{tr("Remove")}</span>
                <del>
                  <Info item={c} />
                </del>
              </div>
            ))}
            {added.map((c, i) => (
              <div key={"new" + i} className="personal-row">
                <span>{tr("Add credit")}</span>
                <Info item={c} />
              </div>
            ))}
            {!removed.length &&
              !added.length &&
              after.map((c, i) => <Info key={i} item={c} />)}
          </>
        )}
        {error && (
          <p role="alert" className="inline-error">
            {error}
          </p>
        )}
      </fieldset>
      <div className="ui-dialog-actions">
        {screen === "list" && sheet?.undo && !dirty && (
          <Button
            variant="text"
            onClick={() => {
              setError("");
              setScreen("undo");
            }}
          >
            <Undo2 size={15} aria-hidden />
            {tr("Undo")}
          </Button>
        )}
        <Button variant="text" disabled={busy} onClick={cancel}>
          {screen === "discard"
            ? tr("Keep editing")
            : screen === "form"
              ? tr("Cancel")
              : tr("Back")}
        </Button>
        {!sheet && error && (
          <Button onClick={() => setRetry(retry + 1)}>{tr("Retry")}</Button>
        )}
        {screen === "list" && dirty && (
          <Button
            variant="primary"
            onClick={() => {
              setScreen("review");
              setError("");
            }}
          >
            {tr("Review")}
          </Button>
        )}
        {screen === "discard" && (
          <Button variant="destructive" onClick={back}>
            {tr("Discard")}
          </Button>
        )}
        {screen === "form" && (
          <Button
            variant="primary"
            disabled={!canAdd}
            onClick={() => {
              setItems(
                editing < 0
                  ? [...items, candidate]
                  : items.map((c, i) => (i === editing ? candidate : c)),
              );
              setScreen("list");
            }}
          >
            <Check size={16} aria-hidden />
            {tr("Done")}
          </Button>
        )}
        {screen === "suggestions" && suggestions && suggestions.length > 0 && (
          <Button
            variant="primary"
            disabled={!chosen.length || busy}
            onClick={() => {
              setItems([
                ...items,
                ...suggestions.filter((_, i) => chosen.includes(i)),
              ]);
              setScreen("list");
            }}
          >
            {tr("Use selection")}
          </Button>
        )}
        {reviewing && sheet && (
          <Button
            variant="primary"
            disabled={!library || busy}
            onClick={() => {
              if (library)
                void request(
                  () =>
                    creditApi.apply(
                      library,
                      row.id,
                      sheet,
                      screen === "undo"
                        ? { action: "undo" }
                        : { action: "replace", items },
                    ),
                  load,
                );
            }}
          >
            {screen === "undo" ? tr("Undo") : tr("Save changes")}
          </Button>
        )}
      </div>
    </Dialog>
  );
}
