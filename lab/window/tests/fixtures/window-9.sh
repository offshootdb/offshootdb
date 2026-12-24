#!/usr/bin/env bash
# A window of toy steps, for the tests of kit.sh and server.sh. Files in $FAKE/ctl say what goes
# wrong: fail-<step>, kill-<step> (once: the server's program is killed, as by a power cut) and
# finding.
# shellcheck disable=SC2329,SC2317,SC2016,SC2034
set -euo pipefail

WINDOW_USES_WITH=no

window_steps() {
    step prepare flags=first,machine run='f9_prepare' small='f9_prepare'
    step two results=evidence/two.txt run='f9_step two' small='f9_step two'
    step three flags=reboot run='f9_step three' small='f9_step three'
    step four flags=machine results=evidence/four.txt run='f9_step four' small='f9_step four'
    step measure flags=measuring,gate,run results='results/toy/*.json' run='f9_measure' small='f9_measure'
    step check flags=gate after=measure results=evidence/check.txt run='f9_step check' small='f9_step check'
    hold look flags=gate after=measure about="the toy result"
    laptop mine run='f9_mine' small='f9_mine'
    step uses-mine results=evidence/mine.txt \
        run='cp "$LAB_INBOX/mine.txt" "$LAB_EVIDENCE/mine.txt"' \
        small='cp "$LAB_INBOX/mine.txt" "$LAB_EVIDENCE/mine.txt"'
    step last flags=gate run='f9_step last' small='f9_step last'
}

f9_prepare() {
    f9_step prepare
    mkdir -p "$LAB_MOUNT/work"
}

f9_step() {
    local name=$1
    echo "$name" >>"$FAKE/ran"
    if [ -f "$FAKE/ctl/kill-$name" ]; then
        rm "$FAKE/ctl/kill-$name"
        kill -9 "$PPID"
        exit 1
    fi
    if [ -f "$FAKE/ctl/fail-$name" ]; then
        echo "toy failure of $name"
        exit 1
    fi
    echo "$name done at $LAB_COMMIT" >"$LAB_EVIDENCE/$name.txt"
}

f9_measure() {
    local n=1
    f9_step measure
    mkdir -p lab/results/toy "$LAB_WORK/progress/measure"
    while [ -e "lab/results/toy/day-$n.json" ]; do
        n=$((n + 1))
    done
    echo "{\"result\": $n, \"commit\": \"$LAB_COMMIT\"}" >"lab/results/toy/day-$n.json"
    if [ -f "$FAKE/ctl/finding" ]; then
        mkdir -p "$LAB_WORK/progress/findings"
        echo '{"what": "a toy finding"}' >"$LAB_WORK/progress/findings/$LAB_COMMIT-1.json"
        echo "a finding"
        exit 1
    fi
    echo part >"$LAB_WORK/progress/measure/part"
}

f9_mine() {
    echo "token=${TOKEN:-none}" >"$FAKE/laptop-token"
    echo hello >"$LAB_OUT/mine.txt"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    # shellcheck source=/dev/null
    . "$(cd "$(dirname "$0")" && pwd)/kit.sh"
    kit_main 9 "$@"
fi
