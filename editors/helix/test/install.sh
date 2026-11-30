#!/bin/sh
# Exercise installation, grammar selection, and parser/queries loaded by Helix.
set -eu
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
command -v hx >/dev/null || { printf '%s\n' 'The Helix smoke test requires hx on PATH.' >&2; exit 1; }
exec python3 "$here/test_install.py" "$@"
