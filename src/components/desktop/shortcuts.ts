import { tr } from "../../lib/i18n";
import type {
  DesktopPreferences,
  ShortcutAction,
  ShortcutBinding,
} from "../../lib/types";

export const DEFAULT_SHORTCUTS: ShortcutBinding[] = [
  ["playPause", "Space"],
  ["next", "Ctrl+ArrowRight"],
  ["previous", "Ctrl+ArrowLeft"],
  ["mute", "Ctrl+KeyM"],
  ["volumeUp", "Ctrl+ArrowUp"],
  ["volumeDown", "Ctrl+ArrowDown"],
  ["seekForward", "Ctrl+Shift+ArrowRight"],
  ["seekBackward", "Ctrl+Shift+ArrowLeft"],
  ["toggleMini", "Ctrl+Shift+KeyM"],
  ["openFiles", "Ctrl+KeyO"],
  ["history", "Ctrl+KeyH"],
  ["settings", "Ctrl+Comma"],
].map(([action, chord]) => ({ action: action as ShortcutAction, chord }));

export const DEFAULT_DESKTOP_PREFERENCES: DesktopPreferences = {
  restorePosition: true,
  trackNotifications: false,
  miniAlwaysOnTop: false,
  minimizeToTray: false,
  shortcuts: DEFAULT_SHORTCUTS,
};
export const SHORTCUT_LABELS: Record<ShortcutAction, string> = {
  playPause: tr("Play / pause"),
  next: tr("Next track"),
  previous: tr("Previous track"),
  mute: tr("Mute"),
  volumeUp: tr("Volume up"),
  volumeDown: tr("Volume down"),
  seekForward: tr("Seek forward 10 seconds"),
  seekBackward: tr("Seek backward 10 seconds"),
  toggleMini: tr("Toggle mini-player"),
  openFiles: tr("Open files"),
  history: tr("Listening history"),
  settings: tr("Settings"),
};
export function shortcutChord(
  event: Pick<
    KeyboardEvent,
    "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey"
  > & { key?: string },
) {
  // Accessibility and virtual keyboards may omit the physical code.
  let code = event.code;
  if (
    !/^(Key[A-Z]|Digit\d|Arrow(Left|Right|Up|Down)|Space|Comma|F([1-9]|1[0-2]))$/.test(
      code,
    )
  ) {
    const key = event.key ?? "";
    code = /^[a-z]$/i.test(key)
      ? `Key${key.toUpperCase()}`
      : /^\d$/.test(key)
        ? `Digit${key}`
        : key === " "
          ? "Space"
          : key === ","
            ? "Comma"
            : key;
  }
  return [
    event.ctrlKey && "Ctrl",
    event.altKey && "Alt",
    event.shiftKey && "Shift",
    event.metaKey && "Meta",
    code,
  ]
    .filter(Boolean)
    .join("+");
}
export function displayChord(chord: string) {
  return (
    chord
      .replace(/Key(?=[A-Z])/g, "")
      .replace(/Digit(?=\d)/g, "")
      .replace("Comma", ",")
      .replace(/Arrow/g, "")
      .replace(/\+/g, " + ") || tr("Unassigned")
  );
}
export function shortcutConflict(
  bindings: ShortcutBinding[],
  action: ShortcutAction,
  chord: string,
) {
  if (!chord) return null;
  const duplicate = bindings.find(
    (b) => b.action !== action && b.chord === chord,
  );
  if (duplicate)
    return `Already assigned to ${SHORTCUT_LABELS[duplicate.action]}.`;
  const reserved = new Set([
    "Ctrl+KeyK",
    "Ctrl+KeyF",
    "Ctrl+KeyR",
    "Ctrl+KeyW",
    "Ctrl+KeyQ",
    "Alt+F4",
    "F5",
    "F12",
  ]);
  if (
    reserved.has(chord) ||
    chord.includes("Meta+") ||
    (!chord.includes("+") &&
      chord !== "Space" &&
      !/^F([1-9]|1[0-2])$/.test(chord))
  )
    return tr("This shortcut is reserved or requires a modifier.");
  if (
    !/(Key[A-Z]|Digit\d|Arrow(Left|Right|Up|Down)|Space|Comma|F([1-9]|1[0-2]))$/.test(
      chord,
    )
  )
    return tr("Choose a letter, number, arrow, Space, comma, or function key.");
  return null;
}
