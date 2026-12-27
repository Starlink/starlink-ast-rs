#!/usr/bin/env bash
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later
#
# Installs the binaryen release whose wasm-opt optimizes the npm package's
# WebAssembly module, so that CI, the release and a developer's machine run
# the same wasm-opt and the module's size is the same in each.
#
#   tools/install_binaryen.sh DIR
#
# Unpacks the release for this machine into DIR and prints the directory that
# holds wasm-opt, for PATH. The archive must match the SHA-256 recorded here,
# so a release replaced upstream fails to install rather than changing the
# module. tools/build_js.sh --require-wasm-opt requires this version.
set -euo pipefail

version=version_134.a

if [ $# -ne 1 ]; then
  echo "usage: $0 DIR" >&2
  exit 2
fi
dir=$1

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    platform=x86_64-linux
    sha256=1d36402f83ccef82f7d53ed5cc4a1f55b73b4e9e141e469397cdcdc33d46f6dd
    ;;
  Linux-aarch64)
    platform=aarch64-linux
    sha256=9dee1c7735f4aaff2a18bd62b6087147f49dff66e709de436ffa7560a208c4df
    ;;
  Darwin-arm64)
    platform=arm64-macos
    sha256=59b85a599916ea2956cf2cd83d7daf26911b3aa695c2102bb1daf39b818d732c
    ;;
  Darwin-x86_64)
    platform=x86_64-macos
    sha256=d79456af91d338282f04bce729445c84da569442b91fb1f0eab2c94175ed99ac
    ;;
  *)
    echo "no binaryen $version archive is recorded for $(uname -s) $(uname -m)" >&2
    exit 1
    ;;
esac

archive=binaryen-$version-$platform.tar.gz
mkdir -p "$dir"
curl --fail --silent --show-error --location --output "$dir/$archive" \
  "https://github.com/WebAssembly/binaryen/releases/download/$version/$archive"

if command -v sha256sum >/dev/null; then
  actual=$(sha256sum "$dir/$archive" | awk '{print $1}')
else
  actual=$(shasum -a 256 "$dir/$archive" | awk '{print $1}')
fi
if [ "$actual" != "$sha256" ]; then
  echo "$archive has SHA-256 $actual, not the $sha256 recorded" >&2
  rm -f "$dir/$archive"
  exit 1
fi

tar -xzf "$dir/$archive" -C "$dir"
rm -f "$dir/$archive"
echo "$(cd "$dir/binaryen-$version/bin" && pwd)"
