#!/usr/bin/env bash
set -euo pipefail
echo "quiet $*" >>"$FAKE/quiet.log"
[ ! -f "$FAKE/noisy" ]
