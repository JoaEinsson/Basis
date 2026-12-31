import { tr } from "../../lib/i18n";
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
import {
  configure,
  frameRates,
  useOptions,
  stamp,
  type Sheet,
  errorText,
} from "./model";
import { listening, playbackDetails } from "../../lib/tauri";
import type { PlaybackDetails } from "../../lib/bindings";
import type {
  LyricsResolution,
  TrackDto,
  DisplayAction,
} from "../../lib/types";
import { Editor } from "./Editor";

function LiveOutput({ id, device }: { id: string; device?: string | null }) {
  const [data, setData] = useState<PlaybackDetails | null>();
  const [error, setError] = useState(false);
  useEffect(() => {
    let active = true;
    void playbackDetails(id)
      .then((value) => {
        if (active) setData(value);
      })
      .catch(() => {
        if (active) setError(true);
      });
    return () => {
      active = false;
    };
  }, [id, device]);
  if (error) return <span role="status">{tr("Output unavailable")}</span>;
  if (!data) return device ? <span>{device}</span> : null;
  const processing = data.bypass
    ? [tr("Audio processing off")]
    : [
        data.speed !== 100 && (data.speed / 100).toFixed(2) + "×",
        data.equalizer && tr("Equalizer"),
        data.gainDb != null &&
          "ReplayGain " +
            (data.gainDb > 0 ? "+" : "") +
            data.gainDb.toFixed(1) +
            " dB",
      ].filter(Boolean);
  return (
    <span className="stream-info">
      <span>{data.device}</span>
      <span>
        {data.sampleRate / 1000} kHz · {data.channels} ch
      </span>
      {processing.length > 0 && <span>{processing.join(" · ")}</span>}
    </span>
  );
}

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
      ariaLabel={tr("Audio details")}
      className="audio-details"
      trigger={
        <IconButton
          variant="text"
          aria-label={tr("Track information")}
          title={tr("Track information")}
        >
          <Info size={17} />
        </IconButton>
      }
    >
      <strong>{fields.join(" · ") || tr("Format unavailable")}</strong>
      <LiveOutput key={track.id + ":" + device} id={track.id} device={device} />
      <span>{track.relPath}</span>
    </Popover>
  );
}

export type Panel =
  | "View"
  | "Lyrics"
  | "Tools"
  | "Displays"
  | "Editor"
  | "Translation"
  | "Search";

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
  secondary,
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
  secondary: Sheet;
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
  const start = item.chapter?.startMs ?? 0;
  const contains = (time: number) =>
    !item.chapter ||
    (time >= start &&
      time <
        (item.chapter.endMs ??
          (s.durationMs ? start + s.durationMs : Infinity)));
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
        Math.round(
          lyric ? current!.timestampMs + offset : player.clock.read() + start,
        ),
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
  if (
    (panel === "Editor" && notes) ||
    (panel === "Translation" && secondary.data)
  )
    return (
      <Editor
        key={panel === "Translation" ? o.secondary : "main"}
        translation={panel === "Translation" ? o.secondary : undefined}
        sheet={panel === "Translation" ? secondary : sheet}
        document={doc}
        offset={offset}
        close={close}
        changed={() => {
          if (!showLyrics) show(true);
          if (panel === "Editor") refresh();
          else if (o.placement === "hidden") configure({ placement: "below" });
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
          .filter(
            (line) =>
              (!doc?.lines.length || contains(line.timestampMs + offset)) &&
              line.text.toLocaleLowerCase().includes(query),
          )
      : [];
  return (
    <Dialog
      ariaLabel={find ? tr("Search within lyrics") : tr("Now Playing options")}
      className={find ? "stage-dialog" : "stage-dialog stage-options"}
      step={find ? matchPage : panel}
      origin="center"
      onClose={close}
      initialFocusRef={find ? field : undefined}
    >
      <div className="section-heading">
        {find ? (
          <h2>{tr("Search within lyrics")}</h2>
        ) : (
          <Tabs
            ariaLabel={tr("Now Playing options")}
            value={panel}
            onChange={(v) => {
              if (v === panel) return;
              setPanel(v);
              setError("");
            }}
            options={["View", "Lyrics", "Tools", "Displays"].map((value) => ({
              value: value as Panel,
              label: tr(value),
            }))}
          />
        )}
        <IconButton
          aria-label={tr("Close options")}
          variant="text"
          onClick={close}
        >
          <X size={18} />
        </IconButton>
      </div>
      {find && (
        <>
          <TextInput
            ref={field}
            aria-label={tr("Search within lyrics")}
            value={term}
            onChange={(e) => {
              setTerm(e.target.value);
              setMatchPage(0);
            }}
          />
          {term.trim() && !matches.length && <p>{tr("No matches")}</p>}
          <div data-dialog-content className="stage-results" key={matchPage}>
            {matches.slice(matchPage * 100, (matchPage + 1) * 100).map((row) =>
              doc?.synced ? (
                <Button
                  key={row.i}
                  variant="text"
                  aria-label={
                    stamp(row.timestampMs + offset - start) + " " + row.text
                  }
                  onClick={() => {
                    seek(row.i);
                    close();
                  }}
                >
                  <time>{stamp(row.timestampMs + offset - start)}</time>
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
                {tr("Previous results")}
              </Button>
              <Button
                disabled={(matchPage + 1) * 100 >= matches.length}
                onClick={() => setMatchPage(matchPage + 1)}
              >
                {tr("Next results")}
              </Button>
            </div>
          )}
        </>
      )}
      {panel === "View" && (
        <div
          data-dialog-content
          className="stage-tab-panel"
          role="tabpanel"
          aria-label={tr("View")}
        >
          <label className="stage-option">
            {tr("Layout")}
            <SelectInput
              value={!showLyrics ? "cover" : o.layout}
              onChange={(e) => {
                const layout = e.target.value;
                show(layout !== "cover");
                if (layout !== "cover") configure({ layout });
              }}
            >
              <option value="split">{tr("Cover and lyrics")}</option>
              <option value="reverse">{tr("Lyrics first")}</option>
              <option value="cover">{tr("Cover only")}</option>
              <option value="focus">{tr("Centered lyrics")}</option>
            </SelectInput>
          </label>
          {toggle("ambient", tr("Cover colors"))}
          {toggle("waveform", tr("Waveform timeline"))}
          {toggle("upNext", tr("Show next track"))}
          <label className="stage-option">
            {tr("Audio visualizer")}
            <SelectInput
              value={o.fps}
              onChange={(e) => configure({ fps: Number(e.target.value) })}
            >
              {frameRates.map((fps) => (
                <option value={fps} key={fps}>
                  {fps ? fps + " FPS" : tr("Off")}
                </option>
              ))}
            </SelectInput>
          </label>
        </div>
      )}
      {panel === "Lyrics" && (
        <div
          data-dialog-content
          className="stage-tab-panel"
          role="tabpanel"
          aria-label={tr("Lyrics")}
        >
          <div className="stage-row">
            <Button
              disabled={busy || !notes}
              onClick={() => setPanel("Editor")}
            >
              <FilePenLine size={16} />
              {tr("Edit or import lyrics")}
            </Button>
            <Button
              disabled={busy || !secondary.data}
              onClick={() => setPanel("Translation")}
            >
              <Languages size={16} />
              {o.secondary === "pronunciation"
                ? tr("Edit pronunciation")
                : o.secondary === "transliteration"
                  ? tr("Edit transliteration")
                  : tr("Edit translation")}
            </Button>
          </div>
          <label className="stage-option">
            {tr("Secondary text")}
            <SelectInput
              value={o.secondary}
              disabled={busy}
              onChange={(e) =>
                configure({ secondary: e.target.value as typeof o.secondary })
              }
            >
              <option value="translation">{tr("Translation")}</option>
              <option value="pronunciation">{tr("Pronunciation")}</option>
              <option value="transliteration">{tr("Transliteration")}</option>
            </SelectInput>
          </label>
          {secondary !== sheet && secondary.error && (
            <p role="alert">{secondary.error}</p>
          )}
          <label className="stage-option">
            {tr("Placement")}
            <SelectInput
              value={o.placement}
              onChange={(e) => configure({ placement: e.target.value })}
            >
              <option value="below">{tr("Below each line")}</option>
              <option value="parallel">{tr("Side by side")}</option>
              <option value="hidden">{tr("Hidden")}</option>
            </SelectInput>
          </label>
          {o.placement !== "hidden" && (
            <label className="stage-option">
              {tr("Secondary size")}
              <span aria-hidden="true" className="lyric-value">
                {Math.round(o.secondaryScale * 100)}%
              </span>
              <RangeInput
                min={0.6}
                max={1.25}
                step={0.05}
                aria-label={tr("Secondary size")}
                aria-valuetext={Math.round(o.secondaryScale * 100) + "%"}
                value={o.secondaryScale}
                onChange={(e) =>
                  configure({ secondaryScale: Number(e.target.value) })
                }
              />
            </label>
          )}
          <label className="stage-option">
            {tr("Font")}
            <SelectInput
              value={o.font}
              onChange={(e) => configure({ font: e.target.value })}
            >
              <option value="display">{tr("Theme")}</option>
              <option value="ui">{tr("Interface")}</option>
              <option value="mono">{tr("Monospace")}</option>
            </SelectInput>
          </label>
          <label className="stage-option">
            {tr("Size")}
            <span aria-hidden="true" className="lyric-value">
              {Math.round(o.scale * 100)}%
            </span>
            <RangeInput
              min={0.8}
              max={1.8}
              step={0.05}
              aria-label={tr("Size")}
              aria-valuetext={Math.round(o.scale * 100) + "%"}
              value={o.scale}
              onChange={(e) => configure({ scale: Number(e.target.value) })}
            />
          </label>
          <label className="stage-option">
            {tr("Line spacing")}
            <span aria-hidden="true" className="lyric-value">
              {Math.round(o.spacing * 100)}%
            </span>
            <RangeInput
              min={0.6}
              max={2}
              step={0.1}
              aria-label={tr("Line spacing")}
              aria-valuetext={Math.round(o.spacing * 100) + "%"}
              value={o.spacing}
              onChange={(e) => configure({ spacing: Number(e.target.value) })}
            />
          </label>
          <label className="stage-option">
            {tr("Weight")}
            <SelectInput
              value={o.weight}
              onChange={(e) => configure({ weight: e.target.value })}
            >
              <option value="normal">{tr("Regular")}</option>
              <option value="medium">{tr("Medium")}</option>
              <option value="strong">{tr("Bold")}</option>
            </SelectInput>
          </label>
          <label className="stage-option">
            {tr("Alignment")}
            <SelectInput
              value={o.align}
              onChange={(e) => configure({ align: e.target.value })}
            >
              <option value="auto">{tr("Automatic")}</option>
              <option value="left">{tr("Left")}</option>
              <option value="center">{tr("Center")}</option>
              <option value="right">{tr("Right")}</option>
            </SelectInput>
          </label>
          {toggle("blur", tr("Soften distant lines"))}
        </div>
      )}
      {panel === "Tools" && (
        <div
          data-dialog-content
          className="stage-tab-panel"
          role="tabpanel"
          aria-label={tr("Tools")}
        >
          <div className="stage-row stage-loop">
            <Button onClick={() => setA(Math.round(player.clock.read()))}>
              {tr("Set A")}
            </Button>
            <TextInput
              type="number"
              min={0}
              step={0.1}
              aria-label={tr("Loop start in seconds")}
              value={a / 1000}
              onChange={(e) => setA(Math.round(Number(e.target.value) * 1000))}
            />
            <Button onClick={() => setB(Math.round(player.clock.read()))}>
              {tr("Set B")}
            </Button>
            <TextInput
              type="number"
              min={0}
              step={0.1}
              aria-label={tr("Loop end in seconds")}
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
                      tr("Choose at least half a second within this track."),
                    );
                  await listening.loop(
                    item.queueId,
                    s.loopRange ? null : [a, b],
                  );
                })
              }
            >
              {s.loopRange ? tr("Stop loop") : tr("Loop A–B")}
            </Button>
          </div>
          <div className="stage-row">
            <TextInput
              aria-label={tr("Bookmark name")}
              value={label}
              maxLength={150}
              placeholder={tr("Bookmark name")}
              onChange={(e) => setLabel(e.target.value)}
            />
            <Button
              disabled={busy || !notes}
              onClick={() => void bookmark(false)}
            >
              <Bookmark size={15} />
              {tr("Add bookmark")}
            </Button>
            {current?.text && (
              <Button
                disabled={busy || !notes}
                onClick={() => void bookmark(true)}
              >
                <Heart size={15} />
                {tr("Save line")}
              </Button>
            )}
          </div>
          <div className="stage-results">
            {notes?.bookmarks.map((m, i) =>
              !contains(m.positionMs) ? null : (
                <div key={i} className="stage-row">
                  <Button
                    variant="text"
                    onClick={() => {
                      void player.seek(m.positionMs - start);
                      close();
                    }}
                  >
                    {m.lyric ? <Heart size={16} /> : <Bookmark size={16} />}
                    <time>{stamp(m.positionMs - start)}</time>
                    <span>{m.label}</span>
                  </Button>
                  <IconButton
                    aria-label={tr("Remove ") + m.label}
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
              ),
            )}
          </div>
        </div>
      )}
      {panel === "Displays" && (
        <div
          data-dialog-content
          className="stage-tab-panel"
          role="tabpanel"
          aria-label={tr("Displays")}
        >
          <div className="stage-row">
            <Button
              disabled={busy}
              onClick={() => void display(true, floating ? "close" : "open")}
            >
              <PictureInPicture2 size={16} />
              {floating ? tr("Close floating lyrics") : tr("Floating lyrics")}
            </Button>
            {floating && (
              <Button
                disabled={busy}
                onClick={() => void display(true, locked ? "unlock" : "lock")}
              >
                {locked ? <Unlock size={16} /> : <Lock size={16} />}
                {locked ? tr("Enable clicks") : tr("Ignore clicks")}
              </Button>
            )}
            <Button
              disabled={busy}
              onClick={() =>
                void display(false, presentation ? "close" : "open")
              }
            >
              <MonitorPlay size={16} />
              {presentation
                ? tr("Close presentation")
                : tr("Presentation window")}
            </Button>
          </div>
          {toggle("top", tr("Keep floating lyrics on top"))}
          {toggle("twoLines", tr("Show next line"))}
          {toggle("transparent", tr("Transparent background"))}
        </div>
      )}
      {(error || sheet.error) && <p role="alert">{error || sheet.error}</p>}
    </Dialog>
  );
}
