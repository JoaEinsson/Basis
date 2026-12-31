import { tr, message } from "../../lib/i18n";
import { useEffect, useRef, useState } from "react";
import { RefreshCw, RotateCcw, Save, Trash2 } from "lucide-react";
import { playerSound, onOutputChanged } from "../../lib/tauri";
import type { LibrarySummary, Sound, SoundState } from "../../lib/bindings";
import { GainAnalysis } from "./GainAnalysis";
import {
  Button,
  Dialog,
  IconButton,
  RangeInput,
  SelectInput,
  TextInput,
  Toggle,
} from "../ui";

const presets: Record<string, Sound["equalizer"]> = {
  Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  "Bass boost": [5, 4, 3, 1, 0, 0, 0, 0, 0, 0],
  Vocal: [-3, -2, -1, 0, 2, 3, 3, 1, 0, -1],
  Bright: [-1, 0, 0, 0, 0, 1, 2, 3, 4, 3],
  Rock: [4, 3, 1, 0, -1, -1, 1, 2, 3, 4],
};
const centers = [
  "31 Hz",
  "63 Hz",
  "125 Hz",
  "250 Hz",
  "500 Hz",
  "1 kHz",
  "2 kHz",
  "4 kHz",
  "8 kHz",
  "16 kHz",
];

function activeBands(s: Sound) {
  return s.deviceCurves?.find((c) => c.key === s.output)?.bands ?? s.equalizer;
}
function adjust(s: Sound, bands: Sound["equalizer"]): Partial<Sound> {
  if (s.deviceCurves?.some((c) => c.key === s.output))
    return {
      deviceCurves: s.deviceCurves.map((c) =>
        c.key === s.output ? { ...c, bands } : c,
      ),
    };
  return { equalizer: bands };
}

export function AudioSettings({
  library,
}: {
  library?: LibrarySummary | null;
}) {
  const [panel, setPanel] = useState<"save" | "delete">();
  const [name, setName] = useState("");
  const [choice, setChoice] = useState("");
  const [state, setState] = useState<SoundState>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const latest = useRef<Sound | undefined>(undefined);
  const version = useRef(0);
  const edited = useRef(false);
  const saved = useRef<SoundState | undefined>(undefined);
  const chain = useRef(Promise.resolve());
  function send(next: Sound | null, refresh = false) {
    const id = ++version.current;
    edited.current = false;
    setBusy(true);
    setError("");
    chain.current = chain.current.then(async () => {
      if (version.current !== id) return;
      try {
        const res = await playerSound(next);
        saved.current = res;
        if (version.current === id && !edited.current) {
          latest.current = res.settings;
          setState(res);
          if (!refresh) setPanel(undefined);
        }
      } catch (e) {
        if (version.current === id) {
          if (!edited.current) {
            setState(saved.current);
            latest.current = saved.current?.settings;
          }
          setError(e instanceof Error ? e.message : String(e));
        }
      } finally {
        if (version.current === id) setBusy(false);
      }
    });
  }
  useEffect(() => {
    send(null);
    let active = true;
    let timer: number | undefined;
    const refresh = () => {
      if (!active) return;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        if (edited.current) {
          refresh();
          return;
        }
        void chain.current.then(() => {
          if (active && !edited.current) send(null, true);
        });
      }, 300);
    };
    const subscription = onOutputChanged(refresh).catch(() => undefined);
    navigator.mediaDevices?.addEventListener?.("devicechange", refresh);
    return () => {
      active = false;
      window.clearTimeout(timer);
      navigator.mediaDevices?.removeEventListener?.("devicechange", refresh);
      void subscription.then((stop) => stop?.());
    };
  }, []);
  function change(patch: Partial<Sound>, commit = true) {
    if (!latest.current || !state) return;
    const settings = { ...latest.current, ...patch };
    latest.current = settings;
    setState({ ...state, settings });
    if (commit) send(settings);
    else edited.current = true;
  }
  function slider(
    k: "speed" | "fadeMs" | "crossfadeMs" | number,
    min: number,
    max: number,
    step: number,
    label: string,
    format: (n: number) => string,
  ) {
    if (!state) return null;
    const v =
      typeof k === "number"
        ? activeBands(state.settings)[k]
        : state.settings[k];
    const commit = () => {
      if (edited.current && latest.current) send(latest.current);
    };
    return (
      <label key={k} className="sound-range">
        <span>{label}</span>
        <RangeInput
          min={min}
          max={max}
          step={step}
          value={v}
          aria-label={label}
          aria-valuetext={format(v)}
          onChange={(e) => {
            const n = Number(e.target.value);
            if (typeof k === "number") {
              const equalizer = activeBands(
                latest.current!,
              ).slice() as Sound["equalizer"];
              equalizer[k] = n;
              change(adjust(latest.current!, equalizer), false);
            } else change({ [k]: n }, false);
          }}
          onPointerDown={(e) =>
            e.currentTarget.setPointerCapture?.(e.pointerId)
          }
          onPointerUp={commit}
          onPointerCancel={commit}
          onKeyUp={commit}
          onBlur={commit}
        />
        <output>{format(v)}</output>
      </label>
    );
  }
  const s = state?.settings;
  const custom = s?.presets ?? [];
  const curves = s?.deviceCurves ?? [];
  const personal = curves.some((c) => c.key === s?.output);
  const bands = s && activeBands(s);
  const matches = (values: Sound["equalizer"]) =>
    values.every((v, i) => v === bands?.[i]);
  const selected =
    custom.find((c) => c.key === choice && matches(c.bands)) ??
    custom.find((c) => matches(c.bands));
  const preset = selected
    ? "saved:" + selected.key
    : Object.keys(presets).find((k) => matches(presets[k]));
  const duplicate = [
    ...custom.map((c) => c.key),
    ...Object.keys(presets).flatMap((p) => [p, tr(p)]),
  ].some((k) => k.toLowerCase() === name.trim().toLowerCase());
  function dismiss() {
    setPanel(undefined);
    setError("");
  }
  function open(next: "save" | "delete") {
    setName("");
    setError("");
    setPanel(next);
  }
  return (
    <section className="settings-section sound-settings">
      <div className="settings-section-heading">
        <h2>{tr("Audio output")}</h2>
        <IconButton
          title={tr("Refresh devices")}
          aria-label={tr("Refresh devices")}
          disabled={busy}
          onClick={() => send(null)}
        >
          <RefreshCw size={16} />
        </IconButton>
      </div>
      {!panel && error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {state && s && (
        <>
          <SelectInput
            aria-label={tr("Output device")}
            value={s.output ?? ""}
            onChange={(e) => change({ output: e.target.value || null })}
          >
            <option value="">{tr("System default")}</option>
            {s.output && !state.outputs.some(([id]) => id === s.output) && (
              <option disabled value={s.output}>
                {tr("Unavailable")}
              </option>
            )}
            {state.outputs.map(([id, name]) => (
              <option value={id} key={id}>
                {name}
              </option>
            ))}
          </SelectInput>
          <Toggle
            checked={s.bypass}
            onChange={(e) => change({ bypass: e.target.checked })}
          >
            {tr("Bypass audio processing")}
          </Toggle>
          <fieldset disabled={s.bypass} className="sound-controls">
            <div className="settings-section-heading">
              <h2>{tr("Equalizer")}</h2>
              <div className="metadata-tools">
                <SelectInput
                  aria-label={tr("Equalizer preset")}
                  value={preset ?? ""}
                  onChange={(e) => {
                    const key = e.target.value;
                    const chosen = custom.find((c) => "saved:" + c.key === key);
                    setChoice(chosen?.key ?? "");
                    change(adjust(s, chosen?.bands ?? presets[key]));
                  }}
                >
                  <option disabled value="">
                    {tr("Custom")}
                  </option>
                  {Object.keys(presets).map((p) => (
                    <option value={p} key={p}>
                      {tr(p)}
                    </option>
                  ))}
                  {custom.length > 0 && (
                    <optgroup label={tr("Saved presets")}>
                      {custom.map((c) => (
                        <option value={"saved:" + c.key} key={c.key}>
                          {c.key}
                        </option>
                      ))}
                    </optgroup>
                  )}
                </SelectInput>
                <IconButton
                  disabled={busy}
                  aria-label={tr("Save preset")}
                  title={tr("Save preset")}
                  onClick={() => open("save")}
                >
                  <Save size={16} />
                </IconButton>
                {selected && (
                  <IconButton
                    disabled={busy}
                    aria-label={tr("Delete preset")}
                    title={tr("Delete preset")}
                    onClick={() => open("delete")}
                  >
                    <Trash2 size={16} />
                  </IconButton>
                )}
                <IconButton
                  aria-label={tr("Reset")}
                  title={tr("Reset")}
                  disabled={matches(presets.Flat)}
                  onClick={() => change(adjust(s, presets.Flat))}
                >
                  <RotateCcw size={16} />
                </IconButton>
              </div>
            </div>
            {s.output && (
              <Toggle
                checked={personal}
                onChange={(e) => {
                  if (!s.output) return;
                  change({
                    deviceCurves: e.target.checked
                      ? [...curves, { key: s.output, bands: s.equalizer }]
                      : curves.filter((c) => c.key !== s.output),
                  });
                }}
              >
                {tr("Separate EQ for this output")}
              </Toggle>
            )}
            <div className="sound-bands">
              {centers.map((name, i) =>
                slider(
                  i,
                  -12,
                  12,
                  1,
                  name,
                  (v) => (v > 0 ? "+" : "") + v + " dB",
                ),
              )}
            </div>
          </fieldset>
          <div className="gain-row">
            <label>
              ReplayGain{" "}
              <SelectInput
                disabled={s.bypass}
                value={s.replayGain}
                onChange={(e) =>
                  change({ replayGain: e.target.value as Sound["replayGain"] })
                }
              >
                <option value="off">{tr("Off")}</option>
                <option value="track">{tr("Track")}</option>
                <option value="album">{tr("Album")}</option>
              </SelectInput>
            </label>
            {library && (
              <GainAnalysis
                key={library.libraryId + library.rootInstanceHash}
                library={library}
              />
            )}
          </div>
          <fieldset disabled={s.bypass} className="sound-controls">
            {slider(
              "speed",
              50,
              200,
              5,
              tr("Speed"),
              (v) => (v / 100).toFixed(2) + "×",
            )}
            {slider("crossfadeMs", 0, 10000, 250, tr("Crossfade"), (v) =>
              v ? v / 1000 + " s" : tr("Gapless"),
            )}
            {slider("fadeMs", 0, 100, 5, tr("Pause fade"), (v) =>
              v ? v + " ms" : tr("Off"),
            )}
          </fieldset>
          {panel && (
            <Dialog
              origin="center"
              ariaLabelledBy="eq-title"
              step={panel}
              dismissible={!busy}
              onClose={dismiss}
              className="eq-dialog"
            >
              <h2 id="eq-title">
                {panel === "save"
                  ? tr("Save preset")
                  : message("Delete “{0}”?", selected?.key ?? "")}
              </h2>
              <form
                className="ui-dialog-form"
                onSubmit={(e) => {
                  e.preventDefault();
                  if (busy) return;
                  if (panel === "save") {
                    const key = name.trim();
                    if (!key || duplicate || custom.length >= 64) return;
                    setChoice(key);
                    change({
                      presets: [...custom, { key, bands: activeBands(s) }],
                    });
                  } else if (selected) {
                    change({
                      presets: custom.filter((c) => c.key !== selected.key),
                    });
                  }
                }}
              >
                {panel === "save" && (
                  <TextInput
                    maxLength={64}
                    aria-label={tr("Preset name")}
                    placeholder={tr("Preset name")}
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    disabled={busy}
                  />
                )}
                {panel === "save" && (duplicate || custom.length >= 64) && (
                  <p role="alert">
                    {duplicate
                      ? tr("This preset name is in use.")
                      : tr("Delete a preset to save another.")}
                  </p>
                )}
                {error && (
                  <p role="alert" className="inline-error">
                    {error}
                  </p>
                )}
                <div className="ui-dialog-actions">
                  <Button variant="text" disabled={busy} onClick={dismiss}>
                    {tr("Cancel")}
                  </Button>
                  <Button
                    type="submit"
                    variant={panel === "save" ? "primary" : "destructive"}
                    disabled={
                      busy ||
                      (panel === "save" &&
                        (!name.trim() || duplicate || custom.length >= 64))
                    }
                  >
                    {panel === "save" ? tr("Save") : tr("Delete")}
                  </Button>
                </div>
              </form>
            </Dialog>
          )}
        </>
      )}
    </section>
  );
}
