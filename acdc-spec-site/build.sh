#!/usr/bin/env bash
# Builds the spec site: stage the sources, render every page with one `acdc convert`, replace <out-dir>.
#
#   build.sh [--offline <fixture-dir>] <out-dir>
#
# <fixture-dir> holds `repo/` (a git repo with `main` and the merge request commits) and
# `mrs.json` (the saved merge request list). Offline mode runs no network command.
#
# Environment: ACDC (default `acdc`), SPEC_SITE (default `acdc-spec-site`),
# PAGE_TIMEOUT (seconds per page, default 120), TODAY (YYYY-MM-DD, optional).
#
# Exit codes: 0 built, 1 build failure, 2 usage error or an <out-dir> that isn't ours to replace.
set -euo pipefail

ACDC=${ACDC:-acdc}
SPEC_SITE=${SPEC_SITE:-acdc-spec-site}
PAGE_TIMEOUT=${PAGE_TIMEOUT:-120}
SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
ASSETS=$SCRIPT_DIR/assets
# An empty file in the site root that marks a directory as an earlier build of ours.
SENTINEL=.acdc-spec-site-build

REPO_URL=https://gitlab.eclipse.org/eclipse/asciidoc-lang/asciidoc-lang.git
MRS_URL='https://gitlab.eclipse.org/api/v4/projects/eclipse%2Fasciidoc-lang%2Fasciidoc-lang/merge_requests?state=opened&per_page=100'

usage() {
  echo "usage: build.sh [--offline <fixture-dir>] <out-dir>" >&2
  exit 2
}

offline=
fixture=
out=
have_out=
while (($#)); do
  case $1 in
    --offline)
      (($# >= 2)) || usage
      offline=1
      fixture=$2
      shift 2
      ;;
    -*) usage ;;
    *)
      [[ -z $have_out ]] || usage
      have_out=1
      out=$1
      shift
      ;;
  esac
done
[[ -n $have_out ]] || usage
[[ -n $out ]] || { echo "build.sh: the output directory can't be empty" >&2; exit 2; }

# 1. Tools.
tools=(git jq realpath "$ACDC" "$SPEC_SITE" timeout)
[[ -n $offline ]] || tools+=(curl)
for tool in "${tools[@]}"; do
  command -v "$tool" >/dev/null || { echo "build.sh: $tool not found" >&2; exit 1; }
done

if [[ $OSTYPE == msys* ]]; then
  # The manifest is read one line at a time. Native Windows jq otherwise writes CRLF.
  jq() { command jq --binary "$@"; }
  # This attribute is a site URL. Git Bash converts the other filesystem arguments for acdc.exe.
  export MSYS2_ARG_CONV_EXCL="stylesdir=${MSYS2_ARG_CONV_EXCL:+;$MSYS2_ARG_CONV_EXCL}"
fi

# 2. The output directory is ours to replace: absent, empty, or an earlier build (it holds the
# sentinel). Never this script's own directory or one above it. Nothing has touched the disk yet.
while [[ $out == */ && $out != / ]]; do out=${out%/}; done
real_out=$(realpath -m -- "$out")
if [[ $real_out == / || $SCRIPT_DIR == "$real_out" || $SCRIPT_DIR == "$real_out"/* ]]; then
  echo "build.sh: $out is this script's directory or one above it; not replacing it" >&2
  exit 2
fi
if [[ -e $out || -L $out ]]; then
  if [[ ! -d $out ]]; then
    echo "build.sh: $out exists and isn't a directory" >&2
    exit 2
  fi
  # A listing that fails reads as empty: stop instead.
  listing=$(ls -A -- "$out") || { echo "build.sh: can't list $out; not replacing it" >&2; exit 2; }
  if [[ -n $listing && ! -f $out/$SENTINEL ]]; then
    echo "build.sh: $out isn't empty and isn't an earlier build (no $SENTINEL); not replacing it" >&2
    exit 2
  fi
fi
if [[ -n $offline ]]; then
  [[ -d $fixture/repo && -f $fixture/mrs.json ]] || {
    echo "build.sh: $fixture needs repo/ and mrs.json" >&2
    exit 2
  }
fi

# 3. Scratch space, and the siblings of <out-dir> the swap uses; all removed on exit.
parent=$(dirname -- "$out")
name=$(basename -- "$out")
work=$(mktemp -d)
new=
old=
cleanup() {
  rm -rf -- "$work"
  [[ -z $new ]] || rm -rf -- "$new"
  [[ -z $old ]] || rm -rf -- "$old"
}
trap cleanup EXIT

# 4. The repository and the merge request list.
if [[ -n $offline ]]; then
  cp -R -- "$fixture/repo" "$work/repo"
  cp -- "$fixture/mrs.json" "$work/mrs.json"
else
  export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
  # Every blob up to 2 MiB, acdc-spec-site's image limit, comes in this one download; git leaves
  # out blobs of at least blob_limit bytes, and acdc-spec-site never fetches what's left out.
  blob_limit=$((2 * 1024 * 1024 + 1))
  git -c core.symlinks=false clone "--filter=blob:limit=$blob_limit" --no-checkout "$REPO_URL" "$work/repo"
  git -C "$work/repo" fetch "--filter=blob:limit=$blob_limit" origin '+refs/merge-requests/*/head:refs/remotes/mr/*'
  curl -fsS --max-time 60 -D "$work/mrs.headers" -o "$work/mrs.json" "$MRS_URL"
  # MRS_URL asks for 100 per page, GitLab's most: a next page means open merge requests are left out.
  next_page=$(awk -F: 'tolower($1) == "x-next-page" { print $2 }' "$work/mrs.headers" | tr -d ' \t\r')
  if [[ -n $next_page ]]; then
    echo "::warning::GitLab has more than 100 open merge requests; the SDRs in review are incomplete"
  fi
fi

# 5. Stage. Exit 0 even when some SDRs were skipped; the annotations it prints are the report.
stage_args=(stage --repo "$work/repo" --mrs "$work/mrs.json" --out "$work/stage")
[[ -z ${TODAY:-} ]] || stage_args+=(--today "$TODAY")
"$SPEC_SITE" "${stage_args[@]}"

# A staged path comes from our own tool, but the inputs are hostile: keep it inside its tree.
safe_path() {
  local p=$1
  if [[ -z $p || $p == /* || $p == .. || $p == ../* || $p == */../* || $p == */.. ]]; then
    echo "build.sh: refusing the path '$p' from pages.json" >&2
    exit 1
  fi
}

mkdir -p -- "$work/site"
: >"$work/failed.txt"

# The manifest drives every `-a` below, and the docinfo trusts its values to be escaped. So it
# fails closed: a malformed manifest, or an entry that doesn't carry exactly its kind's
# attributes, stops the build before anything renders. jq checks only the last of several
# top-level values, so there must be exactly one.
pages=$work/stage/pages.json
fail() {
  echo "build.sh: $*" >&2
  exit 1
}
jq -e --slurp 'length == 1 and (.[0] | type == "array" and all(.[]; type == "object"))' "$pages" >/dev/null ||
  fail "pages.json isn't exactly one list of entries"
for kind in in-review accepted outline document index; do
  names=$("$SPEC_SITE" attribute-names "$kind") || fail "can't read the attribute names of $kind"
  want=$(jq -Rn '[inputs | select(. != "")]' <<<"$names") || fail "can't read the attribute names of $kind"
  jq -e --arg kind "$kind" --argjson want "$want" '
    [.[] | select(.kind == $kind)]
    | all(
        (.source | type == "string") and (.out | type == "string")
        and (.attributes | type == "object")
        and ((.attributes | keys) == ($want | sort))
        and all(.attributes[]; type == "string")
      )' "$pages" >/dev/null || fail "an $kind entry of pages.json doesn't carry exactly its attributes"
  for file in docinfo.html docinfo-header.html; do
    [[ -f $ASSETS/docinfo/$kind/$file ]] || fail "missing $ASSETS/docinfo/$kind/$file"
  done
done
jq -e '
  all(.[]; .kind as $k | ["in-review", "accepted", "outline", "document", "index"] | index($k) != null)
  and any(.[]; .kind == "outline") and any(.[]; .kind == "index")' "$pages" >/dev/null ||
  fail "pages.json has an unknown kind, or lacks the outline or the index"
# Each value is read as one line, and `-a name=value@` would let the document override it.
jq -e 'all(.[].attributes[]; (test("\\p{Cc}") or endswith("@")) | not)' "$pages" >/dev/null ||
  fail "a value in pages.json holds a control character or ends with @"

entries_json=$(jq -c '.[]' "$pages") || fail "can't read pages.json"
mapfile -t entries <<<"$entries_json"

# render_entry <entry-json>: one `acdc convert` call. Returns acdc's exit status, or 1 when
# anything before it fails. Every step is checked here: callers use it in a `||` context, where
# `set -e` is off.
render_entry() {
  local entry=$1 kind source dest rc=0 line attrs_out attrs
  kind=$(jq -r '.kind' <<<"$entry") || exit 1
  source=$(jq -r '.source' <<<"$entry") || exit 1
  dest=$(jq -r '.out' <<<"$entry") || exit 1
  safe_path "$source"
  safe_path "$dest"
  # Safe mode confines docinfo to the page directory. Stage only our two
  # trusted files in a fresh directory, even for pages that share a folder.
  local docinfo
  docinfo=$(mktemp -d "$(dirname -- "$work/stage/$source")/.docinfo.XXXXXXXX") || return 1
  cp -- "$ASSETS/docinfo/$kind/"{docinfo,docinfo-header}.html "$docinfo/" || return 1
  local args=(
    -S safe
    -a stylesheet=spec.css -a stylesdir=/spec/assets -a linkcss
    # data-uri embeds the images beside each source, so the site publishes no image files.
    -a 'webfonts!' -a nofooter -a data-uri -a 'copycss!'
    -a docinfo=shared -a "docinfodir=${docinfo##*/}"
    -a toc=right -a toc-title='On this page' -a toclevels=2
    # Terminal previews render only with the terminal extension selected.
    --extension terminal
    -a source-highlighter=giallo -a dark-mode=auto -a acdc-terminal
    -a sectanchors
    # A document header can set these itself: lock them so a merge request can't.
    -a docinfosubs=attributes -a 'csp!' -a 'noheader!'
    # Class mode would make acdc write acdc-highlight.css into stylesdir, and a header can ask for it.
    -a highlight-css=inline
    # These two land in acdc's own <head>, ahead of the CSP <meta>, unescaped.
    -a 'max-width!' -a lang=en
  )
  # The index has no TOC: its right column holds the docinfo's "Also here" links.
  if [[ $kind == index ]]; then
    args+=(-a 'toc!')
  fi
  attrs_out=$(jq -r '.attributes | to_entries[] | "\(.key)=\(.value)"' <<<"$entry") || exit 1
  mapfile -t attrs <<<"$attrs_out"
  for line in "${attrs[@]}"; do
    [[ -z $line ]] || args+=(-a "$line")
  done
  mkdir -p -- "$(dirname -- "$work/site/$dest")" || return 1
  timeout -k 10 "$PAGE_TIMEOUT" "$ACDC" convert "${args[@]}" -o "$work/site/$dest" "$work/stage/$source" || rc=$?
  if ((rc != 0)); then
    rm -f -- "$work/site/$dest"
  fi
  return "$rc"
}

# 6. SDR pages. One that fails to render is left out of the site and the index; the rest build.
# failed.txt names each failed page by its `out` path, which `index --skip` matches.
for entry in "${entries[@]}"; do
  kind=$(jq -r '.kind' <<<"$entry") || exit 1
  [[ $kind == in-review || $kind == accepted ]] || continue
  rc=0
  render_entry "$entry" || rc=$?
  if ((rc != 0)); then
    source=$(jq -r '.source' <<<"$entry") || exit 1
    dest=$(jq -r '.out' <<<"$entry") || exit 1
    echo "::warning::$source: acdc failed (exit $rc)"
    echo "$dest" >>"$work/failed.txt"
  fi
done

# 7. The index leaves out the failed SDRs; then everything else. A failure here is fatal.
"$SPEC_SITE" index --stage "$work/stage" --skip "$work/failed.txt"
for entry in "${entries[@]}"; do
  kind=$(jq -r '.kind' <<<"$entry") || exit 1
  [[ $kind != in-review && $kind != accepted ]] || continue
  rc=0
  render_entry "$entry" || rc=$?
  if ((rc != 0)); then
    echo "build.sh: acdc failed (exit $rc) on $(jq -r '.source' <<<"$entry")" >&2
    exit 1
  fi
done

# 8. Assets.
mkdir -p -- "$work/site/assets"
cp -- "$ASSETS/spec.css" "$ASSETS/spec.js" "$work/site/assets/"
: >"$work/site/$SENTINEL"

# 9. Broken links are warnings; check-links exits 0 unless the site is unreadable.
"$SPEC_SITE" check-links "$work/site"

# 10. Swap. Copy next to <out-dir> first so the replacement is a rename on one filesystem, then
# keep the window with no site as small as two renames.
mkdir -p -- "$parent"
new=$(mktemp -d -- "$parent/.$name.new.XXXXXX")
cp -R -- "$work/site/." "$new/"
chmod 755 -- "$new"
if [[ -e $out || -L $out ]]; then
  old=$(mktemp -u -- "$parent/.$name.old.XXXXXX")
  mv -- "$out" "$old"
fi
mv -- "$new" "$out"
new=
echo "build.sh: built $out"
