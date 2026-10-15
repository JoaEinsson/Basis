import { readFile } from "node:fs/promises";

export function releaseNotesPath(tag) {
  if (!/^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(tag)) {
    throw new Error(`Invalid stable release tag: ${tag}`);
  }
  return `docs/releases/${tag.slice(1)}.md`;
}

export function validateReleaseNotes(tag, notes) {
  releaseNotesPath(tag);
  const errors = [];
  if (typeof notes !== "string" || Buffer.byteLength(notes, "utf8") > 32_768) {
    return ["release notes must be text within 32 KiB"];
  }
  if (notes.split(/\r?\n/, 1)[0] !== `# Basis ${tag.slice(1)}`) {
    errors.push("release notes heading must match the release version");
  }
  if (
    !/Tauri updater/.test(notes) ||
    !/Authenticode/.test(notes) ||
    !/SmartScreen/.test(notes)
  ) {
    errors.push(
      "release notes must disclose updater signing and Windows publisher-signing status",
    );
  }
  return errors;
}

export async function readReleaseNotes(tag) {
  const file = releaseNotesPath(tag);
  const notes = (await readFile(file, "utf8")).trim();
  const errors = validateReleaseNotes(tag, notes);
  if (errors.length) throw new Error(`${file}: ${errors.join("; ")}`);
  return notes;
}
