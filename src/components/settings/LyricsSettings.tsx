import { message } from "../../lib/i18n";
import { tr } from "../../lib/i18n";
import type { LyricSources, LyricsSource } from "../../lib/bindings";
import { ArrowUp, ArrowDown } from "lucide-react";
import { IconButton } from "../ui";
import { useEffect, useState } from "react";
import {
  setLyricSources,
  getLyricsPrefetchPolicy,
  setLyricsPrefetchEnabled,
} from "../../lib/tauri";
import type { LyricsPrefetchPolicy } from "../../lib/types";
import { Toggle } from "../ui";

export function LyricsSettings() {
  const [policy, setPolicy] = useState<LyricsPrefetchPolicy | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    void getLyricsPrefetchPolicy()
      .then((next) => {
        if (active) setPolicy(next);
      })
      .catch((cause: unknown) => {
        if (active) setError(messageFrom(cause));
      });
    return () => {
      active = false;
    };
  }, []);

  const sources = policy?.sources;
  const labels: Record<LyricsSource, string> = {
    sidecar: tr("Local LRC"),
    subtitles: tr("Local subtitles (VTT, SRT)"),
    embedded: tr("Embedded lyrics"),
    portable: tr("Library LRC"),
    lrclib: "LRCLIB",
  };
  function move(index: number, delta: number) {
    if (!sources) return;
    const order = sources.order.slice();
    order.splice(index + delta, 0, ...order.splice(index, 1));
    void changePrefetch(false, { ...sources, order });
  }
  async function changePrefetch(enabled: boolean, update?: LyricSources) {
    setBusy(true);
    setError(null);
    try {
      const next = update
        ? await setLyricSources(update)
        : await setLyricsPrefetchEnabled(enabled);
      setPolicy(next);
      window.dispatchEvent(
        new CustomEvent("basis:lyrics-prefetch-policy-changed", {
          detail: next,
        }),
      );
    } catch (cause) {
      setError(messageFrom(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section
      className="settings-section"
      id="settings-lyrics"
      aria-labelledby="lyrics-settings"
    >
      <div>
        <h2 id="lyrics-settings">{tr("Lyrics")}</h2>
      </div>
      {sources && (
        <>
          <h3>{tr("Source priority")}</h3>
          {[
            ...sources.order,
            ...(
              ["sidecar", "embedded", "portable", "subtitles"] as const
            ).filter((s) => !sources.order.includes(s)),
          ].map((s, i) => {
            const active = sources.order.includes(s);
            return (
              <div key={s} className="metadata-tools">
                <Toggle
                  disabled={busy}
                  checked={active}
                  onChange={() =>
                    void changePrefetch(false, {
                      ...sources,
                      order: active
                        ? sources.order.filter((k) => k !== s)
                        : [...sources.order, s],
                    })
                  }
                >
                  {labels[s]}
                </Toggle>
                {active && (
                  <>
                    <IconButton
                      variant="text"
                      aria-label={message("Move {0} up", labels[s])}
                      disabled={busy || i === 0}
                      onClick={() => move(i, -1)}
                    >
                      <ArrowUp size={16} />
                    </IconButton>
                    <IconButton
                      variant="text"
                      aria-label={message("Move {0} down", labels[s])}
                      disabled={busy || i === sources.order.length - 1}
                      onClick={() => move(i, 1)}
                    >
                      <ArrowDown size={16} />
                    </IconButton>
                  </>
                )}
              </div>
            );
          })}
          <Toggle
            className="system-theme-toggle"
            checked={sources.online}
            disabled={busy}
            onChange={(e) =>
              void changePrefetch(false, {
                ...sources,
                online: e.target.checked,
              })
            }
          >
            {tr("Online lookup with LRCLIB")}
          </Toggle>
        </>
      )}
      <Toggle
        className="system-theme-toggle"
        checked={policy?.enabled ?? false}
        disabled={!policy || busy || sources?.online === false}
        onChange={(event) => void changePrefetch(event.target.checked)}
      >
        {tr("Prefetch lyrics for the next track")}
      </Toggle>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}

function messageFrom(cause: unknown) {
  return cause instanceof Error
    ? cause.message
    : tr("Lyrics settings are unavailable.");
}
