import { tr } from "./i18n";
import type { Details, EditedTrack } from "./bindings";

export const fields = {
  title: tr("Title"),
  artist: tr("Artist"),
  guests: tr("Guest artists"),
  album: tr("Album"),
  albumArtist: tr("Album artist"),
  date: tr("Release date"),
  track: tr("Track"),
  disc: tr("Disc"),
  genres: tr("Genres"),
  composer: tr("Composer"),
  comment: tr("Comment"),
  recordingId: tr("MusicBrainz recording ID"),
  releaseId: tr("MusicBrainz release ID"),
  artistId: tr("MusicBrainz artist ID"),
  cover: tr("Cover"),
  rating: tr("Rating (1–5)"),
  labels: tr("Labels (separate with ;)"),
};
export type Field = keyof typeof fields;
export const keys = Object.keys(fields) as Field[];
export const editorEvent = "basis:edit-details";
export const creditsEvent = "basis:credits";
export function openCredits(id: string) {
  window.dispatchEvent(new CustomEvent(creditsEvent, { detail: id }));
}
export function openEditor(ids: string[]) {
  window.dispatchEvent(
    new CustomEvent(editorEvent, { detail: [...new Set(ids)] }),
  );
}

export function value(row: Details, k: Field) {
  return row.changes[k] ?? row.original[k] ?? "";
}
export function patch(
  row: Details,
  updates: Partial<Record<Field, string | null>>,
) {
  const changes = { ...row.changes };
  for (const k of keys) {
    const next = updates[k];
    if (next === undefined) continue;
    if (
      next === null ||
      next === row.original[k] ||
      (next === "" && !row.original[k] && k !== "cover")
    )
      delete changes[k];
    else changes[k] = next;
  }
  return { ...row, changes };
}
export function splitGuests(row: Details) {
  const match = value(row, "artist").match(
    /^(.+?)\s+(?:\(|\[)?(?:ft\.?|feat\.?|featuring)\s+(.+?)\s*$/i,
  );
  if (!match) return row;
  const guest = match[2].replace(/[\])]$/, "").trim();
  const guests = [
    ...new Set(
      [...value(row, "guests").split(";"), guest]
        .map((s) => s.trim())
        .filter(Boolean),
    ),
  ];
  return patch(row, { artist: match[1].trim(), guests: guests.join("; ") });
}
// Only match an explicitly selected pattern. The final title may itself
// contain a delimiter. Directories are read only for folder-based patterns.
export const filenamePatterns = {
  numbered: ["track", "title"],
  artist: ["artist", "title"],
  numberedArtist: ["track", "artist", "title"],
  album: ["artist", "album", "track", "title"],
  disc: ["disc", "track", "title"],
  folders: ["artist", "album", "track", "title"],
  title: ["title"],
} as const;
export type FilenamePattern = keyof typeof filenamePatterns;
export function fromFilename(
  row: Details,
  pattern: FilenamePattern,
  replace: boolean,
) {
  const parts = row.path.split(/[\\/]/);
  const stem = parts
    .pop()!
    .replace(/\.[^.]+$/, "")
    .trim();
  const fields = filenamePatterns[pattern];
  const chunks: string[] = [];
  let tail = stem;
  if (pattern === "folders") {
    if (parts.length < 2) return;
    chunks.push(...parts.slice(-2));
  }
  if (pattern === "disc") {
    const prefix = /^(\d{1,4})[-.](\d{1,4})\s*[-.]\s*(.+)$/u.exec(stem);
    if (!prefix) return;
    chunks.push(prefix[1], prefix[2]);
    tail = prefix[3];
  }
  while (chunks.length < fields.length - 1) {
    const split =
      fields[chunks.length] === "track"
        ? /^(\d{1,4})(?:\s*[-.]\s*|\s+)(.+)$/u.exec(tail)
        : /^(.+?)\s+[-–—]\s+(.+)$/u.exec(tail);
    if (!split) return;
    chunks.push(split[1]);
    tail = split[2];
  }
  chunks.push(tail);
  const updates: Partial<Record<Field, string>> = {};
  for (const [i, k] of fields.entries()) {
    let raw = chunks[i].trim();
    if (!raw || /[\p{Cc}]/u.test(raw)) return;
    if (k === "track" || k === "disc") {
      if (!/^\d{1,4}$/.test(raw) || Number(raw) === 0) return;
      raw = String(Number(raw));
    }
    if (replace || (!value(row, k).trim() && !(k in row.changes)))
      updates[k] = raw;
  }
  return patch(row, updates);
}

export function titleCase(row: Details) {
  return patch(row, {
    title: value(row, "title").replace(
      /\p{L}[\p{L}\p{M}'’]*/gu,
      (part) => part.charAt(0).toUpperCase() + part.slice(1).toLowerCase(),
    ),
  });
}

export function changedFields(before: EditedTrack, after: EditedTrack) {
  return keys.filter((k) => before.changes[k] !== after.changes[k]);
}
