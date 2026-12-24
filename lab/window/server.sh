#!/usr/bin/env bash
# The server half of a rental window (contracts A12). It runs the steps of window-<n>.sh in order,
# writes the ledger, and goes on after a lost connection and after a reboot, as the user unit
# lab-window. kit.sh sources this file for the list of steps and for the helpers both halves use.
# Keep it within bash 3.2: the tests run it on macOS.
#
# Functions that only the window script or kit.sh calls, and variables they read, look unused here.
# shellcheck disable=SC2034
set -euo pipefail

server_usage() {
    cat <<'EOF'
Usage: server.sh <window> <command> [argument...]

The server half of window-<window>.sh. kit.sh on the owner's computer calls it over ssh; nobody
needs to call it by hand, except to read why a step failed.

  run                              Run the steps that are not finished, in order. The unit
                                   lab-window does this.
  state                            Every step and where the window stands.
  export                           Copy what the owner needs into one folder, with a MANIFEST.
  sign <hold> <login> <yes|no>     Record the owner's answer to a hold.
  again <run> <login> <reason>     Repeat one finished run. The old result files stay.
  laptop-done <step> <exit code>   Record a step that ran on the owner's computer.
  begin                            What start does before the unit runs.
  inbox                            Where a laptop step's files go.

It reads <base>/window-<window>.conf, which start writes, where <base> is LAB_BASE or
~/lab-window. The ledger is <work_dir>/window/<window>/ledger.jsonl, with work_dir /lab/work.
EOF
}

# ---------------------------------------------------------------------------------------------
# Helpers that kit.sh and the step commands use too.

lab_die() {
    echo "${LAB_PROG:-window}: $*" >&2
    exit 1
}

lab_now() { date -u +%Y-%m-%dT%H:%M:%SZ; }

lab_sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1"
    else
        shasum -a 256 "$1"
    fi | awk '{ print $1 }'
}

# Makes what was written to a file durable. Where sync takes no file, the whole system is synced.
lab_sync() { sync "$1" 2>/dev/null || sync; }

# ---------------------------------------------------------------------------------------------
# The list of steps. A window script defines window_steps, which calls step, hold and laptop.
#
#   step <name> flags=<a,b> after=<steps> results=<globs> run=<command> small=<command>
#
# flags: first (runs before the ledger can be written, and again when /lab/work is missing),
# machine (counts for every commit on this machine), measuring (waits for a quiet machine),
# gate (does not run after a finding or a "no"), reboot (the machine restarts after it),
# run (can be repeated with again). after: a repeat of one of these repeats this one too.
# about: what the owner reads before signing a hold.
# results: files below results/ (lab/results) or evidence/, as glob patterns. run is the command
# on the machine of a window, small the one of a rehearsal.

STEP_COUNT=0
STEP_KIND=()
STEP_NAME=()
STEP_FLAGS=()
STEP_AFTER=()
STEP_RESULTS=()
STEP_ABOUT=()
STEP_RUN=()
STEP_SMALL=()

step() { lab_add step "$@"; }
hold() { lab_add hold "$@"; }
laptop() { lab_add laptop "$@"; }

lab_add() {
    local kind=$1 name=$2 part flags="" after="" results="" about="" run="" small=""
    shift 2
    case $name in
        '' | *[!a-z0-9-]*) lab_die "step name \"$name\": use a-z, 0-9 and - only" ;;
    esac
    for part in "$@"; do
        case $part in
            flags=*) flags=${part#flags=} ;;
            after=*) after=${part#after=} ;;
            results=*) results=${part#results=} ;;
            about=*) about=${part#about=} ;;
            run=*) run=${part#run=} ;;
            small=*) small=${part#small=} ;;
            *) lab_die "step $name: unknown part \"$part\"" ;;
        esac
    done
    if [ "$kind" != hold ] && { [ -z "$run" ] || [ -z "$small" ]; }; then
        lab_die "step $name needs run= and small="
    fi
    STEP_KIND[STEP_COUNT]=$kind
    STEP_NAME[STEP_COUNT]=$name
    STEP_FLAGS[STEP_COUNT]=$flags
    STEP_AFTER[STEP_COUNT]=$after
    STEP_RESULTS[STEP_COUNT]=$results
    STEP_ABOUT[STEP_COUNT]=$about
    STEP_RUN[STEP_COUNT]=$run
    STEP_SMALL[STEP_COUNT]=$small
    STEP_COUNT=$((STEP_COUNT + 1))
}

# lab_load <folder of lab/window> <window>
lab_load() {
    local file=$1/window-$2.sh
    [ -r "$file" ] || lab_die "there is no $file"
    # shellcheck source=/dev/null
    . "$file"
    STEP_COUNT=0
    window_steps
}

lab_has() {
    case ",${STEP_FLAGS[$1]}," in
        *",$2,"*) return 0 ;;
        *) return 1 ;;
    esac
}

# Prints the number of the step of that name, or fails.
lab_index() {
    local i=0
    while [ "$i" -lt "$STEP_COUNT" ]; do
        if [ "${STEP_NAME[i]}" = "$1" ]; then
            echo "$i"
            return
        fi
        i=$((i + 1))
    done
    return 1
}

# ---------------------------------------------------------------------------------------------
# The server's own files.

conf_get() {
    sed -n "s/^$1=//p" "$conf" | head -n 1
}

server_config() {
    commit=$(conf_get commit)
    with=$(conf_get with)
    lab_drive=$(conf_get lab_drive)
    mode=$(conf_get mode)
    restart=$(conf_get restart)
    until_step=$(conf_get until)
    mount=${LAB_MOUNT:-/lab}
    work=$mount/work
    windir=$work/window/$window
    ledger=$windir/ledger.jsonl
    case $commit in
        '' | *[!0-9a-f]*) lab_die "$conf names no commit: give start on the owner's computer again" ;;
    esac
    case $mode in
        real | rehearsal) ;;
        *) lab_die "$conf says neither real nor rehearsal" ;;
    esac
    case $restart in
        '' | *[!0-9]*) lab_die "$conf has no restart count" ;;
    esac
}

set_state() {
    printf '%s\n' "$*" >"$base/window-$window.state.new"
    mv "$base/window-$window.state.new" "$base/window-$window.state"
}

# The lines of the ledger that are whole JSON. A line that a power cut tore is not a line.
ledger_lines() {
    [ -f "$ledger" ] || return 0
    jq -R -c 'fromjson? // empty' "$ledger"
}

# ledger_append <one JSON object>
ledger_append() {
    mkdir -p "$(dirname "$ledger")"
    # After a torn line the new one starts on its own line.
    if [ -s "$ledger" ] && [ -n "$(tail -c 1 "$ledger")" ]; then
        echo >>"$ledger"
    fi
    printf '%s\n' "$1" >>"$ledger"
    lab_sync "$ledger"
}

has_finding() {
    local file
    for file in "$work/progress/findings/$commit"-*.json; do
        [ -e "$file" ] && return 0
    done
    return 1
}

has_no() {
    ledger_lines | jq -e -s --arg c "$commit" \
        'any(.[]; .type == "sign" and .commit == $c and .answer == "no")' >/dev/null
}

# A finding, or the owner's "no", ends the window: no gate step runs after it.
window_ended() { has_finding || has_no; }

# The command of a step in this mode.
command_of() {
    if [ "$mode" = rehearsal ]; then
        printf '%s' "${STEP_SMALL[$1]}"
    else
        printf '%s' "${STEP_RUN[$1]}"
    fi
}

# What the ledger keeps of a command: the text, and the body of a function of the window script
# that it starts with, so that a changed function is a changed command.
command_record() {
    local command word
    command=$(command_of "$1")
    printf '%s' "$command"
    word=${command%% *}
    if declare -F "$word" >/dev/null 2>&1; then
        printf '\n'
        declare -f "$word"
    fi
}

# Prints done, failed, pending or closed.
state_of() {
    local i=$1 machine=false gate=false state
    lab_has "$i" machine && machine=true
    lab_has "$i" gate && gate=true
    state=$(ledger_lines | jq -r -s \
        --arg name "${STEP_NAME[i]}" \
        --arg names "${STEP_NAME[i]} ${STEP_AFTER[i]}" \
        --arg kind "${STEP_KIND[i]}" \
        --arg command "$(command_record "$i")" \
        --arg c "$commit" \
        --argjson machine "$machine" \
        --argjson restart "$restart" '
        # The place in the ledger of the last line that passes f, or -1.
        def last_at(f): [to_entries[] | select(.value | f) | .key] | last // -1;
        ($names | split(" ") | map(select(length > 0))) as $all
        | last_at(.type == "again" and .commit == $c and (.step as $s | $all | index($s) != null)) as $again
        | last_at(.type == "step" and .step == $name and ($machine or .commit == $c)) as $ran
        | last_at(.type == "sign" and .step == $name and .commit == $c) as $sign
        | if $kind == "hold" then
            if $sign >= 0 and $sign > $again then
              (if .[$sign].answer == "yes" then "done" else "closed" end)
            else "pending" end
          elif $ran < 0 or $again > $ran then "pending"
          elif .[$ran].exit == 0 then
            (if .[$ran].command == $command then "done" else "changed" end)
          elif .[$ran].restart < $restart then "pending"
          else "failed" end')
    if [ "$state" = changed ]; then
        lab_die "step ${STEP_NAME[i]} is finished in $ledger with another command than it has now: a finished step is never run again, so put the old command back, or take a new machine"
    fi
    if [ "$state" != "done" ] && [ "$gate" = true ] && window_ended; then
        state=closed
    fi
    echo "$state"
}

# The files of one result pattern, with their hashes, as "<sha256> <name>".
hash_results() {
    local pattern real strip file words
    set -f
    # shellcheck disable=SC2206 # The patterns are separate words, expanded below.
    words=($1)
    set +f
    [ "${#words[@]}" -gt 0 ] || return 0
    for pattern in "${words[@]}"; do
        case $pattern in
            results/*)
                real=$repo/lab/$pattern
                strip=$repo/lab/
                ;;
            evidence/*)
                real=$windir/$pattern
                strip=$windir/
                ;;
            *) lab_die "a result is below results/ or evidence/, not $pattern" ;;
        esac
        compgen -G "$real" | while IFS= read -r file; do
            [ -f "$file" ] || continue
            printf '%s %s\n' "$(lab_sha256 "$file")" "${file#"$strip"}"
        done || true
    done
}

# ledger_step <step> <command record> <exit code> <start> <results>
ledger_step() {
    ledger_append "$(jq -n -c \
        --arg step "$1" --arg command "$2" --argjson exit "$3" --arg start "$4" --arg end "$(lab_now)" \
        --arg commit "$commit" --argjson restart "$restart" --arg boot "$(boot_id)" --arg results "$5" '
        {type: "step", step: $step, commit: $commit, command: $command, exit: $exit,
         start: $start, end: $end, restart: $restart, boot: $boot,
         results: ($results | split("\n") | map(select(length > 0) | {key: .[65:], value: .[0:64]}) | from_entries)}')"
}

# The tests point LAB_ROOT at a pretend machine.
boot_id() { cat "${LAB_ROOT:-}/proc/sys/kernel/random/boot_id" 2>/dev/null || true; }

# Whether a step that restarts the machine has run since the machine last started.
reboot_needed() {
    local i=0 now
    now=$(boot_id)
    [ -n "$now" ] || return 1
    while [ "$i" -lt "$STEP_COUNT" ]; do
        if lab_has "$i" reboot &&
            ledger_lines | jq -e -s --arg step "${STEP_NAME[i]}" --arg boot "$now" \
                '[.[] | select(.type == "step" and .step == $step)] | last | . != null and .exit == 0 and .boot == $boot' >/dev/null; then
            return 0
        fi
        i=$((i + 1))
    done
    return 1
}

quiet_check() {
    if [ "$mode" = rehearsal ]; then
        echo "rehearsal: quiet.sh is only shown, and does not stop the step"
        "$repo/lab/machine/quiet.sh" || true
    else
        "$repo/lab/machine/quiet.sh" --wait 600 --fio
    fi
}

# Runs step number $1 and writes its line, whatever its outcome.
run_step() {
    local i=$1 name=${STEP_NAME[$1]} command record log start code=0 before after new
    command=$(command_of "$i")
    record=$(command_record "$i")
    mkdir -p "$windir/logs" "$windir/evidence" "$windir/inbox"
    log=$windir/logs/$name.log
    printf '== %s: commit %s\n== %s\n' "$(lab_now)" "$commit" "$command" >>"$log"
    set_state "running $name"
    echo "server: running $name"
    start=$(lab_now)
    before=$(hash_results "${STEP_RESULTS[i]}")
    if lab_has "$i" measuring; then
        quiet_check >>"$log" 2>&1 || code=$?
    fi
    if [ "$code" = 0 ]; then
        (
            cd "$repo"
            # shellcheck disable=SC2030,SC2031 # They are for this subshell only.
            export LAB_WINDOW=$window LAB_COMMIT=$commit LAB_WITH=$with LAB_DRIVE=$lab_drive \
                LAB_MODE=$mode LAB_MOUNT=$mount LAB_WORK=$work LAB_EVIDENCE=$windir/evidence \
                LAB_INBOX=$windir/inbox LAB_LEDGER=$ledger LAB_BASE=$base \
                CARGO_TERM_COLOR=never PATH="$PATH:$HOME/.cargo/bin:$base/tools"
            exec bash -c 'set -euo pipefail; . lab/window/server.sh; . "lab/window/window-$LAB_WINDOW.sh"; eval "$1"' \
                lab-step "$command"
        ) >>"$log" 2>&1 </dev/null || code=$?
    fi
    after=$(hash_results "${STEP_RESULTS[i]}")
    # What the step made or changed.
    new=$(comm -13 <(printf '%s\n' "$before" | sort) <(printf '%s\n' "$after" | sort))
    printf '== %s: exit %s\n' "$(lab_now)" "$code" >>"$log"
    ledger_step "$name" "$record" "$code" "$start" "$new"
    echo "server: $name ended with exit $code"
}

# ---------------------------------------------------------------------------------------------
# run

lock_dir=""

take_lock() {
    lock_dir=$base/window-$window.lock
    if ! mkdir "$lock_dir" 2>/dev/null; then
        if lock_held; then
            return 1
        fi
        rm -rf "$lock_dir"
        mkdir "$lock_dir"
    fi
    echo "$$" >"$lock_dir/pid"
    boot_id >"$lock_dir/boot"
    trap 'rm -rf "$lock_dir"' EXIT
}

# Whether a run of this window is alive. A lock from before a restart of the machine is not.
lock_held() {
    local dir=$base/window-$window.lock pid boot
    [ -d "$dir" ] || return 1
    pid=$(cat "$dir/pid" 2>/dev/null || true)
    boot=$(cat "$dir/boot" 2>/dev/null || true)
    [ -n "$pid" ] && [ "$boot" = "$(boot_id)" ] && kill -0 "$pid" 2>/dev/null
}

# The step with the flag "first" makes /lab/work, where the ledger lies. Until it is there, its
# own lines go into a file beside the conf. Sets first_failed: a function that is tested with ||
# would run without set -e.
run_first() {
    local i=0 first="" name line real_ledger real_windir
    first_failed=0
    while [ "$i" -lt "$STEP_COUNT" ]; do
        if lab_has "$i" first; then
            first=$i
            break
        fi
        i=$((i + 1))
    done
    [ -n "$first" ] || return 0
    # Also run again when /lab/work is gone, as after a restart that did not mount the drive.
    if [ -d "$work" ] && [ -w "$work" ]; then
        return 0
    fi
    name=${STEP_NAME[first]}
    real_ledger=$ledger
    real_windir=$windir
    ledger=$base/window-$window.first.jsonl
    windir=$base/window-$window.first
    if ledger_lines | jq -e -s --arg step "$name" --argjson restart "$restart" \
        '[.[] | select(.step == $step)] | last | . != null and .exit != 0 and .restart >= $restart' >/dev/null; then
        first_failed=1
    else
        run_step "$first"
        line=$(ledger_lines | tail -n 1)
        [ "$(printf '%s' "$line" | jq -r .exit)" = 0 ] || first_failed=1
    fi
    ledger=$real_ledger
    windir=$real_windir
    if [ "$first_failed" = 1 ]; then
        set_state "failed $name"
        return 0
    fi
    [ -d "$work" ] || lab_die "step $name ended well and $work is still not there"
    mkdir -p "$windir/logs"
    cat "$base/window-$window.first/logs/$name.log" >>"$windir/logs/$name.log"
    if [ "$(state_of "$first")" != "done" ]; then
        ledger_append "$line"
    fi
}

server_run() {
    local i next state name kind
    if ! take_lock; then
        echo "server: window $window is already running"
        return 0
    fi
    server_config
    run_first
    [ "$first_failed" = 0 ] || return 1
    while :; do
        # Read again each time: start may have moved the point to stop at.
        server_config
        i=0
        next=""
        while [ "$i" -lt "$STEP_COUNT" ]; do
            state=$(state_of "$i")
            case $state in
                done | closed) ;;
                *)
                    next=$i
                    break
                    ;;
            esac
            if [ "${STEP_NAME[i]}" = "$until_step" ]; then
                set_state "stopped after $until_step"
                return 0
            fi
            i=$((i + 1))
        done
        if [ -z "$next" ]; then
            set_state finished
            return 0
        fi
        name=${STEP_NAME[next]}
        kind=${STEP_KIND[next]}
        if [ "$state" = failed ]; then
            set_state "failed $name"
            echo "server: $name failed: the window stops until the next start" >&2
            return 1
        fi
        case $kind in
            hold)
                set_state "hold $name"
                return 0
                ;;
            laptop)
                set_state "laptop $name"
                return 0
                ;;
        esac
        if reboot_needed; then
            set_state rebooting
            sync
            if ! sudo -n systemctl reboot; then
                set_state "failed $name"
                lab_die "sudo -n refused to restart the machine: give the lab user sudo without a password"
            fi
            return 0
        fi
        run_step "$next"
    done
}

# ---------------------------------------------------------------------------------------------
# The other commands.

server_state() {
    local i=0 state now="" file
    server_config
    [ ! -f "$base/window-$window.state" ] || now=$(cat "$base/window-$window.state")
    if lock_held; then
        echo "active yes"
    else
        echo "active no"
        # A run that was killed leaves "running": nothing is running it.
        case $now in
            "running "*) now="interrupted ${now#running }" ;;
        esac
    fi
    echo "state ${now:-idle}"
    echo "commit $commit"
    if has_finding; then echo "finding yes"; else echo "finding no"; fi
    if has_no; then echo "no yes"; else echo "no no"; fi
    while [ "$i" -lt "$STEP_COUNT" ]; do
        state=$(state_of "$i")
        echo "step ${STEP_NAME[i]} ${STEP_KIND[i]} $state"
        i=$((i + 1))
    done
    case $now in
        "failed "*)
            file=$windir/logs/${now#failed }.log
            [ -f "$file" ] || file=$base/window-$window.first/logs/${now#failed }.log
            [ ! -f "$file" ] || tail -n 25 "$file" | sed 's/^/log /'
            ;;
    esac
}

# Everything the owner's computer must hold before the server may go, with a list of hashes, in a
# new folder that the caller removes.
server_export() {
    local out file name
    server_config
    mkdir -p "$base/exports"
    out=$(mktemp -d "$base/exports/window-$window.XXXXXX")
    mkdir -p "$out/logs" "$out/evidence" "$out/findings" "$out/results"
    [ ! -d "$base/window-$window.first/logs" ] || cp -R "$base/window-$window.first/logs/." "$out/logs/"
    [ ! -f "$ledger" ] || cp "$ledger" "$out/ledger.jsonl"
    [ ! -d "$windir/logs" ] || cp -R "$windir/logs/." "$out/logs/"
    [ ! -d "$windir/evidence" ] || cp -R "$windir/evidence/." "$out/evidence/"
    for file in "$work"/progress/findings/*.json; do
        [ -f "$file" ] || continue
        cp "$file" "$out/findings/"
    done
    # The result files of this machine are the ones git does not know.
    git -C "$repo" ls-files --others --exclude-standard -- lab/results |
        while IFS= read -r name; do
            mkdir -p "$(dirname "$out/${name#lab/}")"
            cp "$repo/$name" "$out/${name#lab/}"
        done
    (cd "$out" && find . -type f ! -name MANIFEST | sed 's|^\./||' | LC_ALL=C sort) |
        while IFS= read -r name; do
            printf '%s %s\n' "$(lab_sha256 "$out/$name")" "$name"
        done >"$out/MANIFEST"
    echo "$out"
}

server_sign() {
    local hold=${1:-} login=${2:-} answer=${3:-} i state
    server_config
    i=$(lab_index "$hold") || lab_die "window $window has no step $hold"
    [ "${STEP_KIND[i]}" = hold ] || lab_die "$hold is not a hold, so nobody signs it"
    case $answer in
        yes | no) ;;
        *) lab_die "the answer to a hold is yes or no" ;;
    esac
    [ -n "$login" ] || lab_die "a signature needs a login"
    state=$(state_of "$i")
    [ "$state" = pending ] || lab_die "the hold $hold is $state, so it takes no signature"
    state=""
    [ ! -f "$base/window-$window.state" ] || state=$(cat "$base/window-$window.state")
    [ "$state" = "hold $hold" ] || lab_die "the hold $hold does not wait yet: the window is at \"$state\""
    ledger_append "$(jq -n -c --arg step "$hold" --arg commit "$commit" --arg login "$login" \
        --arg time "$(lab_now)" --arg answer "$answer" \
        '{type: "sign", step: $step, commit: $commit, login: $login, time: $time, answer: $answer}')"
}

server_again() {
    local run=${1:-} login=${2:-} reason=${3:-} i state stamp known=""
    server_config
    [ -n "$reason" ] || lab_die "again needs a reason: --reason \"<why the finished run does not count>\""
    [ -n "$login" ] || lab_die "again needs the owner's login"
    for ((i = 0; i < STEP_COUNT; i++)); do
        ! lab_has "$i" run || known="$known ${STEP_NAME[i]}"
    done
    i=$(lab_index "$run") || lab_die "window $window has no run $run: again repeats one of:$known"
    lab_has "$i" run || lab_die "$run is not a run: again repeats one of:$known"
    if window_ended; then
        lab_die "refused: there is a finding, or a hold was answered no. Nothing but a new commit clears it (contracts A8)"
    fi
    state=$(state_of "$i")
    [ "$state" = "done" ] || lab_die "$run is not finished (it is $state): start goes on with it"
    ledger_append "$(jq -n -c --arg step "$run" --arg commit "$commit" --arg login "$login" \
        --arg time "$(lab_now)" --arg reason "$reason" \
        '{type: "again", step: $step, commit: $commit, login: $login, time: $time, reason: $reason}')"
    # The saved parts go aside, so that the whole run is measured again and not one part of it.
    if [ -d "$work/progress/$run" ]; then
        stamp=$(date -u +%Y%m%dT%H%M%SZ)
        mv "$work/progress/$run" "$work/progress/$run.again-$stamp-$$"
    fi
}

server_laptop_done() {
    local name=${1:-} code=${2:-} i state results
    server_config
    i=$(lab_index "$name") || lab_die "window $window has no step $name"
    [ "${STEP_KIND[i]}" = laptop ] || lab_die "$name does not run on the owner's computer"
    case $code in
        '' | *[!0-9]*) lab_die "laptop-done needs the exit code of the step" ;;
    esac
    state=$(state_of "$i")
    [ "$state" = pending ] || lab_die "$name is $state, so nothing waits for it"
    results=$(hash_results "${STEP_RESULTS[i]}")
    ledger_step "$name" "$(command_record "$i")" "$code" "$(lab_now)" "$results"
}

# Each commit of a rehearsal starts with a ledger of its own. A window's ledger stays: what
# prepared its machine counts for every commit.
server_begin() {
    local old moved file
    server_config
    [ "$mode" = rehearsal ] || return 0
    [ -f "$ledger" ] || return 0
    old=$(ledger_lines | jq -r -s 'map(.commit) | last // ""')
    if [ -n "$old" ] && [ "$old" != "$commit" ]; then
        moved=$windir.$(printf '%s' "$old" | cut -c 1-12)-$(date -u +%Y%m%dT%H%M%SZ)
        mv "$windir" "$moved"
        git -C "$repo" ls-files --others --exclude-standard -- lab/results |
            while IFS= read -r file; do
                mkdir -p "$(dirname "$moved/old-results/${file#lab/results/}")"
                mv "$repo/$file" "$moved/old-results/${file#lab/results/}"
            done
    fi
}

server_main() {
    case ${1:-} in
        -h | --help)
            server_usage
            return 0
            ;;
        '' | *[!0-9]*)
            server_usage >&2
            return 2
            ;;
    esac
    window=$1
    local command=${2:-}
    [ "$#" -ge 2 ] || {
        server_usage >&2
        return 2
    }
    shift 2
    LAB_PROG=server
    # shellcheck disable=SC2031 # The export above is for a step's own shell.
    base=${LAB_BASE:-$HOME/lab-window}
    repo=$base/repo
    conf=$base/window-$window.conf
    [ -r "$conf" ] || lab_die "there is no $conf: give start on the owner's computer first"
    command -v jq >/dev/null 2>&1 || lab_die "jq is missing: sudo apt-get install jq"
    lab_load "$repo/lab/window" "$window"
    case $command in
        run) server_run ;;
        state) server_state ;;
        export) server_export ;;
        sign) server_sign "$@" ;;
        again) server_again "$@" ;;
        laptop-done) server_laptop_done "$@" ;;
        begin) server_begin ;;
        inbox)
            server_config
            echo "$windir/inbox"
            ;;
        *)
            server_usage >&2
            return 2
            ;;
    esac
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    server_main "$@"
fi
