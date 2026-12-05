#!/usr/bin/env bash
# Wraps the real acdc-spec-site ($REAL_SPEC_SITE) for the build tests. After `stage`, rewrites
# the pages.json it wrote with the jq filter in $TAMPER.
set -euo pipefail

: "${REAL_SPEC_SITE:?REAL_SPEC_SITE must name the real acdc-spec-site}"
: "${TAMPER:?TAMPER must hold a jq filter}"
"$REAL_SPEC_SITE" "$@"
[[ ${1-} == stage ]] || exit 0
out=
while (($#)); do
  if [[ $1 == --out && $# -ge 2 ]]; then
    out=$2
  fi
  shift
done
[[ -n $out ]] || { echo "tamper-spec-site.sh: stage had no --out" >&2; exit 1; }
jq "$TAMPER" "$out/pages.json" >"$out/pages.json.tampered"
mv -- "$out/pages.json.tampered" "$out/pages.json"
