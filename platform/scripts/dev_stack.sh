#!/bin/sh
# Compatibility launcher for the shared development stack implementation.
set -eu
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
exec python3 "$here/dev_stack.py" "$@"
