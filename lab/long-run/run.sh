#!/usr/bin/env bash
# The long run of contracts A9, on the owner's own computer, at night. Keep it within bash 3.2.
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
results=$repo/lab/results/long
# Each run has seeds of its own: from FIRST, SEEDS for each earlier file in lab/results/long.
FIRST=10000000000
SEEDS=20000
FUZZ_SECS=3600

usage() {
    cat <<'EOF'
Usage: lab/long-run/run.sh
       lab/long-run/run.sh --proof <commit>

Without arguments it runs, on this computer: one hour of fuzzing for each target group, 20,000
new crash seeds for each suite, the slow tests in the Linux VM, and the tests of bench's rivals
feature. It writes lab/results/long/<date>-<n>.json with the commit, the seeds and each job's
outcome, also when a job fails; a failure then opens or updates the issue labelled nightly.

--proof <commit>  Whether "Long runs green" holds for that commit: the last seven runs are
                  complete and green, each on seeds of its own, the last on that commit. The
                  workflow nightly.yml must be green on it too, which this does not check.
EOF
}

die() {
    echo "long-run: $*" >&2
    exit 1
}

proof() {
    local commit reasons files
    commit=$(git -C "$repo" rev-parse -q --verify "$1^{commit}") || die "there is no commit $1 here"
    files=("$results"/*.json)
    [ -f "${files[0]}" ] || die "lab/results/long holds no run yet: give lab/long-run/run.sh"
    reasons=$(jq -n -r --arg commit "$commit" '
        [inputs | . + {file: (input_filename | split("/") | last)}] | sort_by(.started_utc) as $all
        | if ($all | length) < 7 then "only \($all | length) long runs: seven are needed"
          else $all[-7:] as $seven
          | ($seven[] | select(.complete != true) | "\(.file) is not complete"),
            ($seven[] | select(.green != true) | "\(.file) is not green"),
            ($seven[] | select(.dirty != false) | "\(.file) ran on a changed working tree"),
            ($seven[] as $a | $all[]
             | select(.file != $a.file and .seeds.start < $a.seeds.start + $a.seeds.count
                      and $a.seeds.start < .seeds.start + .seeds.count)
             | "\($a.file) ran seeds that \(.file) ran too"),
            ($seven[-1] | select(.commit != $commit)
             | "the last run, \(.file), was on commit \(.commit[0:12]), not on \($commit[0:12])")
          end' "${files[@]}") || die "a file in lab/results/long is not a run's JSON: read the line above"
    if [ -n "$reasons" ]; then
        printf '%s\n' "$reasons"
        echo "Long runs are not green on ${commit:0:12}."
        return 1
    fi
    echo "Long runs green on ${commit:0:12}. The nightly workflow must be green on it too."
}

# job <name> <command...>: runs it, keeps its log, and notes how it ended.
job() {
    local name=$1 since outcome=passed log
    shift
    jobs=$((jobs + 1))
    log=$logs/$jobs.log
    echo "== $name"
    since=$(date +%s)
    "$@" 2>&1 | tee "$log" || outcome=failed
    printf '%s\t%s\t%s\t%s\n' "$name" "$outcome" "$(($(date +%s) - since))" "$jobs" >>"$logs/jobs"
    [ "$outcome" = passed ] || failed=$((failed + 1))
}

# A log without the names of this computer and its users, as it may reach the issue.
clean_log() {
    local host
    host=$(hostname 2>/dev/null || true)
    sed -e "s|$HOME|~|g" -e 's|/Users/[^/ :"]*|/Users/~|g' -e 's|/home/[^/ :"]*|/home/~|g' \
        -e "s|${host:-no-host-name}|<host>|g" "$1"
}

open_issue() {
    local folder=$logs/issue name outcome seconds number
    mkdir -p "$folder"
    printf 'The long run on the owner'\''s computer failed, on commit %s, seeds %s to %s.\n' \
        "$commit" "$start" "$((start + SEEDS - 1))" >"$folder/run.md"
    : >"$folder/results.txt"
    while IFS=$'\t' read -r name outcome seconds number; do
        printf '%-7s %6ss  %s\n' "$outcome" "$seconds" "$name" >>"$folder/results.txt"
        [ "$outcome" = failed ] || continue
        clean_log "$logs/$number.log" >"$logs/$number.clean"
        bash "$repo/.github/scripts/nightly-issue.sh" collect "$name" "" "$logs/$number.clean" "$folder/$number"
    done <"$logs/jobs"
    (cd "$repo" && bash .github/scripts/nightly-issue.sh report "$folder")
}

finish() {
    local code=$? complete=false green=false file n=1
    trap - EXIT
    [ "$planned_all" = false ] || complete=true
    { [ "$complete" = true ] && [ "$failed" = 0 ]; } && green=true
    mkdir -p "$results"
    while [ -e "$results/${started%T*}-$n.json" ]; do
        n=$((n + 1))
    done
    file=$results/${started%T*}-$n.json
    jq -R -s --arg commit "$commit" --argjson dirty "$dirty" --arg started "$started" \
        --arg finished "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --argjson start "$start" \
        --argjson count "$SEEDS" --argjson complete "$complete" --argjson green "$green" '
        {commit: $commit, dirty: $dirty, started_utc: $started, finished_utc: $finished,
         seeds: {start: $start, count: $count}, complete: $complete, green: $green,
         jobs: [split("\n")[] | select(length > 0) | split("\t")
                | {name: .[0], outcome: .[1], seconds: (.[2] | tonumber)}]}' <"$logs/jobs" >"$file"
    echo "long-run: wrote ${file#"$repo"/}: complete $complete, green $green"
    if [ "$failed" -gt 0 ]; then
        open_issue || echo "long-run: could not file the issue: read the line above (gh auth login?), the logs are in $logs" >&2
        exit 1
    fi
    rm -rf "$logs"
    [ "$green" = true ] || exit "$((code == 0 ? 1 : code))"
}

main() {
    local groups suites group suite earlier
    case ${1:-} in
        -h | --help)
            usage
            return 0
            ;;
        --proof)
            [ "$#" -eq 2 ] || die "--proof needs a commit"
            command -v jq >/dev/null 2>&1 || die "jq is missing: brew install jq"
            proof "$2"
            return
            ;;
        '') ;;
        *)
            usage >&2
            return 2
            ;;
    esac
    # A sleeping computer runs nothing.
    if [ "$(uname -s)" = Darwin ] && [ -z "${LAB_AWAKE:-}" ] && command -v caffeinate >/dev/null 2>&1; then
        LAB_AWAKE=1 exec caffeinate -i bash "${BASH_SOURCE[0]}"
    fi
    for tool in jq cargo git; do
        command -v "$tool" >/dev/null 2>&1 || die "$tool is missing on this computer"
    done
    cd "$repo"
    commit=$(git rev-parse HEAD)
    dirty=false
    [ -z "$(git status --porcelain --untracked-files=all | grep -v '^?? lab/results/' || true)" ] || dirty=true
    [ "$dirty" = false ] || echo "long-run: the working tree is changed, so this run will not count for --proof" >&2
    started=$(date -u +%Y-%m-%dT%H:%M:%SZ)
    earlier=$(find "$results" -name '*.json' 2>/dev/null | wc -l)
    start=$((FIRST + SEEDS * earlier))
    logs=$(mktemp -d "${TMPDIR:-/tmp}/long-run.XXXXXX")
    : >"$logs/jobs"
    jobs=0 failed=0 planned_all=false
    trap finish EXIT
    trap 'exit 130' INT TERM

    groups=$(cargo xtask nightly groups) || die "cargo xtask nightly groups failed"
    suites=$(cargo xtask nightly suites) || die "cargo xtask nightly suites failed"
    for group in $(jq -r '.[]' <<<"$groups"); do
        job "fuzz $group" cargo xtask nightly fuzz --group "$group" --secs "$FUZZ_SECS"
    done
    for suite in $(jq -r '.[]' <<<"$suites"); do
        job "crash $suite" cargo xtask sim "$suite" --seeds "$SEEDS" --start "$start"
    done
    job "slow tests" cargo xtask nightly slow
    job "rivals tests" env CARGO_BUILD_JOBS=2 cargo test -p bench --features rivals
    planned_all=true
}

main "$@"
