#!/usr/bin/env bash
# Build the Linux release binary and the Debian and RPM packages.
#
# Requirements:
#   cargo install cargo-deb cargo-generate-rpm --locked
#   GStreamer development packages (see README.md)
set -euo pipefail

cd "$(dirname "$0")/.."

cargo build --release -p carteuv-ui --bin carteuv
cargo deb -p carteuv-ui --no-build
cargo generate-rpm -p carteuv-ui

printf '\nPackages:\n'
ls -1 target/debian/*.deb target/generate-rpm/*.rpm
