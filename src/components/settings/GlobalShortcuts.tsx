import { X, ExternalLink } from "lucide-react";
import { useState, useEffect } from "react";
import { tr, message } from "../../lib/i18n";
import { globalShortcuts } from "../../lib/tauri";
import type {
  GlobalStatus,
  Keys,
  ShortcutAction,
  ShortcutBinding,
} from "../../lib/bindings";
import {
  displayChord,
  SHORTCUT_LABELS,
  shortcutChord,
  shortcutConflict,
} from "../desktop/shortcuts";
import { Button, Toggle, TextInput } from "../ui";

const actions: ShortcutAction[] = [
  "playPause",
  "previous",
  "next",
  "mute",
  "volumeDown",
  "volumeUp",
  "seekBackward",
  "seekForward",
];

export function GlobalShortcuts({ local }: { local: ShortcutBinding[] }) {
  const [state, set] = useState<GlobalStatus>();
  const [busy, setBusy] = useState(false);
  const [error, fail] = useState("");
  useEffect(() => {
    let active = true;
    const refresh = () =>
      void globalShortcuts()
        .then((s) => {
          if (active) set(s);
        })
        .catch(() => {
          if (active) fail("Global shortcuts unavailable");
        });
    refresh();
    window.addEventListener("focus", refresh);
    return () => {
      active = false;
      window.removeEventListener("focus", refresh);
    };
  }, []);
  async function save(keys: Keys, configure = false) {
    if (busy) return;
    fail("");
    setBusy(true);
    try {
      set(await globalShortcuts(keys, configure));
    } catch (e) {
      fail(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }
  function bind(action: ShortcutAction, chord: string) {
    if (!state) return;
    if (chord && !/^(Ctrl|Alt)\+/.test(chord))
      return fail("Use Ctrl or Alt with another key");
    if (
      chord &&
      (local.some((s) => s.chord === chord) ||
        shortcutConflict(state.keys.bindings, action, chord))
    )
      return fail("That shortcut is already in use");
    const bindings = state.keys.bindings.filter((b) => b.action !== action);
    if (chord) bindings.push({ action, chord });
    void save({ enabled: true, bindings });
  }
  const issue = error || state?.issue;
  return (
    <>
      {state && (
        <Toggle
          className="desktop-checkbox"
          checked={state.keys.enabled}
          disabled={busy}
          onChange={(e) =>
            void save({
              enabled: e.target.checked,
              bindings: state.portal ? [] : state.keys.bindings,
            })
          }
        >
          {tr("Global shortcuts")}
        </Toggle>
      )}
      {state?.keys.enabled && (
        <div className="desktop-shortcuts">
          {state.portal && (
            <Button
              variant="text"
              disabled={busy}
              onClick={() => void save({ enabled: true, bindings: [] }, true)}
            >
              <ExternalLink size={15} aria-hidden />
              {tr("Configure in system settings")}
            </Button>
          )}
          {actions.map((action) => {
            const chord =
              state.keys.bindings.find((b) => b.action === action)?.chord ?? "";
            const label = SHORTCUT_LABELS[action];
            return (
              <div className="desktop-shortcut" key={action}>
                <label htmlFor={"global-" + action}>{label}</label>
                <TextInput
                  readOnly
                  id={"global-" + action}
                  disabled={busy}
                  aria-label={message("Global shortcut for {0}", label)}
                  value={
                    state.portal
                      ? chord || tr("Unassigned")
                      : displayChord(chord)
                  }
                  onKeyDown={(e) => {
                    if (state.portal || ["Escape", "Tab"].includes(e.key))
                      return;
                    e.stopPropagation();
                    e.preventDefault();
                    if (
                      !e.repeat &&
                      !["Control", "Alt", "Shift", "Meta"].includes(e.key)
                    )
                      bind(
                        action,
                        ["Backspace", "Delete"].includes(e.key)
                          ? ""
                          : shortcutChord(e.nativeEvent),
                      );
                  }}
                />
                {!state.portal && (
                  <Button
                    disabled={!chord || busy}
                    aria-label={message("Clear global shortcut for {0}", label)}
                    onClick={() => bind(action, "")}
                  >
                    <X size={15} aria-hidden />
                  </Button>
                )}
              </div>
            );
          })}
        </div>
      )}
      {issue && (
        <p role="alert" className="inline-error">
          {tr(issue)}
        </p>
      )}
    </>
  );
}
