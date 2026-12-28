import { tr } from "../../lib/i18n";
import { useEffect, useRef, useState } from "react";
import { RefreshCw } from "lucide-react";
import { playerSound } from "../../lib/tauri";
import type { Sound, SoundState } from "../../lib/bindings";
import { Button, IconButton, RangeInput, SelectInput, Toggle } from "../ui";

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

export function AudioSettings() {
  const [state, setState] = useState<SoundState>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const latest = useRef<Sound | undefined>(undefined);
  const version = useRef(0);
  const edited = useRef(false);
  const saved = useRef<SoundState | undefined>(undefined);
  const chain = useRef(Promise.resolve());
  function send(next: Sound | null) {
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
      typeof k === "number" ? state.settings.equalizer[k] : state.settings[k];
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
              const equalizer =
                latest.current!.equalizer.slice() as Sound["equalizer"];
              equalizer[k] = n;
              change({ equalizer }, false);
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
  const preset = Object.keys(presets).find((k) =>
    presets[k].every((n, i) => n === s?.equalizer[i]),
  );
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
      {error && (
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
            <label>
              ReplayGain{" "}
              <SelectInput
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
            <div className="settings-section-heading">
              <h2>{tr("Equalizer")}</h2>
              <div className="metadata-tools">
                <SelectInput
                  aria-label={tr("Equalizer preset")}
                  value={preset ?? ""}
                  onChange={(e) =>
                    change({ equalizer: presets[e.target.value] })
                  }
                >
                  <option disabled value="">
                    {tr("Custom")}
                  </option>
                  {Object.keys(presets).map((p) => (
                    <option value={p} key={p}>
                      {tr(p)}
                    </option>
                  ))}
                </SelectInput>
                <Button
                  variant="text"
                  disabled={preset === "Flat"}
                  onClick={() => change({ equalizer: presets.Flat })}
                >
                  {tr("Reset")}
                </Button>
              </div>
            </div>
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
        </>
      )}
    </section>
  );
}
