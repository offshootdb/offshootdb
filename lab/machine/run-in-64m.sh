#!/usr/bin/env bash
# Runs a command in a memory cgroup of its own with swap off, and says how much it used. It is
# never run as root, and it refuses to start the command unless the limit is really in place.
# The tests run it against a pretend machine on macOS too, so keep it within bash 3.2.
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: run-in-64m.sh [--mb N] -- <command> [argument...]

Runs the command with memory.max at N MiB (default 64) and no swap, in a systemd scope of
the calling user. Page cache that the command fills, and the small shell that wraps it,
count towards the limit. Afterwards it prints the peak and the out-of-memory counts.

Exit code: 137 when the kernel killed a process for memory; 125 when the limit could not
be applied, and the command did not run; 2 on wrong use; otherwise the command's own.
EOF
}

wrong_use() {
    echo "run-in-64m: $*: see --help" >&2
    exit 2
}

# Runs inside the scope, with shell builtins only, so that it adds almost nothing to the memory
# in use. LAB_ROOT points the tests at a pretend machine.
# shellcheck disable=SC2317,SC2329 # It runs from the text that declare -f gives, not from here.
inside() {
    local want=$1 marker=$2 root=${LAB_ROOT:-}
    shift 2
    local line group="" cg max=missing swap=missing code=0 peak=unknown oom=unknown kills=unknown key value
    while IFS= read -r line; do
        case $line in
            0::*) group=${line#0::} ;;
        esac
    done <"$root/proc/self/cgroup"
    cg=$root/sys/fs/cgroup$group
    { read -r max <"$cg/memory.max"; } 2>/dev/null || true
    { read -r swap <"$cg/memory.swap.max"; } 2>/dev/null || true
    if [ "$max" != "$want" ] || [ "$swap" != 0 ]; then
        echo "run-in-64m: the limit is not applied: memory.max is $max and should be $want, memory.swap.max is $swap and should be 0. The memory controller of cgroup v2 must be handed to user sessions" >&2
        echo refused >"$marker"
        exit 125
    fi
    echo running >"$marker"
    # The shell has words of its own for a command that was killed, which would quote this
    # script. They are dropped, and the command keeps the real standard error.
    exec 3>&2
    {
        (
            # When memory runs out the kernel should end the command, not the shell that reports it.
            echo 1000 2>/dev/null >/proc/self/oom_score_adj || true
            exec "$@" 2>&3 3>&-
        ) || code=$?
    } 2>/dev/null
    exec 3>&-
    { read -r peak <"$cg/memory.peak"; } 2>/dev/null || true
    while read -r key value; do
        case $key in
            oom) oom=$value ;;
            oom_kill) kills=$value ;;
        esac
    done <"$cg/memory.events"
    echo "run-in-64m: peak_bytes=$peak oom=$oom oom_kill=$kills" >&2
    echo reported >"$marker"
    case $kills in
        0 | unknown) exit "$code" ;;
        *) exit 137 ;;
    esac
}

mb=64
while [ "$#" -gt 0 ]; do
    case $1 in
        --mb)
            case ${2:-} in
                '' | 0* | *[!0-9]*) wrong_use "--mb needs a whole number above 0" ;;
            esac
            mb=$2
            shift 2
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        --)
            shift
            break
            ;;
        *) wrong_use "unknown argument $1 (the command comes after --)" ;;
    esac
done
[ "$#" -gt 0 ] || wrong_use "no command after --"
[ "$(id -u)" -ne 0 ] || wrong_use "run it as the lab user, not as root, so that the command does not run as root"

if ! command -v systemd-run >/dev/null 2>&1; then
    echo "run-in-64m: systemd-run is missing: this needs Linux with systemd (on a Mac, cargo xtask linux)" >&2
    exit 125
fi
# A shell that no login started, as from cron or a unit, may not say where the user's manager is.
if [ -z "${XDG_RUNTIME_DIR:-}" ] && [ -d "/run/user/$(id -u)" ]; then
    XDG_RUNTIME_DIR=/run/user/$(id -u)
    export XDG_RUNTIME_DIR
fi

properties=(-p "MemoryMax=${mb}M" -p MemorySwapMax=0)
version=$(systemd-run --version | awk 'NR == 1 { print $2 }')
version=${version%%[!0-9]*}
# From systemd 253 a scope has an OOM policy, and without this one systemd may end the whole
# scope after a kill, before the peak is read.
if [ "${version:-0}" -ge 253 ]; then
    properties+=(-p OOMPolicy=continue)
fi

marker=$(mktemp "${TMPDIR:-/tmp}/run-in-64m.XXXXXX")
trap 'rm -f "$marker"' EXIT
code=0
systemd-run --user --scope --quiet "${properties[@]}" -- \
    bash -c "set -euo pipefail; $(declare -f inside); inside \"\$@\"" run-in-64m \
    $((mb * 1024 * 1024)) "$marker" "$@" || code=$?
state=""
{ read -r state <"$marker"; } 2>/dev/null || true
case $state in
    '')
        echo "run-in-64m: no scope was started: see the message above. The user needs a running manager: sudo loginctl enable-linger $(id -un), which setup.sh does" >&2
        exit 125
        ;;
    running)
        echo "run-in-64m: the wrapping shell ended before it could report (exit $code): the whole scope was ended, most likely for memory" >&2
        ;;
esac
exit "$code"
