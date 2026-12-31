export type PixelArt = Record<string, string>;

// Fixed geometry for the pixel frame. No selectors, paths or URLs from a theme.
export const pixelSlots: Record<string, [number, number]> = {
  sky: [560, 288],
  "sky-dusk": [560, 288],
  moon: [75, 75],
  falls: [720, 110],
  "falls-dusk": [720, 110],
  branch: [720, 24],
  moss: [720, 24],
  wood: [108, 108],
  fitting: [52, 52],
  leaf: [24, 15],
  jade: [30, 30],
  iris: [30, 30],
  amber: [30, 30],
  gem: [24, 24],
  timber: [312, 56],
  sprig: [46, 34],
  fern: [48, 39],
  lamp: [24, 36],
  word: [61, 23],
  picker: [12, 12],
};

export function pixelLimit(id: string) {
  if (Object.hasOwn(pixelSlots, id)) return 120 * 1024;
  return /^icon-[a-z0-9-]{1,48}$/.test(id) ? 3072 : 0;
}

export function validPixelArt(art: unknown): art is PixelArt {
  if (
    !art ||
    typeof art !== "object" ||
    Array.isArray(art) ||
    Object.keys(art).length > 160 ||
    Object.keys(pixelSlots).some((k) => !Object.hasOwn(art, k))
  )
    return false;
  return Object.entries(art).every(([id, src]) => {
    const max = pixelLimit(id);
    if (
      !max ||
      typeof src !== "string" ||
      src.length > (max * 4) / 3 ||
      !/^[a-zA-Z0-9+/]+={0,2}$/.test(src) ||
      src.length % 4
    )
      return false;
    if (!src.startsWith("iVBORw0KGgoAAAANSUhEUg") || src.length < 64)
      return false;
    const prefix = atob(src.slice(0, 40));
    const view = new DataView(
      Uint8Array.from(prefix, (c) => c.charCodeAt(0)).buffer,
    );
    const w = view.getUint32(16),
      h = view.getUint32(20);
    return id.startsWith("icon-")
      ? w === h && (w === 10 || w === 12)
      : w === pixelSlots[id][0] && h === pixelSlots[id][1];
  });
}

export function pixelPalette(value: unknown) {
  return value === "night" || value === "dusk" ? value : undefined;
}

// The editor previews a draft before the native resolver sees it.
export const duskRoles = {
  "color.background.canvas": "pixel.dusk.canvas",
  "color.background.surface": "pixel.dusk.surface",
  "color.background.menu": "pixel.dusk.menu",
  "color.background.player": "pixel.dusk.player",
  "color.accent.primary": "pixel.dusk.accent",
  "color.player.progress": "pixel.dusk.progress",
  "color.text.secondary": "pixel.dusk.secondary",
} as const;

export function previewPalette<T>(tokens: Record<string, T>) {
  if (tokens["effects.pixelPalette"] !== "dusk") return tokens;
  const result = { ...tokens };
  for (const [key, source] of Object.entries(duskRoles)) {
    if (tokens[source] != null) result[key] = tokens[source];
  }
  return result;
}
