#!/usr/bin/env bash
# Build the Linux release binary and the Debian and RPM packages.
#
# Requirements:
#   cargo install cargo-deb --version 3.8.0 --locked
#   cargo install cargo-generate-rpm --version 0.21.1 --locked
#   GStreamer development packages (see README.md)
set -euo pipefail

cd "$(dirname "$0")/.."

for tool in cargo-deb cargo-generate-rpm; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "error: $tool is not installed" >&2
    exit 1
  }
done

deb_version=$(cargo deb --version | awk '{print $2}')
rpm_version=$(cargo generate-rpm --version | awk '{print $2}')
if [[ "$deb_version" != "3.8.0" || "$rpm_version" != "0.21.1" ]]; then
  echo "error: expected cargo-deb 3.8.0 and cargo-generate-rpm 0.21.1, got $deb_version and $rpm_version" >&2
  exit 1
fi

rm -f target/debian/*.deb target/generate-rpm/*.rpm

cargo build --locked --release -p carteuv-ui --bin carteuv
cargo deb -p carteuv-ui --no-build
# cargo-generate-rpm has no --no-build option; it rebuilds the release binary.
cargo generate-rpm -p carteuv-ui

shopt -s nullglob
debs=(target/debian/*.deb)
rpms=(target/generate-rpm/*.rpm)
if ((${#debs[@]} == 0)) || ((${#rpms[@]} == 0)); then
  echo 'error: expected both a .deb and an .rpm package' >&2
  exit 1
fi

packages=("${debs[@]}" "${rpms[@]}")
printf '\nPackages:\n'
ls -1 "${packages[@]}"
