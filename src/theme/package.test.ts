// @vitest-environment node
import { expect, it } from "vitest";
import {
  ZipWriter,
  Uint8ArrayWriter,
  TextReader,
} from "@zip.js/zip.js/index-native.js";
import {
  packTheme,
  unpackTheme,
  readThemeFile,
  maxThemeBytes,
} from "./package";
import paper from "../../src-tauri/themes/paper.json";
import { pixelSlots, previewPalette } from "./pixelArt";
import { deflateSync, crc32 } from "node:zlib";

const id = "ce2bb57f-dc5c-4b3f-be42-50fd229f2403";
const doc = {
  ...paper,
  id,
  based_on: paper.id,
  name: "Íris · teste",
  future: true,
};
const source = JSON.stringify(doc);

// Tiny transparent RGBA fixtures with the actual frame dimensions.
function png(width: number, height: number) {
  const size = (n: number) => {
    const b = Buffer.alloc(4);
    b.writeUInt32BE(n);
    return b;
  };
  const chunk = (name: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(name), data]);
    return Buffer.concat([size(data.length), body, size(crc32(body))]);
  };
  return Buffer.concat([
    Buffer.from("89504e470d0a1a0a", "hex"),
    chunk(
      "IHDR",
      Buffer.concat([size(width), size(height), Buffer.from([8, 6, 0, 0, 0])]),
    ),
    chunk("IDAT", deflateSync(Buffer.alloc(height * (4 * width + 1)))),
    chunk("IEND", Buffer.alloc(0)),
  ]).toString("base64");
}

it("round-trips v2 art and rejects unexpected slots, formats and sizes", async () => {
  const art = Object.fromEntries(
    Object.entries(pixelSlots).map(([slot, [w, h]]) => [slot, png(w, h)]),
  );
  art["icon-play"] = png(10, 10);
  const rich = {
    ...doc,
    pixel_art: art,
    tokens: { ...doc.tokens, "effects.pixelPalette": "night" },
  };
  const packed = await packTheme(JSON.stringify(rich));
  expect(Buffer.from(packed).includes("art/sky.png")).toBe(true);
  expect(JSON.parse(await unpackTheme(packed))).toEqual(rich);
  for (const bad of [
    { "../sky": art.sky },
    { "icon-x}body": art.sky },
    { sky: "<svg/>" },
    { sky: art.moon },
    { moon: undefined },
  ]) {
    await expect(
      packTheme(JSON.stringify({ ...rich, pixel_art: { ...art, ...bad } })),
    ).rejects.toThrow();
  }
});

it("previews dusk without changing the night colors saved in the draft", () => {
  const draft = {
    "effects.pixelPalette": "dusk",
    "color.accent.primary": "#59edbe",
    "pixel.dusk.accent": "#ffc05f",
  };
  expect(previewPalette(draft)["color.accent.primary"]).toBe("#ffc05f");
  expect(draft["color.accent.primary"]).toBe("#59edbe");
});
const manifest = {
  format: "basis-theme-package",
  package_version: 1,
  theme_id: id,
};
async function archive(
  m = manifest,
  name = "theme.json",
  extra = false,
  level = 0,
) {
  const writer = new ZipWriter(new Uint8ArrayWriter(), {
    level,
    useWebWorkers: false,
  });
  await writer.add("manifest.json", new TextReader(JSON.stringify(m)));
  await writer.add(name, new TextReader(source));
  if (extra) await writer.add("code.js", new TextReader("extra"));
  return writer.close();
}
it("opens a theme package without dropping fields or rewriting JSON", async () => {
  const data = await packTheme(source);
  expect(await unpackTheme(data)).toBe(source);
  const legacy = JSON.stringify({ ...doc, min_app_version: "" });
  expect(await unpackTheme(await packTheme(legacy))).toBe(legacy);
  expect(await readThemeFile(new File([source], "theme.json"))).toBe(source);
  expect(
    await readThemeFile(new File([new Uint8Array(data)], "theme.basis-theme")),
  ).toBe(source);
});
it("rejects unsupported versions, mismatched IDs, extra files and paths", async () => {
  for (const bytes of [
    await archive({ ...manifest, package_version: 2 }),
    await archive({ ...manifest, theme_id: "other" }),
    await archive(manifest, "sub/theme.json"),
    await archive(manifest, "theme.json", true),
    await archive(manifest, "theme.json", false, 6),
    await packTheme(JSON.stringify({ ...doc, min_app_version: "99.0.0" })),
  ]) {
    await expect(unpackTheme(bytes)).rejects.toThrow();
  }
});
it("rejects corrupted CRC, oversized documents and built-in IDs", async () => {
  const data = await packTheme(source);
  const i = Buffer.from(data).indexOf("teste");
  expect(i).toBeGreaterThan(0);
  data[i] ^= 1;
  await expect(unpackTheme(data)).rejects.toThrow();
  await expect(packTheme(JSON.stringify(paper))).rejects.toThrow();
  await expect(packTheme(" ".repeat(maxThemeBytes + 1))).rejects.toThrow();
  await expect(unpackTheme(data.slice(0, -13))).rejects.toThrow();
});
