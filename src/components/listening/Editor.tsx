import { message, tr } from "../../lib/i18n";
import { useLayoutEffect, useRef, useState } from "react";
import {
  X,
  Pause,
  Play,
  Undo2,
  Redo2,
  Timer,
  FileUp,
  Download,
} from "lucide-react";
import {
  Dialog,
  Button,
  IconButton,
  RangeInput,
  TextArea,
  TextInput,
} from "../ui";
import { usePlayer, useProgress } from "../player/PlayerContext";
import { listening } from "../../lib/tauri";
import type { LyricsDocument } from "../../lib/types";
import { renderLrc, stamp, errorText, type Sheet } from "./model";

function EditorClock() {
  const { snapshot, seek } = usePlayer();
  const ms = useProgress();
  const [preview, setPreview] = useState<number | null>(null);
  const commit = () => {
    if (preview !== null) void seek(preview);
    setPreview(null);
  };
  return (
    <>
      <output>{stamp(preview ?? ms)}</output>
      <RangeInput
        aria-label={tr("Editor position")}
        aria-valuetext={stamp(preview ?? ms)}
        min={0}
        max={snapshot?.durationMs ?? 1}
        step={50}
        value={preview ?? ms}
        onChange={(e) => setPreview(Number(e.target.value))}
        onPointerUp={commit}
        onPointerCancel={() => setPreview(null)}
        onKeyUp={commit}
        onBlur={commit}
      />
    </>
  );
}
export function markWord(text: string, position: number, time: number) {
  const start = position ? text.lastIndexOf("\n", position - 1) + 1 : 0;
  const row = text.slice(start).split("\n", 1)[0];
  const line = row.match(/^\[(\d+):(\d+(?:\.\d+)?)\]/);
  if (!line) return null;
  const ms = (m: string, s: string) => Number(m) * 60000 + Number(s) * 1000;
  let low = ms(line[1], line[2]);
  const words = [
    ...row
      .slice(line[0].length)
      .matchAll(/(?:<(\d+):(\d+(?:\.\d+)?)>)?[^\s<>]+/gu),
  ];
  const index = words.findIndex(
    (w) => start + line[0].length + w.index + w[0].length > position,
  );
  if (index < 0) return null;
  for (const w of words.slice(0, index)) {
    if (w[1]) low = ms(w[1], w[2]);
  }
  const next = words.slice(index + 1).find((w) => w[1]);
  if (time < low || (next && time > ms(next[1], next[2]))) return null;
  const word = words[index];
  const at = start + line[0].length + word.index;
  const body = "<" + stamp(time) + ">" + word[0].replace(/^<[^>]+>/, "");
  const updated = text.slice(0, at) + body + text.slice(at + word[0].length);
  const end = at + body.length;
  return {
    text: updated,
    caret: end + (updated.slice(end).match(/^\s*/)?.[0].length ?? 0),
  };
}

export function markRow(text: string, position: number, time: number) {
  const begin = position === 0 ? 0 : text.lastIndexOf("\n", position - 1) + 1;
  const end = text.indexOf("\n", begin);
  const row = text.slice(begin, end === -1 ? undefined : end);
  const tag = row.match(/^\[(\d+):(\d+(?:\.\d+)?)\]/);
  const old = tag ? Number(tag[1]) * 60000 + Number(tag[2]) * 1000 : time;
  const body = row
    .slice(tag?.[0].length ?? 0)
    .replace(
      /<(\d+):(\d+(?:\.\d+)?)>/g,
      (_, m, s) =>
        "<" + stamp(Number(m) * 60000 + Number(s) * 1000 + time - old) + ">",
    );
  const replacement = "[" + stamp(time) + "]" + body;
  const next =
    text.slice(0, begin) + replacement + (end < 0 ? "" : text.slice(end));
  return {
    text: next,
    caret: Math.min(next.length, begin + replacement.length + 1),
  };
}
// Keep interrupted edits in this WebView only. A changed file must never
// silently become the base of an older draft.
type Draft = { text: string; revision: string | null; original: string };
const drafts = new Map<string, Draft>();
export function Editor({
  translation,
  sheet,
  document: doc,
  offset,
  close,
  changed,
}: {
  translation?: import("./model").Options["secondary"];
  sheet: Sheet;
  document?: LyricsDocument | null;
  offset: number;
  close: () => void;
  changed: () => void;
}) {
  const player = usePlayer();
  const trackId =
    player.snapshot!.currentTrack!.track.id +
    (translation ? "/" + translation : "");
  const title =
    translation === "pronunciation"
      ? tr("Edit pronunciation")
      : translation === "transliteration"
        ? tr("Edit transliteration")
        : translation
          ? tr("Edit translation")
          : tr("Sync lyrics");
  const [base] = useState(() => {
    const saved = drafts.get(trackId);
    if (saved) return saved;
    const original = translation
      ? (sheet.data?.notes.translation ??
        doc?.lines
          .map((line) => "[" + stamp(line.timestampMs) + "]")
          .join("\n") ??
        "")
      : (sheet.data?.notes.edited ??
        (doc?.synced ? renderLrc(doc.lines) : (doc?.plainText ?? "")));
    return {
      original,
      text: original,
      revision: sheet.data?.notes.revision ?? null,
    };
  });
  const [draft, setDraft] = useState(base.text);
  const [caret, setCaret] = useState(0);
  const start = caret === 0 ? 0 : draft.lastIndexOf("\n", caret - 1) + 1;
  const end = draft.indexOf("\n", start);
  const line = draft
    .slice(start, end < 0 ? undefined : end)
    .replace(/^(?:\[\d+:\d+(?:\.\d+)?\])+/, "")
    .replace(/<\d+:\d+(?:\.\d+)?>/g, "")
    .trim();
  const lineNumber = draft.slice(0, start).split("\n").length;
  const stale = base.revision !== sheet.data?.notes.revision;
  const dirty = draft !== base.original;
  const [restore, setRestore] = useState(false);
  useLayoutEffect(() => {
    drafts.delete(trackId);
    if (!dirty) return;
    if (drafts.size >= 6) drafts.delete(drafts.keys().next().value!);
    drafts.set(trackId, { ...base, text: draft });
  }, [base, dirty, draft, trackId]);
  const finish = () => {
    drafts.delete(trackId);
    close();
  };
  type Step = { text: string; caret: number };
  const [undo, setUndo] = useState<Step[]>([]);
  const [redo, setRedo] = useState<Step[]>([]);
  const snapshotDraft = () => ({
    text: draft,
    caret: input.current?.selectionStart ?? 0,
  });
  function revisit(back: boolean) {
    const step = (back ? undo : redo).at(-1);
    if (!step) return;
    const current = snapshotDraft();
    if (back) {
      setUndo(undo.slice(0, -1));
      setRedo([...redo, current]);
    } else {
      setRedo(redo.slice(0, -1));
      setUndo([...undo, current]);
    }
    setCaret(step.caret);
    setDraft(step.text);
    setError("");
    setDiscard(false);
    requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.setSelectionRange(step.caret, step.caret);
    });
  }
  const [drift, setDrift] = useState(0);
  const [delay, setDelay] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [discard, setDiscard] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const playing = player.snapshot?.status === "playing";
  function replace(text: string) {
    setDiscard(false);
    const before = snapshotDraft();
    setUndo((prev) => [...prev.slice(-7), before]);
    setRedo([]);
    setCaret(0);
    setDraft(text);
    setError("");
  }
  function mark(word = false) {
    const area = input.current;
    if (!area) return;
    const pos = area.selectionStart;
    const next = (word ? markWord : markRow)(
      draft,
      pos,
      Math.max(
        0,
        player.clock.read() +
          (player.snapshot?.currentTrack?.chapter?.startMs ?? 0) -
          offset,
      ),
    );
    if (!next) {
      setError(
        tr("Place the cursor on a timed line and check the word order."),
      );
      return;
    }
    replace(next.text);
    setCaret(next.caret);
    requestAnimationFrame(() => {
      if (!area.isConnected) return;
      area.focus();
      area.setSelectionRange(next.caret, next.caret);
      if (area.scrollHeight <= area.clientHeight) return;
      // Measure soft wraps without changing the draft, caret or undo history.
      const measure = area.cloneNode(false) as HTMLTextAreaElement;
      measure.classList.add("editor-measure");
      measure.style.width = area.clientWidth + "px";
      measure.value = next.text.slice(0, next.caret) + "M";
      area.after(measure);
      const height = measure.scrollHeight;
      measure.remove();
      area.scrollTop = Math.max(0, height - area.clientHeight / 2);
    });
  }
  async function run(action: () => Promise<void>) {
    if (busy) return;
    setError("");
    setBusy(true);
    try {
      await action();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  async function parsed() {
    const missed = draft
      .split(/\r?\n/)
      .findIndex(
        (row) =>
          row.trim() &&
          !/^\[(?:\d+:[0-5]?\d(?:\.\d+)?|(?:ar|al|ti|by|offset|length|re|ve|au):[^\]]*)\]/i.test(
            row,
          ),
      );
    if (missed >= 0)
      throw new Error(tr("Check timing on line ") + (missed + 1) + ".");
    return listening.parse(draft);
  }
  const cancel = () => {
    if (busy) return;
    if (restore) setRestore(false);
    else if (dirty) setDiscard(true);
    else finish();
  };
  return (
    <Dialog
      ariaLabel={title}
      className="stage-dialog sync-editor"
      step={restore ? "restore" : discard ? "discard" : "edit"}
      onClose={cancel}
      origin="center"
      initialFocusRef={input}
    >
      <div className="section-heading">
        <h2>{title}</h2>
        <IconButton
          variant="text"
          aria-label={tr("Close editor")}
          onClick={cancel}
        >
          <X size={18} />
        </IconButton>
      </div>
      <div className="stage-row">
        <IconButton
          aria-label={playing ? tr("Pause playback") : tr("Resume playback")}
          onClick={() => void (playing ? player.pause() : player.resume())}
        >
          {playing ? <Pause size={16} /> : <Play size={16} />}
        </IconButton>
        <EditorClock />
      </div>
      <div className="sync-focus">
        <div className="sync-line">
          <small>{message("Line {0}", lineNumber)}</small>
          <strong title={line}>{line}</strong>
        </div>
        <TextArea
          ref={input}
          onSelect={(e) => setCaret(e.currentTarget.selectionStart)}
          aria-label={tr("Timed lyrics")}
          spellCheck={false}
          wrap="soft"
          maxLength={1048576}
          value={draft}
          disabled={busy}
          onChange={(e) => {
            setCaret(e.target.selectionStart);
            setDraft(e.target.value);
            setRedo([]);
            setUndo([]);
            setDiscard(false);
            setError("");
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
              e.preventDefault();
              mark(e.shiftKey);
            }
          }}
        />
      </div>
      <div className="stage-row">
        <Button onClick={() => mark()} disabled={busy}>
          <Timer size={16} /> {tr("Stamp line")} <kbd>Ctrl ↵</kbd>
        </Button>
        <Button
          onClick={() => mark(true)}
          disabled={busy}
          title="Ctrl + Shift + Enter"
        >
          {tr("Stamp word")}
        </Button>
        <IconButton
          aria-label={tr("Undo timing change")}
          title={tr("Undo timing change")}
          disabled={busy || !undo.length}
          onClick={() => revisit(true)}
        >
          <Undo2 size={16} />
        </IconButton>
        <IconButton
          aria-label={tr("Redo timing change")}
          title={tr("Redo timing change")}
          disabled={busy || !redo.length}
          onClick={() => revisit(false)}
        >
          <Redo2 size={16} />
        </IconButton>
      </div>
      <details className="editor-utilities">
        <summary>{tr("Timing and files")}</summary>
        <div className="stage-row">
          <Button
            className="editor-import editor-file"
            aria-label={tr("Import timed text")}
            title={tr("Import timed text")}
            disabled={busy}
            onClick={() =>
              void run(async () => {
                const file = await listening.lrc();
                if (file !== null)
                  replace(renderLrc(await listening.parse(file)));
              })
            }
          >
            <FileUp size={16} />
            <span>{tr("Import timed text")}</span>
          </Button>
          <Button
            className="editor-file"
            aria-label={tr("Export LRC")}
            title={tr("Export LRC")}
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await listening.lrc(renderLrc(await parsed(), offset));
              })
            }
          >
            <Download size={16} />
            <span>{tr("Export LRC")}</span>
          </Button>
        </div>
        <div className="stage-row">
          <label>
            {tr("Shift (ms)")}
            <TextInput
              type="number"
              value={delay}
              step={50}
              onChange={(e) => setDelay(Number(e.target.value))}
            />
          </label>
          <label>
            {tr("End drift (ms)")}
            <TextInput
              type="number"
              value={drift}
              step={50}
              onChange={(e) => setDrift(Number(e.target.value))}
            />
          </label>
          <Button
            disabled={busy || (!drift && !delay)}
            onClick={() =>
              void run(async () => {
                const rows = await parsed();
                const span = rows.at(-1)!.timestampMs - rows[0].timestampMs;
                if (
                  !Number.isFinite(delay + drift) ||
                  rows[0].timestampMs + delay < 0 ||
                  Math.abs(delay) > 3600000 ||
                  Math.abs(drift) > 3600000 ||
                  (drift && (!span || span + drift <= 0))
                )
                  throw new Error(tr("Check the timing range."));
                replace(renderLrc(rows, delay, drift));
                setDelay(0);
                setDrift(0);
              })
            }
          >
            {tr("Apply timing")}
          </Button>
        </div>
      </details>
      {stale && (
        <p role="alert">
          {tr("Lyrics changed. Export your draft or discard it to reload.")}
        </p>
      )}
      {(error || sheet.error) && <p role="alert">{error || sheet.error}</p>}
      <div data-dialog-content className="stage-row stage-end">
        {restore ? (
          <>
            <Button disabled={busy} onClick={() => setRestore(false)}>
              {tr("Keep editing")}
            </Button>
            <Button
              variant="destructive"
              disabled={busy || stale}
              onClick={() =>
                void run(async () => {
                  await sheet.save(
                    translation ? { translation: null } : { edited: null },
                  );
                  changed();
                  finish();
                })
              }
            >
              {tr("Remove saved edits")}
            </Button>
          </>
        ) : discard ? (
          <>
            <Button onClick={() => setDiscard(false)}>
              {tr("Keep editing")}
            </Button>
            <Button variant="destructive" onClick={finish}>
              {tr("Discard edits")}
            </Button>
          </>
        ) : (
          <>
            {(translation
              ? sheet.data?.notes.translation
              : sheet.data?.notes.edited) && (
              <Button disabled={busy || stale} onClick={() => setRestore(true)}>
                {translation ? tr("Remove") : tr("Restore original")}
              </Button>
            )}
            <Button
              disabled={busy || !sheet.data || stale}
              variant="primary"
              onClick={() =>
                void run(async () => {
                  await parsed();
                  await sheet.save(
                    translation ? { translation: draft } : { edited: draft },
                  );
                  changed();
                  finish();
                })
              }
            >
              {translation ? tr("Save") : tr("Save lyrics")}
            </Button>
          </>
        )}
      </div>
    </Dialog>
  );
}
