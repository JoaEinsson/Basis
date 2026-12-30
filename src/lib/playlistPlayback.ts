import type { Chapter, StaticPlaylistItem } from "./bindings";
export const queueLimit = 10_000;

export function playlistWindow(
  items: readonly { track: { id: string } | null; item?: StaticPlaylistItem }[],
  row?: number,
) {
  const ids: string[] = [];
  const chapters: (Chapter | null)[] = [];
  let selected = 0;
  for (const [index, item] of items.entries()) {
    if (row === index) selected = ids.length;
    if (item.track) {
      ids.push(item.track.id);
      const cue = item.item;
      chapters.push(
        cue?.cue_ms == null
          ? null
          : {
              startMs: cue.cue_ms,
              endMs: cue.cue_end_ms ?? null,
              title: cue.hint.title,
            },
      );
    }
  }
  if (row !== undefined && !items[row]?.track) return null;
  if (!ids.length) return null;
  const offset = ids.length > queueLimit ? selected : 0;
  return {
    ids: ids.slice(offset, offset + queueLimit),
    startIndex: selected - offset,
    ...(chapters.some(Boolean)
      ? { chapters: chapters.slice(offset, offset + queueLimit) }
      : {}),
  };
}
