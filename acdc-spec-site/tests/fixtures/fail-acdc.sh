#!/usr/bin/env bash
# Wraps the real acdc ($REAL_ACDC) for the build tests. Fails or hangs on chosen sources.
#   FAIL_MATCH  exit 1 when the source path contains it (default sdr-098)
#   HANG_MATCH  sleep 30 seconds when the source path contains it (default sdr-097)
set -euo pipefail

: "${REAL_ACDC:?REAL_ACDC must name the real acdc}"
fail_match=${FAIL_MATCH:-sdr-098}
hang_match=${HANG_MATCH:-sdr-097}

for arg in "$@"; do
  case $arg in
    *.adoc)
      if [[ $arg == *"$fail_match"* ]]; then
        echo "fail-acdc.sh: failing on $arg" >&2
        exit 1
      fi
      if [[ $arg == *"$hang_match"* ]]; then
        exec sleep 30
      fi
      ;;
  esac
done
exec "$REAL_ACDC" "$@"
