#!/usr/bin/env bash
# Build a local test bundle. The dependency preparation step runs outside the sandbox.
set -euo pipefail
cd "$(dirname "$0")/.."
id=io.github.joaeinsson.basis
mkdir -p src-tauri/target
work=$(mktemp -d "$PWD/src-tauri/target/flatpak.XXXXXXXX")
source_dir="$work/source"
mkdir -p "$source_dir/src-tauri" "$source_dir/cargo-home" "$source_dir/packaging/flatpak"
cp "packaging/flatpak/$id.yml" "$work/"
cp "packaging/flatpak/$id.desktop" "packaging/flatpak/$id.metainfo.xml" "$source_dir/packaging/flatpak/"
# The GNOME runtime lacks the shared library loaded by the Linux tray.
modules=34add58f536223b780a3c9f077980cdaa51fc81f
curl -fsSL --retry 3 "https://codeload.github.com/flathub/shared-modules/tar.gz/$modules" -o "$work/modules.tar.gz"
echo "8e1c356d1c20a5e94cf7fe0c59887c69fdd7e779dda8a3c7199898ac246d4472  $work/modules.tar.gz" | sha256sum -c -
mkdir "$work/shared-modules"
tar -xf "$work/modules.tar.gz" --strip-components=1 -C "$work/shared-modules"
if [[ ${1:-} == --prebuilt-web ]]; then
  test -s dist/index.html
else
  pnpm install --frozen-lockfile
  pnpm build
fi
cp -R dist LICENSE "$source_dir/"
# Exclude build caches, local configuration, credentials and external worktrees.
tar --exclude=target --exclude=.git -cf - src-tauri/{Cargo.toml,Cargo.lock,build.rs,src,themes,tauri.conf.json,taskbar,icons,capabilities,vendor,windows} |
  tar -xf - -C "$source_dir"
(
  cd "$source_dir"
  cargo vendor --locked --versioned-dirs --manifest-path src-tauri/Cargo.toml crates > cargo-home/config.toml
  CARGO_HOME="$PWD/cargo-home" cargo metadata --locked --offline --manifest-path src-tauri/Cargo.toml --no-default-features --features flatpak,custom-protocol --format-version 1 >/dev/null
)
flatpak-builder --user --state-dir="$work/state" --repo="$work/repo" "$work/build" "$work/$id.yml"
flatpak build-bundle "$work/repo" "$work/Basis.flatpak" "$id" master
printf '%s\n' "$work/Basis.flatpak"
