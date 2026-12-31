import { version } from "../../package.json";
import { pixelLimit, validPixelArt, type PixelArt } from "./pixelArt";

export const maxThemeBytes = 512 * 1024;
const manifestBytes = 4096;
const packageBytes = maxThemeBytes + manifestBytes + 4096;
const pixelPackageBytes = packageBytes + 64 * 1024;
const format = "basis-theme-package";
const decoder = new TextDecoder("utf-8", { fatal: true });
const encoder = new TextEncoder();

function invalid(): never {
  throw new Error("Invalid or unsupported theme package.");
}

function manifestFor(doc: Record<string, unknown>) {
  if (
    doc?.format !== "basis-theme" ||
    doc.schema_version !== 1 ||
    typeof doc.id !== "string" ||
    !/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(doc.id) ||
    (doc.based_on !== "builtin:nocturne" && doc.based_on !== "builtin:paper")
  )
    invalid();
  return {
    format,
    package_version: doc.pixel_art === undefined ? 1 : 2,
    theme_id: doc.id,
  };
}

export async function packTheme(source: string) {
  const { ZipWriter, Uint8ArrayWriter, Uint8ArrayReader, TextReader } =
    await import("@zip.js/zip.js/index-native.js");
  if (encoder.encode(source).length > maxThemeBytes) invalid();
  const doc = JSON.parse(source);
  const manifest = manifestFor(doc);
  const art = doc.pixel_art;
  if (manifest.package_version === 2 && !validPixelArt(art)) invalid();
  const writer = new ZipWriter(new Uint8ArrayWriter(), {
    level: 0,
    useWebWorkers: false,
  });
  await writer.add("manifest.json", new TextReader(JSON.stringify(manifest)));
  if (art) {
    delete doc.pixel_art;
    for (const [slot, src] of Object.entries(art as PixelArt)) {
      const data = Uint8Array.from(atob(src), (c) => c.charCodeAt(0));
      await writer.add("art/" + slot + ".png", new Uint8ArrayReader(data));
    }
  }
  await writer.add(
    "theme.json",
    new TextReader(art ? JSON.stringify(doc) : source),
  );
  return writer.close();
}

export async function unpackTheme(bytes: Uint8Array) {
  if (bytes.length > pixelPackageBytes) invalid();
  const { ZipReader, Uint8ArrayReader } =
    await import("@zip.js/zip.js/index-native.js");
  const zip = new ZipReader(new Uint8ArrayReader(bytes), {
    useWebWorkers: false,
    strictness: "strict",
  });
  const files = new Map<string, string>();
  const art: PixelArt = Object.create(null);
  let count = 0;
  try {
    for await (const entry of zip.getEntriesGenerator()) {
      const name = entry.filename;
      const slot = /^art\/([a-z0-9-]+)\.png$/.exec(name)?.[1];
      const max =
        name === "manifest.json"
          ? manifestBytes
          : name === "theme.json"
            ? maxThemeBytes
            : slot
              ? pixelLimit(slot)
              : 0;
      if (
        ++count > 162 ||
        (slot && Object.hasOwn(art, slot)) ||
        !max ||
        files.has(name) ||
        decoder.decode(entry.rawFilename) !== name ||
        entry.directory ||
        entry.symlink ||
        entry.encrypted ||
        entry.compressionMethod !== 0 ||
        entry.compressedSize !== entry.uncompressedSize ||
        entry.uncompressedSize > max
      )
        invalid();
      // No archive path reaches the filesystem. Bound actual writes as well as declared sizes.
      const target = new Uint8Array(entry.uncompressedSize);
      let offset = 0;
      await entry.getData(
        new WritableStream<Uint8Array>({
          write(chunk) {
            target.set(chunk, offset);
            offset += chunk.length;
          },
        }),
        { checkSignature: true, checkOverlappingEntry: true },
      );
      if (offset !== target.length) invalid();
      if (slot) {
        let binary = "";
        for (let i = 0; i < target.length; i += 8192)
          binary += String.fromCharCode(...target.subarray(i, i + 8192));
        art[slot] = btoa(binary);
      } else files.set(name, decoder.decode(target));
    }
  } finally {
    await zip.close();
  }
  const source = files.get("theme.json");
  if (!source) invalid();
  const m = JSON.parse(files.get("manifest.json") ?? "null");
  const doc = JSON.parse(source);
  if (doc?.pixel_art !== undefined) invalid();
  if (Object.keys(art).length) {
    if (!validPixelArt(art)) invalid();
    doc.pixel_art = art;
  } else if (bytes.length > packageBytes) invalid();
  const expected = manifestFor(doc);
  if (
    m?.format !== format ||
    m.package_version !== expected.package_version ||
    m.theme_id !== expected.theme_id ||
    Object.keys(m).length !== 3
  )
    invalid();
  const minimum = doc.min_app_version;
  // Rust serializes a missing optional minimum as the empty string.
  if (minimum !== undefined && minimum !== "") {
    if (
      typeof minimum !== "string" ||
      !/^\d{1,6}\.\d{1,6}\.\d{1,6}$/.test(minimum)
    )
      invalid();
    const required = minimum.split(".").map(Number);
    const installed = version.split(".").map(Number);
    for (let i = 0; i < 3; i++) {
      if (required[i] > installed[i]) invalid();
      if (required[i] < installed[i]) break;
    }
  }
  const result = doc.pixel_art ? JSON.stringify(doc) : source;
  if (encoder.encode(result).length > maxThemeBytes) invalid();
  return result;
}

export async function readThemeFile(file: File) {
  const packaged = file.name.toLowerCase().endsWith(".basis-theme");
  if (file.size > (packaged ? pixelPackageBytes : maxThemeBytes)) invalid();
  const bytes = new Uint8Array(await file.arrayBuffer());
  return packaged ? unpackTheme(bytes) : decoder.decode(bytes);
}
