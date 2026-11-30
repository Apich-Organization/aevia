#!/bin/sh
# Compatibility launcher for registry deployment.
set -eu
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
exec python3 "$here/deploy.py" "$@"
