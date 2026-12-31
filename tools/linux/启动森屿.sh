#!/bin/bash
set -eu
umask 077
export PATH=/usr/bin:/bin
cd -P -- "$(dirname -- "$0")"
exec python3 -I -B ./launch.py "$@"
