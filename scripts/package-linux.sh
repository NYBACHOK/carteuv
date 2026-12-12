#!/usr/bin/env bash
# Build the Linux release binary and the Debian and RPM packages.
#
# Requirements:
#   cargo install cargo-deb cargo-generate-rpm --locked
#   GStreamer development packages (see README.md)
set -euo pipefail

cd "$(dirname "$0")/.."

cargo build --locked --release -p carteuv-ui --bin carteuv
cargo deb -p carteuv-ui --no-build
cargo generate-rpm -p carteuv-ui

shopt -s nullglob
packages=(target/debian/*.deb target/generate-rpm/*.rpm)
if ((${#packages[@]} == 0)); then
  echo 'error: no packages were produced' >&2
  exit 1
fi

printf '\nPackages:\n'
ls -1 "${packages[@]}"
