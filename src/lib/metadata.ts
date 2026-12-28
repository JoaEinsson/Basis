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
