#!/bin/sh
# Makes sure a build machine has current stable Rust, installing rustup into
# ~/.cargo if it is missing. Does not edit shell profiles.
set -eu

if ! command -v rustup >/dev/null; then
  installer=$(mktemp)
  trap 'rm -f "$installer"' EXIT
  curl --proto '=https' --tlsv1.2 -sSfL https://sh.rustup.rs -o "$installer"
  sh "$installer" -y --no-modify-path --profile minimal --default-toolchain none
  PATH="$HOME/.cargo/bin:$PATH"
fi
rustup toolchain install stable --profile minimal --component clippy,rustfmt
cargo +stable --version
