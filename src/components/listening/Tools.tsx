import { useState, useEffect, useRef } from "react";
import {
  MonitorPlay,
  PictureInPicture2,
  X,
  Trash2,
  Bookmark,
  Heart,
  FilePenLine,
  Languages,
  Unlock,
  Lock,
  Info,
} from "lucide-react";
import { usePlayer } from "../player/PlayerContext";
import {
  Button,
  IconButton,
  Dialog,
  Popover,
  Tabs,
  RangeInput,
  Toggle,
  SelectInput,
  TextInput,
} from "../ui";
import { configure, useOptions, stamp, type Sheet, errorText } from "./model";
import { listening } from "../../lib/tauri";
import type {
  LyricsResolution,
  TrackDto,
  DisplayAction,
} from "../../lib/types";
import { Editor } from "./Editor";

export function TrackInfo({
  track,
  device,
}: {
  track: TrackDto;
  device?: string | null;
}) {
  const fields = [
    track.codec ?? track.container,
    track.bitrate && track.bitrate + " kbps",
    track.sampleRate && track.sampleRate / 1000 + " kHz",
    track.bitDepth && track.bitDepth + " bit",
    track.channels && track.channels + " ch",
  ].filter(Boolean);
  return (
    <Popover
      ariaLabel="Audio details"
      className="audio-details"
      trigger={
        <IconButton
          variant="text"
          aria-label="Track information"
          title="Track information"
        >
          <Info size={17} />
        </IconButton>
      }
    >
      <strong>{fields.join(" · ") || "Format unavailable"}</strong>
      {device && <span>{device}</span>}
      <span>{track.relPath}</span>
    </Popover>
  );
}

export type Panel =
  "View" | "Lyrics" | "Tools" | "Displays" | "Editor" | "Search";

function Match({ text, query }: { text: string; query: string }) {
  const start = text.toLocaleLowerCase().indexOf(query);
  const end = start + query.length;
  // Some case mappings change length. Keep the original lyric intact.
  if (text.slice(start, end).toLocaleLowerCase() !== query)
    return <span>{text}</span>;
  return (
    <span>
      {text.slice(0, start)}
      <mark>{text.slice(start, end)}</mark>
      {text.slice(end)}
    </span>
  );
}

export function Tools({
  sheet,
  resolution,
  index,
  initial,
  close,
  refresh,
  seek,
  showLyrics,
  show,
}: {
  sheet: Sheet;
  resolution: LyricsResolution | null;
  index: number;
  initial: Panel;
  close: () => void;
  refresh: () => void;
  seek: (i: number) => void;
  showLyrics: boolean;
  show: (on: boolean) => void;
}) {
  const [panel, setPanel] = useState<Panel>(initial);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const player = usePlayer();
  const s = player.snapshot!;
  const item = s.currentTrack!;
  const o = useOptions();
  const [a, setA] = useState(
    s.loopRange?.[0] ?? Math.round(player.clock.read()),
  );
  const [b, setB] = useState(
    s.loopRange?.[1] ?? Math.floor(Math.min(a + 5000, s.durationMs ?? 0)),
  );
  const [label, setLabel] = useState("");
  const [term, setTerm] = useState("");
  const [matchPage, setMatchPage] = useState(0);
  const [floating, setFloating] = useState(false);
  const [presentation, setPresentation] = useState(false);
  const [locked, setLocked] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const notes = sheet.data?.notes;
  const doc = resolution?.document;
  const current = doc?.lines[index];
  const offset = resolution?.offsetMs ?? 0;
  async function run(fn: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await fn();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => {
    if (panel !== "Displays") return;
    let alive = true;
    void Promise.all([
      listening.display(true, "status"),
      listening.display(false, "status"),
    ])
      .then(([floating, presentation]) => {
        if (alive) {
          setFloating(floating);
          setPresentation(presentation);
          setLocked(
            floating && sessionStorage.getItem("basis.float.locked") === "true",
          );
        }
      })
      .catch((e) => setError(errorText(e)));
    return () => {
      alive = false;
    };
  }, [panel]);
  const display = (float: boolean, action: DisplayAction) =>
    run(async () => {
      const open = await listening.display(float, action, o.top);
      if (float) {
        setFloating(open);
        const lock = open && action === "lock";
        setLocked(lock);
        sessionStorage.setItem("basis.float.locked", String(lock));
      } else setPresentation(open);
    });
  const bookmark = (lyric: boolean) =>
    run(async () => {
      if (!notes) return;
      const positionMs = Math.max(
        0,
        Math.round(lyric ? current!.timestampMs + offset : player.clock.read()),
      );
      const title = lyric ? current!.text : label.trim() || stamp(positionMs);
      if (
        notes.bookmarks.some(
          (m) => m.lyric === lyric && m.positionMs === positionMs,
        )
      )
        return;
      await sheet.save({
        bookmarks: [
          ...notes.bookmarks,
          { positionMs, label: title, lyric },
        ].sort((a, b) => a.positionMs - b.positionMs),
      });
      setLabel("");
    });
  function toggle(
    name:
      | "ambient"
      | "waveform"
      | "upNext"
      | "blur"
      | "top"
      | "twoLines"
      | "transparent",
    text: string,
  ) {
    return (
      <Toggle
        className="stage-option"
        checked={o[name]}
        onChange={(e) => configure({ [name]: e.target.checked })}
      >
        {text}
      </Toggle>
    );
  }
  if (panel === "Editor" && notes)
    return (
      <Editor
        sheet={sheet}
        document={doc}
        offset={offset}
        close={close}
        changed={() => {
          if (!showLyrics) show(true);
          refresh();
        }}
      />
    );
  const find = panel === "Search";
  const query = term.trim().toLocaleLowerCase();
  const matches =
    find && query
      ? (doc?.lines.length
          ? doc.lines
          : (doc?.plainText
              ?.split("\n")
              .map((text) => ({ text, timestampMs: 0 })) ?? [])
        )
          .map(({ text, timestampMs }, i) => ({ text, timestampMs, i }))
          .filter((line) => line.text.toLocaleLowerCase().includes(query))
      : [];
  return (
    <Dialog
      ariaLabel={find ? "Search within lyrics" : "Now Playing options"}
      className="stage-dialog"
      origin="center"
      onClose={close}
      initialFocusRef={find ? field : undefined}
    >
      <div className="section-heading">
        {find ? (
          <h2>Search within lyrics</h2>
        ) : (
          <Tabs
            ariaLabel="Now Playing options"
            value={panel}
            onChange={(v) => {
              setPanel(v);
              setError("");
            }}
            options={["View", "Lyrics", "Tools", "Displays"].map((value) => ({
              value: value as Panel,
              label: value,
            }))}
          />
        )}
        <IconButton aria-label="Close options" variant="text" onClick={close}>
          <X size={18} />
        </IconButton>
      </div>
      {find && (
        <>
          <TextInput
            ref={field}
            aria-label="Search within lyrics"
            value={term}
            onChange={(e) => {
              setTerm(e.target.value);
              setMatchPage(0);
            }}
          />
          {term.trim() && !matches.length && <p>No matches</p>}
          <div className="stage-results" key={matchPage}>
            {matches.slice(matchPage * 100, (matchPage + 1) * 100).map((row) =>
              doc?.synced ? (
                <Button
                  key={row.i}
                  variant="text"
                  aria-label={stamp(row.timestampMs + offset) + " " + row.text}
                  onClick={() => {
                    seek(row.i);
                    close();
                  }}
                >
                  <time>{stamp(row.timestampMs + offset)}</time>
                  <Match text={row.text} query={query} />
                </Button>
              ) : (
                <p key={row.i}>
                  <Match text={row.text} query={query} />
                </p>
              ),
            )}
          </div>
          {matches.length > 100 && (
            <div className="stage-row">
              <Button
                disabled={!matchPage}
                onClick={() => setMatchPage(matchPage - 1)}
              >
                Previous results
              </Button>
              <Button
                disabled={(matchPage + 1) * 100 >= matches.length}
                onClick={() => setMatchPage(matchPage + 1)}
              >
                Next results
              </Button>
            </div>
          )}
        </>
      )}
      {panel === "View" && (
        <>
          <label className="stage-option">
            Layout
            <SelectInput
              value={!showLyrics ? "cover" : o.layout}
              onChange={(e) => {
                const layout = e.target.value;
                show(layout !== "cover");
                if (layout !== "cover") configure({ layout });
              }}
            >
              <option value="split">Cover and lyrics</option>
              <option value="cover">Cover only</option>
              <option value="focus">Centered lyrics</option>
            </SelectInput>
          </label>
          {toggle("ambient", "Cover colors")}
          {toggle("waveform", "Waveform timeline")}
          {toggle("upNext", "Show next track")}
          <label className="stage-option">
            Audio visualizer
            <SelectInput
              value={o.fps}
              onChange={(e) => configure({ fps: Number(e.target.value) })}
            >
              {[0, 15, 24, 30].map((fps) => (
                <option value={fps} key={fps}>
                  {fps ? fps + " FPS" : "Off"}
                </option>
              ))}
            </SelectInput>
          </label>
        </>
      )}
      {panel === "Lyrics" && (
        <>
          <div className="stage-row">
            <Button
              disabled={busy || !notes}
              onClick={() => setPanel("Editor")}
            >
              <FilePenLine size={16} />
              Edit or import LRC
            </Button>
            <Button
              disabled={busy || !notes}
              onClick={() =>
                void run(async () => {
                  const file = await listening.lrc();
                  if (file) await sheet.save({ translation: file });
                })
              }
            >
              <Languages size={16} />
              Import translation
            </Button>
            {notes?.translation && (
              <Button
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    await sheet.save({ translation: null });
                  })
                }
              >
                Remove translation
              </Button>
            )}
          </div>
          <label className="stage-option">
            Font
            <SelectInput
              value={o.font}
              onChange={(e) => configure({ font: e.target.value })}
            >
              <option value="display">Theme</option>
              <option value="ui">Interface</option>
              <option value="mono">Monospace</option>
            </SelectInput>
          </label>
          <label className="stage-option">
            Size
            <RangeInput
              min={0.8}
              max={1.8}
              step={0.05}
              value={o.scale}
              onChange={(e) => configure({ scale: Number(e.target.value) })}
            />
          </label>
          <label className="stage-option">
            Line spacing
            <RangeInput
              min={0.6}
              max={2}
              step={0.1}
              value={o.spacing}
              onChange={(e) => configure({ spacing: Number(e.target.value) })}
            />
          </label>
          <label className="stage-option">
            Weight
            <SelectInput
              value={o.weight}
              onChange={(e) => configure({ weight: e.target.value })}
            >
              <option value="normal">Regular</option>
              <option value="medium">Medium</option>
              <option value="strong">Bold</option>
            </SelectInput>
          </label>
          <label className="stage-option">
            Alignment
            <SelectInput
              value={o.align}
              onChange={(e) => configure({ align: e.target.value })}
            >
              <option value="auto">Automatic</option>
              <option value="left">Left</option>
              <option value="center">Center</option>
              <option value="right">Right</option>
            </SelectInput>
          </label>
          {toggle("blur", "Soften distant lines")}
        </>
      )}
      {panel === "Tools" && (
        <>
          <div className="stage-row stage-loop">
            <Button onClick={() => setA(Math.round(player.clock.read()))}>
              Set A
            </Button>
            <TextInput
              type="number"
              min={0}
              step={0.1}
              aria-label="Loop start in seconds"
              value={a / 1000}
              onChange={(e) => setA(Math.round(Number(e.target.value) * 1000))}
            />
            <Button onClick={() => setB(Math.round(player.clock.read()))}>
              Set B
            </Button>
            <TextInput
              type="number"
              min={0}
              step={0.1}
              aria-label="Loop end in seconds"
              value={b / 1000}
              onChange={(e) => setB(Math.round(Number(e.target.value) * 1000))}
            />
            <Button
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  if (
                    !s.loopRange &&
                    (a < 0 || b - a < 500 || b > (s.durationMs ?? 0))
                  )
                    throw new Error(
                      "Choose at least half a second within this track.",
                    );
                  await listening.loop(
                    item.queueId,
                    s.loopRange ? null : [a, b],
                  );
                })
              }
            >
              {s.loopRange ? "Stop loop" : "Loop A–B"}
            </Button>
          </div>
          <div className="stage-row">
            <TextInput
              aria-label="Bookmark name"
              value={label}
              maxLength={150}
              placeholder="Bookmark name"
              onChange={(e) => setLabel(e.target.value)}
            />
            <Button
              disabled={busy || !notes}
              onClick={() => void bookmark(false)}
            >
              <Bookmark size={15} />
              Add bookmark
            </Button>
            {current?.text && (
              <Button
                disabled={busy || !notes}
                onClick={() => void bookmark(true)}
              >
                <Heart size={15} />
                Save line
              </Button>
            )}
          </div>
          <div className="stage-results">
            {notes?.bookmarks.map((m, i) => (
              <div key={i} className="stage-row">
                <Button
                  variant="text"
                  onClick={() => {
                    void player.seek(m.positionMs);
                    close();
                  }}
                >
                  {m.lyric ? <Heart size={16} /> : <Bookmark size={16} />}
                  <time>{stamp(m.positionMs)}</time>
                  <span>{m.label}</span>
                </Button>
                <IconButton
                  aria-label={"Remove " + m.label}
                  disabled={busy}
                  onClick={() =>
                    void run(async () => {
                      await sheet.save({
                        bookmarks: notes.bookmarks.filter((_, j) => j !== i),
                      });
                    })
                  }
                >
                  <Trash2 size={14} />
                </IconButton>
              </div>
            ))}
          </div>
        </>
      )}
      {panel === "Displays" && (
        <>
          <div className="stage-row">
            <Button
              disabled={busy}
              onClick={() => void display(true, floating ? "close" : "open")}
            >
              <PictureInPicture2 size={16} />
              {floating ? "Close floating lyrics" : "Floating lyrics"}
            </Button>
            {floating && (
              <Button
                disabled={busy}
                onClick={() => void display(true, locked ? "unlock" : "lock")}
              >
                {locked ? <Unlock size={16} /> : <Lock size={16} />}
                {locked ? "Enable clicks" : "Ignore clicks"}
              </Button>
            )}
            <Button
              disabled={busy}
              onClick={() =>
                void display(false, presentation ? "close" : "open")
              }
            >
              <MonitorPlay size={16} />
              {presentation ? "Close presentation" : "Presentation window"}
            </Button>
          </div>
          {toggle("top", "Keep floating lyrics on top")}
          {toggle("twoLines", "Show next line")}
          {toggle("transparent", "Transparent background")}
        </>
      )}
      {(error || sheet.error) && <p role="alert">{error || sheet.error}</p>}
    </Dialog>
  );
}
