export const queueLimit = 10_000;

export function playlistWindow(
  items: readonly { track: { id: string } | null }[],
  row?: number,
) {
  const ids: string[] = [];
  let selected = 0;
  for (const [index, item] of items.entries()) {
    if (row === index) selected = ids.length;
    if (item.track) ids.push(item.track.id);
  }
  if (row !== undefined && !items[row]?.track) return null;
  if (!ids.length) return null;
  const offset = ids.length > queueLimit ? selected : 0;
  return {
    ids: ids.slice(offset, offset + queueLimit),
    startIndex: selected - offset,
  };
}
