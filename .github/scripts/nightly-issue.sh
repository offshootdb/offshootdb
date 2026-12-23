#!/usr/bin/env bash
# For the nightly workflow.
#
#   collect <job> <artifact url> <log> <folder>
#       Writes what a failed job saw into <folder>. The url may be empty.
#   report <folder>
#       Opens the one open issue labelled nightly, or comments on it, with <folder>/run.md,
#       <folder>/results.txt and everything collect wrote below <folder>. Needs GH_TOKEN and
#       GH_REPO for `gh`.
#
# Text comes from files and reaches `gh` through a file: none of it is run as shell code.
# Nothing here prints the environment.
set -euo pipefail

usage() {
  echo "usage: nightly-issue.sh collect <job> <url> <log> <folder> | report <folder>" >&2
  exit 2
}

collect() {
  local job=$1 url=$2 log=$3 out=$4
  mkdir -p "$out"
  {
    printf '### %s\n\n' "$job"
    if [ -n "$url" ]; then
      printf 'Log and inputs: %s\n\n' "$url"
    fi
  } >"$out/head.md"
  if [ ! -f "$log" ]; then
    echo "There is no log: the job failed before its tests ran." >"$out/details.txt"
    return
  fi
  {
    echo "Seeds, inputs and failures:"
    grep -aE 'TEST_SEED=|FUZZ_INPUT=|INFO: Seed: |Test unit written to|^seeds: |FAILED' "$log" | head -n 40 || true
    echo
    echo "End of the log:"
    tail -n 40 "$log"
  } | cut -c 1-300 >"$out/details.txt"
}

report() {
  local folder=$1 body file number
  body=$(mktemp)
  {
    cat "$folder/run.md"
    echo
    # Indented text is shown as it is: nothing in it is Markdown or a mention.
    sed 's/^/    /' "$folder/results.txt"
    while IFS= read -r file; do
      echo
      cat "$file"
      sed 's/^/    /' "$(dirname "$file")/details.txt"
    done < <(find "$folder" -name head.md | sort)
  } >"$body"
  # GitHub refuses a body over 65,536 characters.
  head -c 60000 "$body" >"$body.cut"

  number=$(gh issue list --label nightly --state open --limit 1 --json number --jq '.[].number')
  if [ -n "$number" ]; then
    gh issue comment "$number" --body-file "$body.cut"
  else
    gh label create nightly --color B60205 --description "The nightly run failed" --force
    gh issue create --title "The nightly run failed" --label nightly --body-file "$body.cut"
  fi
  rm -f "$body" "$body.cut"
}

case "${1:-}" in
  collect)
    [ $# -eq 5 ] || usage
    collect "$2" "$3" "$4" "$5"
    ;;
  report)
    [ $# -eq 2 ] || usage
    report "$2"
    ;;
  *) usage ;;
esac
