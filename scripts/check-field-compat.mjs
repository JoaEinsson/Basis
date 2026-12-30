// Run from the repository root with git and cached Cargo dependencies.
// Compile both versions sequentially. Copy the old test binary first because
// Cargo can reuse its output filename for the current package.
import { execFileSync } from "node:child_process";
import {
  appendFileSync,
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
} from "node:fs";
import { join, resolve } from "node:path";

const target = resolve("src-tauri/target");
const tmp = join(target, "tmp");
mkdirSync(tmp, { recursive: true });
const folder = mkdtempSync(join(tmp, "compat-"));
const run = (tool, args, options = {}) =>
  execFileSync(tool, args, { stdio: "inherit", ...options });
const args = [
  "test",
  "--locked",
  "--offline",
  "--lib",
  "--target-dir",
  target,
  "--manifest-path",
];
try {
  const windows = process.platform === "win32";
  const format = windows ? "zip" : "tar";
  const archive = join(folder, "source." + format);
  // v0.16.1, pinned so the compatibility baseline cannot drift.
  run("git", [
    "archive",
    "--format=" + format,
    "--output",
    archive,
    "0d6cee681f3943ede8f4622999b7015520858c05",
    "src-tauri",
    "schemas",
    "fixtures",
    "package.json",
  ]);
  // Windows tar can decode UTF-8 filenames such as Café using the local code page.
  if (windows) {
    run(
      "powershell.exe",
      [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "$ErrorActionPreference = 'Stop'; Add-Type -AssemblyName System.IO.Compression.FileSystem; [IO.Compression.ZipFile]::ExtractToDirectory($env:BASIS_ARCHIVE, $env:BASIS_DEST)",
      ],
      { env: { ...process.env, BASIS_ARCHIVE: archive, BASIS_DEST: folder } },
    );
  } else {
    run("tar", ["-xf", archive, "-C", folder]);
  }
  const src = join(folder, "src-tauri", "src");
  copyFileSync("scripts/compat-0.16.1.rs", join(src, "compat_probe.rs"));
  appendFileSync(join(src, "lib.rs"), "\n#[cfg(test)] mod compat_probe;\n");
  const output = run(
    "cargo",
    [
      ...args,
      join(folder, "src-tauri", "Cargo.toml"),
      "--no-run",
      "--message-format=json-render-diagnostics",
    ],
    {
      stdio: ["ignore", "pipe", "inherit"],
      encoding: "utf8",
      maxBuffer: 32 * 1024 * 1024,
    },
  );
  const test = output
    .trim()
    .split(/\r?\n/)
    .map((line) => JSON.parse(line))
    .find(
      (m) => m.target?.name === "basis_lib" && m.profile?.test && m.executable,
    );
  if (!test) throw Error("Missing v0.16.1 test executable");
  const probe = join(
    folder,
    process.platform === "win32" ? "probe.exe" : "probe",
  );
  copyFileSync(test.executable, probe);
  run(
    "cargo",
    [
      ...args,
      "src-tauri/Cargo.toml",
      "portable::fields::tests::shared_library_both_write_orders",
      "--",
      "--ignored",
      "--exact",
    ],
    {
      env: {
        ...process.env,
        // The original Windows reader uses SQLite's short-path VFS.
        // Keep the shared fixture under the probe's disposable directory.
        ...(windows ? { TEMP: folder, TMP: folder } : {}),
        BASIS_LEGACY_PROBE: probe,
      },
    },
  );
} finally {
  rmSync(folder, { recursive: true, force: true });
}
