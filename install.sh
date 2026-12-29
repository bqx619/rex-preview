#!/bin/sh
# Build rex-preview from source and configure Rex via `rex-preview setup`.
# Pass --uninstall to remove Rex Preview from Rex configuration.
set -eu
cd "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"

if [ "${1:-}" = "--uninstall" ] || [ "${1:-}" = "uninstall" ]; then
  shift
  if [ -x ./target/release/rex-preview ]; then
    exec ./target/release/rex-preview uninstall "$@"
  fi
  cargo build --locked --release
  exec ./target/release/rex-preview uninstall "$@"
fi

for tool in rex cargo; do
  command -v "$tool" >/dev/null || { echo "Missing required dependency: $tool" >&2; exit 1; }
done

cargo build --locked --release
exec ./target/release/rex-preview setup --copy-binary --lua-dir "$PWD/lua" "$@"
