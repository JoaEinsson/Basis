import { message } from "../../lib/i18n";
import { tr } from "../../lib/i18n";
import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, Toggle, TextInput } from "../ui";
import { fileRegistration, startupRegistration } from "../../lib/tauri";
import type { FileRegistration, ShortcutAction } from "../../lib/types";
import { useDesktop } from "../desktop/DesktopContext";
import { GlobalShortcuts } from "./GlobalShortcuts";
import {
  DEFAULT_SHORTCUTS,
  displayChord,
  SHORTCUT_LABELS,
  shortcutChord,
  shortcutConflict,
} from "../desktop/shortcuts";

export function DesktopSettings() {
  const desktop = useDesktop();
  const [registration, setRegistration] = useState<FileRegistration | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);
  const [startup, setStartup] = useState<boolean | null>(null);
  const [registering, setRegistering] = useState(false);
  useEffect(() => {
    let active = true;
    void startupRegistration()
      .then((enabled) => {
        if (active) setStartup(enabled);
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    void fileRegistration()
      .then((s) => {
        if (active) setRegistration(s);
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, []);
  if (!desktop) return null;
  if (!desktop.ready)
    return (
      <section className="settings-section" id="settings-desktop">
        <h2>{tr("Desktop and playback")}</h2>
        <p role="status">{desktop.error ?? tr("Loading desktop settings…")}</p>
        {desktop.error && (
          <Button onClick={() => void desktop.reload()}>{tr("Retry")}</Button>
        )}
      </section>
    );
  const prefs = desktop.state.preferences;
  async function register(enabled: boolean) {
    setRegistering(true);
    setError(null);
    try {
      setRegistration(await fileRegistration(enabled));
    } catch (e) {
      setError(String(e));
    } finally {
      setRegistering(false);
    }
  }
  function bind(action: ShortcutAction, chord: string) {
    const conflict = shortcutConflict(prefs.shortcuts, action, chord);
    if (conflict) {
      setError(conflict);
      return;
    }
    setError(null);
    void desktop!.preferences({
      ...prefs,
      shortcuts: prefs.shortcuts.map((b) =>
        b.action === action ? { ...b, chord } : b,
      ),
    });
  }
  return (
    <section
      className="settings-section"
      id="settings-desktop"
      aria-labelledby="desktop-settings-title"
    >
      <div className="settings-section-heading">
        <div>
          <h2 id="desktop-settings-title">{tr("Desktop and playback")}</h2>
        </div>
        <Button onClick={() => void desktop.mini(true)}>
          {tr("Open mini-player")}
        </Button>
      </div>
      <Toggle
        className="desktop-checkbox"
        checked={prefs.restorePosition}
        disabled={desktop.busy}
        onChange={(e) =>
          void desktop.preferences({
            ...prefs,
            restorePosition: e.target.checked,
          })
        }
      >
        {tr("Restore saved playback position")}
      </Toggle>
      <Toggle
        className="desktop-checkbox"
        checked={prefs.miniAlwaysOnTop}
        disabled={desktop.busy}
        onChange={(e) =>
          void desktop.preferences({
            ...prefs,
            miniAlwaysOnTop: e.target.checked,
          })
        }
      >
        {tr("Keep mini-player on top")}
      </Toggle>
      <Toggle
        className="desktop-checkbox"
        checked={prefs.trackNotifications}
        disabled={desktop.busy}
        onChange={(e) =>
          void desktop.preferences({
            ...prefs,
            trackNotifications: e.target.checked,
          })
        }
      >
        {tr("Show track notifications")}
      </Toggle>
      <Toggle
        className="desktop-checkbox"
        checked={prefs.minimizeToTray}
        disabled={desktop.busy}
        onChange={(e) =>
          void desktop.preferences({
            ...prefs,
            minimizeToTray: e.target.checked,
          })
        }
      >
        {tr("Minimize to system tray")}
      </Toggle>
      {startup !== null && (
        <Toggle
          className="desktop-checkbox"
          checked={startup}
          disabled={registering}
          onChange={(e) => {
            setError(null);
            setRegistering(true);
            void startupRegistration(e.target.checked)
              .then(setStartup)
              .catch((e) => setError(String(e)))
              .finally(() => setRegistering(false));
          }}
        >
          {tr("Start Basis at login")}
        </Toggle>
      )}
      {registration?.supported && (
        <div className="settings-section-heading">
          <h3>{tr("Open With")}</h3>
          <Button
            disabled={registering}
            onClick={() => void register(!registration.registered)}
          >
            {registration.registered
              ? tr("Remove from Open With")
              : tr("Add to Open With")}
          </Button>
        </div>
      )}
      <div className="settings-section-heading">
        <div>
          <h3>{tr("Keyboard shortcuts")}</h3>
        </div>
        <Button
          disabled={desktop.busy}
          onClick={() => {
            setError(null);
            void desktop.preferences({
              ...prefs,
              shortcuts: DEFAULT_SHORTCUTS,
            });
          }}
        >
          {tr("Reset shortcuts")}
        </Button>
      </div>
      <div className="desktop-shortcuts">
        {prefs.shortcuts.map((b) => (
          <div className="desktop-shortcut" key={b.action}>
            <label htmlFor={`shortcut-${b.action}`}>
              {SHORTCUT_LABELS[b.action]}
            </label>
            <TextInput
              id={`shortcut-${b.action}`}
              aria-label={message("{0} shortcut", SHORTCUT_LABELS[b.action])}
              readOnly
              value={displayChord(b.chord)}
              disabled={desktop.busy}
              onKeyDown={(e) => {
                if (e.key === "Tab" || e.key === "Escape") return;
                e.preventDefault();
                e.stopPropagation();
                if (["Control", "Alt", "Shift", "Meta"].includes(e.key)) return;
                bind(
                  b.action,
                  e.key === "Backspace" || e.key === "Delete"
                    ? ""
                    : shortcutChord(e.nativeEvent),
                );
              }}
            />
            {b.chord && (
              <Button
                title={tr("Clear shortcut")}
                aria-label={message(
                  "Clear {0} shortcut",
                  SHORTCUT_LABELS[b.action],
                )}
                disabled={desktop.busy}
                onClick={() => bind(b.action, "")}
              >
                <X aria-hidden="true" size={15} />
              </Button>
            )}
          </div>
        ))}
      </div>
      <GlobalShortcuts local={prefs.shortcuts} />
      {(error || desktop.error) && (
        <p className="inline-error" role="alert">
          {error ?? desktop.error}
        </p>
      )}
    </section>
  );
}
