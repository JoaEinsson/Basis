import { useLayoutEffect, useRef, useState } from "react";
import { X, Pause, Play, Undo2, Timer, FileUp, Download } from "lucide-react";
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
        aria-label="Editor position"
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
  sheet,
  document: doc,
  offset,
  close,
  changed,
}: {
  sheet: Sheet;
  document?: LyricsDocument | null;
  offset: number;
  close: () => void;
  changed: () => void;
}) {
  const player = usePlayer();
  const trackId = player.snapshot!.currentTrack!.track.id;
  const [base] = useState(() => {
    const saved = drafts.get(trackId);
    if (saved) return saved;
    const original =
      sheet.data?.notes.edited ??
      (doc?.synced ? renderLrc(doc.lines) : (doc?.plainText ?? ""));
    return {
      original,
      text: original,
      revision: sheet.data?.notes.revision ?? null,
    };
  });
  const [draft, setDraft] = useState(base.text);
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
  const [undo, setUndo] = useState<string[]>([]);
  const [drift, setDrift] = useState(0);
  const [delay, setDelay] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [discard, setDiscard] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const playing = player.snapshot?.status === "playing";
  function replace(text: string) {
    setDiscard(false);
    setUndo((prev) => [...prev.slice(-7), draft]);
    setDraft(text);
    setError("");
  }
  function mark() {
    const area = input.current;
    if (!area) return;
    const pos = area.selectionStart;
    const next = markRow(draft, pos, Math.max(0, player.clock.read() - offset));
    replace(next.text);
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
      throw new Error("Check timing on line " + (missed + 1) + ".");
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
      ariaLabel="Sync lyrics"
      className="stage-dialog sync-editor"
      onClose={cancel}
      origin="center"
      initialFocusRef={input}
    >
      <div className="section-heading">
        <h2>Sync lyrics</h2>
        <IconButton variant="text" aria-label="Close editor" onClick={cancel}>
          <X size={18} />
        </IconButton>
      </div>
      <div className="stage-row">
        <IconButton
          aria-label={playing ? "Pause playback" : "Resume playback"}
          onClick={() => void (playing ? player.pause() : player.resume())}
        >
          {playing ? <Pause size={16} /> : <Play size={16} />}
        </IconButton>
        <EditorClock />
      </div>
      <TextArea
        ref={input}
        aria-label="Timed lyrics"
        spellCheck={false}
        wrap="soft"
        maxLength={1048576}
        value={draft}
        disabled={busy}
        onChange={(e) => {
          setDraft(e.target.value);
          setDiscard(false);
          setError("");
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
            e.preventDefault();
            mark();
          }
        }}
      />
      <div className="stage-row">
        <Button onClick={mark} disabled={busy}>
          <Timer size={16} /> Stamp line <kbd>Ctrl ↵</kbd>
        </Button>
        <IconButton
          aria-label="Undo timing change"
          title="Undo timing change"
          disabled={busy || !undo.length}
          onClick={() => {
            setDraft(undo.at(-1)!);
            setUndo(undo.slice(0, -1));
          }}
        >
          <Undo2 size={16} />
        </IconButton>
        <Button
          className="editor-import"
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
          Import LRC
        </Button>
        <Button
          disabled={busy}
          onClick={() =>
            void run(async () => {
              await listening.lrc(renderLrc(await parsed(), offset));
            })
          }
        >
          <Download size={16} />
          Export LRC
        </Button>
      </div>
      <div className="stage-row">
        <label>
          Shift (ms)
          <TextInput
            type="number"
            value={delay}
            step={50}
            onChange={(e) => setDelay(Number(e.target.value))}
          />
        </label>
        <label>
          End drift (ms)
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
                throw new Error("Check the timing range.");
              replace(renderLrc(rows, delay, drift));
              setDelay(0);
              setDrift(0);
            })
          }
        >
          Apply timing
        </Button>
      </div>
      {stale && (
        <p role="alert">
          Lyrics changed. Export your draft or discard it to reload.
        </p>
      )}
      {(error || sheet.error) && <p role="alert">{error || sheet.error}</p>}
      <div className="stage-row stage-end">
        {restore ? (
          <>
            <Button disabled={busy} onClick={() => setRestore(false)}>
              Keep editing
            </Button>
            <Button
              variant="destructive"
              disabled={busy || stale}
              onClick={() =>
                void run(async () => {
                  await sheet.save({ edited: null });
                  changed();
                  finish();
                })
              }
            >
              Remove saved edits
            </Button>
          </>
        ) : discard ? (
          <>
            <Button onClick={() => setDiscard(false)}>Keep editing</Button>
            <Button variant="destructive" onClick={finish}>
              Discard edits
            </Button>
          </>
        ) : (
          <>
            {sheet.data?.notes.edited && (
              <Button disabled={busy || stale} onClick={() => setRestore(true)}>
                Restore original
              </Button>
            )}
            <Button
              disabled={busy || !sheet.data || stale}
              variant="primary"
              onClick={() =>
                void run(async () => {
                  await parsed();
                  await sheet.save({ edited: draft });
                  changed();
                  finish();
                })
              }
            >
              Save lyrics
            </Button>
          </>
        )}
      </div>
    </Dialog>
  );
}
