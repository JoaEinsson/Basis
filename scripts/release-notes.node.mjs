import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import test from "node:test";
import {
  readReleaseNotes,
  releaseNotesPath,
  validateReleaseNotes,
} from "./release-notes.mjs";

const notes =
  "# Basis 0.5.0\n\nSigned with the Tauri updater. No Authenticode; SmartScreen may warn.";

test("loads versioned release notes for the configured source version", async () => {
  const { version } = JSON.parse(await readFile("package.json", "utf8"));
  const current = await readReleaseNotes(`v${version}`);
  assert.ok(current.startsWith(`# Basis ${version}\n`));
  assert.equal(releaseNotesPath(`v${version}`), `docs/releases/${version}.md`);
});

test("rejects unsafe, nonstable, and ambiguous release-note paths", () => {
  for (const tag of ["../../private", "v0.5.0-beta.1", "0.5.0", "v00.5.0"]) {
    assert.throws(() => releaseNotesPath(tag), /Invalid stable release tag/);
  }
});

test("requires matching headings and signing disclosures", () => {
  assert.deepEqual(validateReleaseNotes("v0.5.0", notes), []);
  assert.ok(
    validateReleaseNotes("v0.6.0", notes).some((e) => e.includes("heading")),
  );
  assert.ok(
    validateReleaseNotes("v0.5.0", "# Basis 0.5.0").some((e) =>
      e.includes("signing"),
    ),
  );
  assert.ok(validateReleaseNotes("v0.5.0", "x".repeat(32_769)).length);
  assert.ok(validateReleaseNotes("v0.5.0", "é".repeat(20_000)).length);
});

test("missing versioned notes fail rather than use generic release copy", async () => {
  await assert.rejects(readReleaseNotes("v999999.0.0"), { code: "ENOENT" });
});

test("the release gate accepts the matching tag and rejects version drift", async () => {
  const { version } = JSON.parse(await readFile("package.json", "utf8"));
  for (const [tag, status] of [
    [`v${version}`, 0],
    ["v999999.0.0", 1],
  ]) {
    const result = spawnSync(
      process.execPath,
      ["scripts/validate-release.mjs"],
      {
        encoding: "utf8",
        env: { ...process.env, GITHUB_REF_TYPE: "tag", GITHUB_REF_NAME: tag },
      },
    );
    assert.equal(result.status, status, result.stderr || result.stdout);
    if (status === 1) assert.match(result.stderr, /release tag .* must equal/);
  }
});
