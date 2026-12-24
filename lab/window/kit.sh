#!/usr/bin/env bash
# The owner's half of a rental window (contracts A12). A window script sources it and calls
# kit_main: lab/window/window-<n>.sh <command>. It runs on the owner's computer, so keep it
# within bash 3.2.
#
# A server gets the frozen commit as a git bundle and runs server.sh as the user unit lab-window.
# A rehearsal does the same in the Linux VM, through limactl. No key, token or --set value is
# ever sent.
#
# The text of each remote script is expanded on the server, not here.
# shellcheck disable=SC2016
set -euo pipefail

KIT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
KIT_REPO=$(cd "$KIT_DIR/../.." && pwd)
# shellcheck source=lab/window/server.sh
. "$KIT_DIR/server.sh"

kit_usage() {
    cat <<EOF
Usage: lab/window/window-${WINDOW:-<n>}.sh <command> [options]

  rehearse [--until <step>]
      Run every step in the Linux VM with its small command. Nothing is formatted and nothing
      counts. A full rehearsal of a commit is what lets start send that commit to a server.
  start --host <ssh name> --commit <commit> --lab-drive <device|none> --hours <n>
        [--with <older commit>] [--set NAME=VALUE]...
      Send the commit to the rented server and start the steps there. Give it again at any time:
      it goes on where the last one stopped, and tries a failed step once more.
  status
      Every step, what waits for you, and whether the server may be deleted.
  watch
      status every 5 minutes, copying results here, with a notification when something needs
      you. It also runs the steps that belong on this computer. It never stops a run.
  sign <hold>
      Answer a hold with yes or no. A no ends the window.
  again <run> --reason <text>
      Repeat one finished run, whole. The old result files stay.
  fetch
      Copy results and evidence here and compare every file.
  close
      After you deleted the server at the provider: record the hours.

status, watch, sign, again, fetch and close take --rehearsal. Without a window on a server they
mean the rehearsal anyway. LAB_VM names the VM (default dev).
EOF
}

kit_die() { lab_die "$@"; }

kit_need() {
    command -v "$1" >/dev/null 2>&1 || kit_die "$1 is missing on this computer: $2"
}

# ---------------------------------------------------------------------------------------------
# The target and the way to it.

# Runs the bash script on stdin on the server or in the VM.
kit_shell() {
    if [ "$TARGET" = vm ]; then
        limactl shell --workdir / "$HOST" bash -s
    else
        ssh -o BatchMode=yes "$HOST" bash -s
    fi
}

# kit_remote <script> [name=value...]
kit_remote() {
    local script=$1 pair
    shift
    {
        echo 'set -euo pipefail'
        for pair in "$@"; do
            printf '%s=%q\n' "${pair%%=*}" "${pair#*=}"
        done
        echo 'export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}'
        printf '%s\n' "$script"
    } | kit_shell
}

kit_rsync() {
    if [ "$TARGET" = vm ]; then
        rsync -a -c -e 'limactl shell --workdir /' "$@"
    else
        rsync -a -c -e 'ssh -o BatchMode=yes' "$@"
    fi
}

# kit_server <command and arguments>: server.sh of the window on the target.
kit_server() {
    local script='bash "$HOME/lab-window/repo/lab/window/server.sh"' word
    for word in "$WINDOW" "$@"; do
        script="$script $(printf '%q' "$word")"
    done
    kit_remote "$script"
}

# kit_use <real|rehearsal>: where that window's files lie here, and where it runs.
kit_use() {
    MODE=$1
    if [ "$MODE" = rehearsal ]; then
        STATE=$KIT_DIR/state/rehearsal/$WINDOW
        TARGET=vm
    else
        STATE=$KIT_DIR/state/$WINDOW
        TARGET=ssh
    fi
    HOST=""
    COMMIT=""
    [ ! -f "$STATE/host" ] || HOST=$(cat "$STATE/host")
    [ ! -f "$STATE/commit" ] || COMMIT=$(cat "$STATE/commit")
}

# For the commands that act on a window that there is: the one on a server, else the rehearsal.
kit_existing() {
    if [ "${1:-}" = rehearsal ] || [ ! -f "$KIT_DIR/state/$WINDOW/host" ]; then
        kit_use rehearsal
    else
        kit_use real
    fi
    [ -n "$HOST" ] || kit_die "there is no window yet: give rehearse, or start"
}

# ---------------------------------------------------------------------------------------------
# What is checked here before anything is sent.

kit_resolve() {
    git -C "$KIT_REPO" rev-parse -q --verify "$1^{commit}" ||
        kit_die "there is no commit $1 here: git fetch, or name another"
}

# The same rule as bench: new result files are not a change.
kit_clean_tree() {
    local changes
    changes=$(git -C "$KIT_REPO" status --porcelain=v1 --untracked-files=all | grep -v '^?? lab/results/' || true)
    if [ -n "$changes" ]; then
        printf '%s\n' "$changes" | head -n 10 >&2
        kit_die "the working tree is changed, so what runs would not be what you see: commit or stash it first"
    fi
}

kit_on_main() {
    local branch
    for branch in refs/heads/main refs/remotes/origin/main; do
        if git -C "$KIT_REPO" merge-base --is-ancestor "$1" "$branch" 2>/dev/null; then
            return 0
        fi
    done
    kit_die "commit $1 is not on main: merge it first, then freeze a commit of main"
}

# ---------------------------------------------------------------------------------------------
# Sending a commit and starting the unit.

# Root steps use sudo -n. Exit 77 says it is refused.
KIT_PREFLIGHT='
sudo -n true 2>/dev/null || exit 77
missing=""
for tool in git jq rsync; do
    command -v "$tool" >/dev/null 2>&1 || missing="$missing $tool"
done
if [ -n "$missing" ]; then
    sudo -n apt-get update -q >&2
    sudo -n apt-get install -y -q $missing >&2
fi
mkdir -p "$HOME/lab-window"
echo "base $HOME/lab-window"
if systemctl --user is-active --quiet lab-window.service; then
    echo "active $(sed -n "s/^commit=//p" "$HOME/lab-window/window-$window.conf")"
fi'

KIT_CHECKOUT='
cd "$base"
[ -d repo/.git ] || git init -q repo
git -C repo fetch -q --no-tags "$base/window-$window.bundle" "+refs/lab/*:refs/lab/*"
git -C repo checkout -q --detach "$commit"'

KIT_CONFIGURE='
base=$HOME/lab-window
conf=$base/window-$window.conf
restart=$(sed -n "s/^restart=//p" "$conf" 2>/dev/null || true)
restart=${restart:-0}
# A start given while the steps run changes nothing that runs, and tries nothing again.
[ -n "$active" ] || restart=$((restart + 1))
printf "commit=%s\nwith=%s\nlab_drive=%s\nmode=%s\nrestart=%s\nuntil=%s\n" \
    "$commit" "$with" "$lab_drive" "$mode" "$restart" "$until_step" >"$conf.new"
mv "$conf.new" "$conf"

sudo -n loginctl enable-linger "$(id -un)"
mkdir -p "$HOME/.config/systemd/user"
cat >"$HOME/.config/systemd/user/lab-window.service" <<UNIT
[Unit]
Description=Rental window $window: lab/window/server.sh

[Service]
Type=simple
ExecStart=/bin/bash %h/lab-window/repo/lab/window/server.sh $window run
Restart=no

[Install]
WantedBy=default.target
UNIT
systemctl --user daemon-reload
systemctl --user enable --quiet lab-window.service
if [ -z "$active" ]; then
    bash "$base/repo/lab/window/server.sh" "$window" begin
    rm -f "$base/window-$window.state"
    systemctl --user start --no-block lab-window.service
fi'

# Starts the unit after it ended at a hold or a step for this computer. It waits for that end
# first, as a start of a unit that still runs does nothing.
KIT_RESTART='
for i in $(seq 30); do
    systemctl --user is-active --quiet lab-window.service || break
    sleep 1
done
if ! systemctl --user is-active --quiet lab-window.service; then
    rm -f "$HOME/lab-window/window-$window.state"
    systemctl --user start --no-block lab-window.service
fi'

kit_restart() { kit_remote "$KIT_RESTART" "window=$WINDOW"; }

# kit_send <commit> <with> <lab drive> <until>: to HOST, in MODE.
kit_send() {
    local commit=$1 with=$2 lab_drive=$3 until_step=$4 out base active tmp code=0
    out=$(kit_remote "$KIT_PREFLIGHT" "window=$WINDOW") || code=$?
    if [ "$code" = 77 ]; then
        kit_die "sudo -n is refused on $HOST: the window's root steps need it. Give the lab user sudo without a password"
    fi
    [ "$code" = 0 ] || kit_die "cannot set up $HOST (exit $code): check that \"ssh $HOST true\" works without a password"
    base=$(printf '%s\n' "$out" | sed -n 's/^base //p')
    active=$(printf '%s\n' "$out" | sed -n 's/^active //p')
    if [ -n "$active" ] && [ "$active" != "$commit" ]; then
        kit_die "$HOST is running a step of commit $active: wait until it ends, status shows it"
    fi

    if [ -z "$active" ]; then
        tmp=$(mktemp -d "${TMPDIR:-/tmp}/lab-window.XXXXXX")
        git -C "$KIT_REPO" update-ref "refs/lab/window-$WINDOW" "$commit"
        [ -z "$with" ] || git -C "$KIT_REPO" update-ref "refs/lab/window-$WINDOW-with" "$with"
        # The refs are only there so that the bundle can name the commits.
        git -C "$KIT_REPO" bundle create "$tmp/window-$WINDOW.bundle" "refs/lab/window-$WINDOW" \
            ${with:+"refs/lab/window-$WINDOW-with"} >/dev/null 2>&1 || code=$?
        git -C "$KIT_REPO" update-ref -d "refs/lab/window-$WINDOW"
        git -C "$KIT_REPO" update-ref -d "refs/lab/window-$WINDOW-with"
        if [ "$code" = 0 ]; then
            kit_rsync "$tmp/window-$WINDOW.bundle" "$HOST:$base/" || code=$?
        fi
        rm -rf "$tmp"
        [ "$code" = 0 ] || kit_die "could not send the commit to $HOST (exit $code): read the lines above, then give start again"
        kit_remote "$KIT_CHECKOUT" "base=$base" "window=$WINDOW" "commit=$commit" ||
            kit_die "could not check out the commit on $HOST: read the lines above"
    fi

    kit_remote "$KIT_CONFIGURE" "window=$WINDOW" "active=$active" "commit=$commit" "with=$with" \
        "lab_drive=$lab_drive" "mode=$MODE" "until_step=$until_step" ||
        kit_die "could not start the unit lab-window on $HOST: read the lines above, then give start again"
}

# ---------------------------------------------------------------------------------------------
# Looking at a window.

# Sets Q_OUT, Q_ACTIVE, Q_STATE, Q_FINDING, Q_NO and Q_COMMIT, or fails when there is no answer.
kit_query() {
    Q_OUT=$(kit_remote '
if [ -f "$HOME/lab-window/repo/lab/window/server.sh" ]; then
    bash "$HOME/lab-window/repo/lab/window/server.sh" "$window" state
else
    echo "state none"
fi' "window=$WINDOW") || return 1
    Q_ACTIVE=$(printf '%s\n' "$Q_OUT" | sed -n 's/^active //p')
    Q_STATE=$(printf '%s\n' "$Q_OUT" | sed -n 's/^state //p')
    Q_FINDING=$(printf '%s\n' "$Q_OUT" | sed -n 's/^finding //p')
    Q_NO=$(printf '%s\n' "$Q_OUT" | sed -n 's/^no //p')
    Q_COMMIT=$(printf '%s\n' "$Q_OUT" | sed -n 's/^commit //p')
}

# The list of every file the server holds for the window, with its hash.
kit_server_manifest() {
    kit_remote '
dir=$(bash "$HOME/lab-window/repo/lab/window/server.sh" "$window" export)
cat "$dir/MANIFEST"
rm -rf -- "$dir"' "window=$WINDOW"
}

# kit_compare <manifest> : prints "missing <name>" or "differs <name>" for the copies in STATE.
kit_compare() {
    local sha name
    while read -r sha name; do
        [ -n "$name" ] || continue
        if [ ! -f "$STATE/$name" ]; then
            echo "missing $name"
        elif [ "$(lab_sha256 "$STATE/$name")" != "$sha" ]; then
            echo "differs $name"
        fi
    done <"$1"
}

# The result files whose copy here is not what the step that wrote them recorded.
kit_ledger_check() {
    local sha name
    [ -f "$STATE/ledger.jsonl" ] || return 0
    jq -R -c 'fromjson? // empty' "$STATE/ledger.jsonl" |
        jq -r -s '[.[] | select(.type == "step") | .results // {}] | add // {} | to_entries[] | "\(.value) \(.key)"' |
        while read -r sha name; do
            if [ ! -f "$STATE/$name" ]; then
                echo "missing $name"
            elif [ "$(lab_sha256 "$STATE/$name")" != "$sha" ]; then
                echo "differs $name"
            fi
        done
}

# A window on a server also keeps its result files in lab/results, where they are committed from.
# Nothing there is ever replaced.
kit_keep_results() {
    local sha name folder file stem n
    [ "$MODE" = real ] && [ -f "$STATE/MANIFEST" ] || return 0
    while read -r sha name; do
        case $name in
            results/*) ;;
            *) continue ;;
        esac
        [ -f "$STATE/$name" ] || continue
        kit_has_result "$sha" "$name" && continue
        folder=$KIT_REPO/lab/$(dirname "$name")
        file=$(basename "$name")
        mkdir -p "$folder"
        if [ -e "$folder/$file" ]; then
            # <date>-<n>.json: the next free number.
            stem=${file%-*}
            n=1
            while [ -e "$folder/$stem-$n.json" ]; do
                n=$((n + 1))
            done
            file=$stem-$n.json
        fi
        cp "$STATE/$name" "$folder/$file"
    done <"$STATE/MANIFEST"
}

# kit_has_result <sha> <results/run/file>: whether lab/results/run holds those bytes.
kit_has_result() {
    local file
    for file in "$KIT_REPO/lab/$(dirname "$2")"/*; do
        if [ -f "$file" ] && [ "$(lab_sha256 "$file")" = "$1" ]; then
            return 0
        fi
    done
    return 1
}

# Copies everything the server holds for the window into STATE.
kit_copy() {
    local dir
    mkdir -p "$STATE"
    dir=$(kit_server export) || return 1
    kit_rsync "$HOST:$dir/" "$STATE/" || return 1
    kit_remote 'rm -rf -- "$dir"' "dir=$dir" || return 1
    kit_keep_results
}

kit_hours() {
    local started
    [ -f "$STATE/started" ] || return 0
    started=$(cat "$STATE/started")
    awk -v s="$started" -v n="$(date +%s)" 'BEGIN { printf "%.1f", (n - s) / 3600 }'
}

# The files that differ or are missing, results and findings first, and no more than 12 of them.
kit_listing() {
    local all count
    all=$({
        grep -E ' (results|findings)/' <<<"$1" || true
        grep -vE ' (results|findings)/' <<<"$1" || true
    } | grep . || true)
    count=$(grep -c . <<<"$all" || true)
    head -n 12 <<<"$all" | sed 's/^/  /'
    [ "$count" -le 12 ] || echo "  and $((count - 12)) more"
}

# Prints the window as it is and sets SAFE to yes or no. Never changes anything on the server.
kit_report() {
    local reasons="" differs="" manifest unfinished="" line name kind state used about i
    SAFE=no
    echo "window $WINDOW on $HOST$([ "$MODE" = real ] || echo ' (rehearsal)'), commit ${COMMIT:0:12}"
    if ! kit_query; then
        echo "$HOST does not answer."
        differs=$(kit_ledger_check)
        [ ! -f "$STATE/MANIFEST" ] || differs=$(printf '%s\n%s\n' "$differs" "$(kit_compare "$STATE/MANIFEST")" | grep . | sort -u || true)
        [ -z "$differs" ] || kit_listing "$differs"
        [ ! -f "$STATE/safe_at" ] || echo "It was safe to delete at $(cat "$STATE/safe_at"); nothing says more has run since."
        echo "NOT SAFE TO DELETE: nothing can be compared with the server."
        return 0
    fi
    if [ "$Q_STATE" = none ]; then
        echo "NOT SAFE TO DELETE: the server holds no window."
        return 0
    fi
    [ "$Q_COMMIT" = "$COMMIT" ] || echo "The server runs commit ${Q_COMMIT:0:12}, not the one you started."

    while read -r line name kind state; do
        [ "$line" = step ] || continue
        printf '  %-8s %s\n' "$state" "$name"
        case $state in
            done | closed) ;;
            *) unfinished="$unfinished $name" ;;
        esac
    done <<<"$Q_OUT"

    case $Q_STATE in
        "hold "*)
            name=${Q_STATE#hold }
            about=""
            ! i=$(lab_index "$name") || about=${STEP_ABOUT[i]}
            echo "waiting for you: hold $name. Read $about."
            echo "Then: lab/window/window-$WINDOW.sh sign $name$([ "$MODE" = real ] || echo ' --rehearsal')"
            ;;
        "laptop "*) echo "waiting for this computer: watch (or start again) runs ${Q_STATE#laptop }" ;;
        "failed "*)
            echo "failed: ${Q_STATE#failed }. The end of its log:"
            printf '%s\n' "$Q_OUT" | sed -n 's/^log /    /p'
            echo "Put right what it says, then give start again: it tries the step once more."
            ;;
        *) echo "now: $Q_STATE" ;;
    esac
    [ "$Q_FINDING" != yes ] || echo "FINDING: a run found a wrong answer or a lost commit. No later gate step runs (contracts A8)."
    [ "$Q_NO" != yes ] || echo "A hold was answered no: the window has ended."
    used=$(kit_hours)
    [ -z "$used" ] || [ ! -f "$STATE/hours" ] || echo "hours: $used of $(cat "$STATE/hours") used"

    mkdir -p "$STATE"
    manifest=$STATE/.server-manifest
    if ! kit_server_manifest >"$manifest"; then
        echo "NOT SAFE TO DELETE: the server could not list its files."
        return 0
    fi
    differs=$(kit_compare "$manifest")
    differs=$(printf '%s\n%s\n' "$differs" "$(kit_ledger_check)" | grep . | sort -u || true)

    [ -z "$unfinished" ] || reasons="$reasons
  not finished:$unfinished"
    [ "$Q_ACTIVE" != yes ] || reasons="$reasons
  the server is still running"
    [ "$Q_STATE" = finished ] || [ -n "$unfinished" ] || reasons="$reasons
  the window is at \"$Q_STATE\""
    grep -q ' ledger.jsonl$' "$manifest" || reasons="$reasons
  the server has no ledger"
    if [ -n "$differs" ]; then
        # While steps run, the logs and the ledger grow, and new files are not yet copied.
        if [ -n "$unfinished" ]; then
            differs=$(printf '%s\n' "$differs" | grep -E '^differs (results|evidence|findings)/' || true)
        fi
        [ -z "$differs" ] || reasons="$reasons
$(kit_listing "$differs")"
    fi
    if [ "$MODE" = real ]; then
        while read -r line name; do
            case $name in
                results/*)
                    kit_has_result "$line" "$name" || reasons="$reasons
  not in lab/results: $name"
                    ;;
            esac
        done <"$manifest"
    fi
    rm -f "$manifest"

    if [ -z "$reasons" ]; then
        SAFE=yes
        [ -f "$STATE/safe_at" ] || lab_now >"$STATE/safe_at"
        echo "SAFE TO DELETE: every step is finished and every file is here, equal to the server's."
        [ "$MODE" = real ] || echo "(A rehearsal: there is no server to delete.)"
    else
        rm -f "$STATE/safe_at"
        echo "NOT SAFE TO DELETE:$reasons"
        [ -n "$unfinished" ] || echo "fetch copies the server's files again."
    fi
}

kit_notify() {
    echo "NOTICE: $1"
    if command -v osascript >/dev/null 2>&1; then
        osascript -e "display notification \"$1\" with title \"Window $WINDOW\"" >/dev/null 2>&1 || true
    elif command -v notify-send >/dev/null 2>&1; then
        notify-send "Window $WINDOW" "$1" || true
    fi
}

# kit_once <key> <message>: a notification the first time only.
kit_once() {
    local seen=$STATE/notified
    grep -qxF "$1" "$seen" 2>/dev/null && return 0
    echo "$1" >>"$seen"
    kit_notify "$2"
}

# ---------------------------------------------------------------------------------------------
# Steps that run on this computer.

# kit_laptop <step>: runs it on the frozen commit's files, sends what it made, and starts the
# server again.
kit_laptop() {
    local name=$1 work=$STATE/target tree log code=0 inbox line
    # Called with ||, set -e does not work in here: each step that matters is checked by hand.
    # cargo xtask check skips folders named target, so these copies of the code are not checked.
    tree=$work/tree
    log=$STATE/laptop-$name.log
    rm -rf "$tree" "$work/out"
    mkdir -p "$tree" "$work/out"
    git -C "$KIT_REPO" archive "$COMMIT" | tar -x -C "$tree" || kit_die "could not unpack commit $COMMIT into $tree"
    echo "running $name on this computer; its log is $log"
    (
        cd "$tree"
        # --set values are for these steps only.
        if [ -f "$STATE/set.env" ]; then
            while IFS= read -r line; do
                export "${line?}"
            done <"$STATE/set.env"
        fi
        # shellcheck disable=SC2030,SC2031 # They are for this subshell only.
        export LAB_WINDOW=$WINDOW LAB_COMMIT=$COMMIT LAB_MODE=$MODE LAB_OUT=$work/out \
            CARGO_TARGET_DIR=$work/build PATH="$PATH:$HOME/.cargo/bin"
        exec bash -c 'set -euo pipefail
            . lab/window/server.sh
            . "lab/window/window-$LAB_WINDOW.sh"
            window_steps
            i=$(lab_index "$1")
            if [ "$LAB_MODE" = rehearsal ]; then command=${STEP_SMALL[i]}; else command=${STEP_RUN[i]}; fi
            eval "$command"' lab-laptop "$name"
    ) >"$log" 2>&1 </dev/null || code=$?
    if [ "$code" = 0 ] && [ -n "$(ls -A "$work/out")" ]; then
        inbox=$(kit_server inbox) || kit_die "$HOST does not answer: give start again"
        kit_remote 'mkdir -p "$inbox"' "inbox=$inbox" || kit_die "$HOST does not answer: give start again"
        kit_rsync "$work/out/" "$HOST:$inbox/" || kit_die "could not send what $name made to $HOST: give start again"
    fi
    kit_server laptop-done "$name" "$code" || kit_die "the server did not take the outcome of $name: give start again"
    if [ "$code" != 0 ]; then
        tail -n 20 "$log"
        return 1
    fi
    kit_restart || kit_die "could not start the unit on $HOST again: give start again"
}

# ---------------------------------------------------------------------------------------------
# The commands.

kit_start() {
    local host="" commit_ref="" with_ref="" lab_drive="" hours="" commit with="" sets="" pair
    while [ "$#" -gt 0 ]; do
        case $1 in
            --host | --commit | --with | --lab-drive | --hours | --set)
                [ "$#" -ge 2 ] || kit_die "$1 needs a value"
                case $1 in
                    --host) host=$2 ;;
                    --commit) commit_ref=$2 ;;
                    --with) with_ref=$2 ;;
                    --lab-drive) lab_drive=$2 ;;
                    --hours) hours=$2 ;;
                    --set)
                        case $2 in
                            [A-Za-z_]*=*) ;;
                            *) kit_die "--set takes NAME=VALUE" ;;
                        esac
                        case ${2%%=*} in
                            *[!A-Za-z0-9_]*) kit_die "--set takes NAME=VALUE, with a-z, A-Z, 0-9 and _ in the name" ;;
                        esac
                        case $2 in
                            *$'\n'*) kit_die "a --set value holds no line break" ;;
                        esac
                        sets="$sets$2
"
                        ;;
                esac
                shift 2
                ;;
            *) kit_die "start does not take $1: --help shows what it does" ;;
        esac
    done
    [ -n "$host" ] || kit_die "start needs --host <ssh name>"
    [ -n "$commit_ref" ] || kit_die "start needs --commit <commit>"
    [ -n "$lab_drive" ] || kit_die "start needs --lab-drive <device>, or none for a window without check-machine"
    [ -n "$hours" ] || kit_die "start needs --hours <what you allow>"
    case $host in
        -* | *[!A-Za-z0-9._@-]*) kit_die "--host takes a name of ~/.ssh/config or user@address, not \"$host\"" ;;
    esac
    if ! printf '%s' "$hours" | grep -Eq '^[0-9]+(\.[0-9]+)?$' || ! awk -v h="$hours" 'BEGIN { exit !(h > 0) }'; then
        kit_die "--hours takes a number above 0"
    fi
    if [ "$lab_drive" = none ]; then
        ! lab_index check-machine >/dev/null ||
            kit_die "window $WINDOW checks its machine, so it needs --lab-drive <device>, as in /dev/nvme1n1"
    else
        case $lab_drive in
            /dev/*[!A-Za-z0-9/_-]* | /dev/) kit_die "--lab-drive takes a device such as /dev/nvme1n1" ;;
            /dev/*) ;;
            *) kit_die "--lab-drive takes a device such as /dev/nvme1n1, or none" ;;
        esac
    fi
    kit_need jq "install it, for example: brew install jq"

    commit=$(kit_resolve "$commit_ref")
    kit_on_main "$commit"
    kit_clean_tree
    [ "$(jq -r .commit "$KIT_DIR/state/rehearsal-$WINDOW.json" 2>/dev/null || true)" = "$commit" ] ||
        kit_die "commit $commit has no passed rehearsal: check it out, then give rehearse"
    if [ -n "$with_ref" ]; then
        with=$(kit_resolve "$with_ref")
        if [ "$with" = "$commit" ] || ! git -C "$KIT_REPO" merge-base --is-ancestor "$with" "$commit"; then
            kit_die "--with takes a commit older than --commit, on the same line"
        fi
        [ "$WINDOW_USES_WITH" = yes ] || echo "No step of window $WINDOW compares against --with: it is sent and not used."
    fi

    kit_use real
    # Another machine is another window: the old one's files move aside.
    if [ -f "$STATE/host" ] && { [ "$HOST" != "$host" ] || [ -f "$STATE/closed.json" ]; }; then
        mv "$STATE" "$STATE-before-$(date -u +%Y%m%dT%H%M%SZ)"
    fi
    HOST=$host
    COMMIT=$commit
    kit_send "$commit" "$with" "$lab_drive" ""

    mkdir -p "$STATE"
    printf '%s\n' "$host" >"$STATE/host"
    printf '%s\n' "$commit" >"$STATE/commit"
    printf '%s\n' "$hours" >"$STATE/hours"
    [ -f "$STATE/started" ] || date +%s >"$STATE/started"
    if [ -n "$sets" ]; then
        (
            umask 077
            printf '%s' "$sets" >"$STATE/set.env"
        )
    fi
    echo "Started on $host. Watch it with: lab/window/window-$WINDOW.sh watch"
    # A step for this computer that already waits runs now.
    if kit_query; then
        case $Q_STATE in
            "laptop "*) kit_laptop "${Q_STATE#laptop }" ;;
        esac
    fi
}

kit_status() {
    kit_existing "${1:-}"
    kit_need jq "install it, for example: brew install jq"
    kit_report
}

kit_watch() {
    local last="" used allowed
    kit_existing "${1:-}"
    kit_need jq "install it, for example: brew install jq"
    mkdir -p "$STATE"
    while :; do
        kit_copy 2>/dev/null || true
        kit_report
        if kit_query; then
            if [ "$Q_STATE" != "$last" ]; then
                last=$Q_STATE
                case $Q_STATE in
                    "hold "*) kit_notify "the hold ${Q_STATE#hold } waits for your signature" ;;
                    "failed "*) kit_notify "the step ${Q_STATE#failed } failed" ;;
                esac
            fi
            [ "$Q_FINDING" != yes ] || kit_once finding "a run has a finding"
            case $Q_STATE in
                "laptop "*) kit_laptop "${Q_STATE#laptop }" || kit_notify "the step ${Q_STATE#laptop } failed" ;;
            esac
        fi
        if [ "$SAFE" = yes ]; then
            kit_once safe "SAFE TO DELETE"
            return 0
        fi
        used=$(kit_hours)
        if [ -n "$used" ] && [ -f "$STATE/hours" ]; then
            allowed=$(cat "$STATE/hours")
            if awk -v u="$used" -v a="$allowed" 'BEGIN { exit !(u >= a) }'; then
                kit_once hours100 "all $allowed hours you allowed are used; the run goes on"
            elif awk -v u="$used" -v a="$allowed" 'BEGIN { exit !(u >= 0.8 * a) }'; then
                kit_once hours80 "80% of the $allowed hours you allowed are used"
            fi
        fi
        sleep "${LAB_WATCH_SECS:-300}"
    done
}

# Prints the owner's GitHub login: the one typed, else the one of git's noreply address.
kit_login() {
    local default login=""
    default=$(git -C "$KIT_REPO" config user.email 2>/dev/null |
        sed -n 's/^[0-9]*+\([A-Za-z0-9-]*\)@users\.noreply\.github\.com$/\1/p' || true)
    printf 'Your GitHub login%s: ' "${default:+ [$default]}" >&2
    IFS= read -r login || true
    login=${login:-$default}
    case $login in
        '' | *[!A-Za-z0-9-]*) kit_die "a GitHub login is needed, of a-z, A-Z, 0-9 and -" ;;
    esac
    echo "$login"
}

kit_sign() {
    local name=$1 i login answer=""
    kit_existing "${2:-}"
    i=$(lab_index "$name") || kit_die "window $WINDOW has no step $name"
    [ "${STEP_KIND[i]}" = hold ] || kit_die "$name is not a hold, so nobody signs it"
    kit_query || kit_die "$HOST does not answer"
    [ "$Q_STATE" = "hold $name" ] || kit_die "the hold $name does not wait: the window is at \"$Q_STATE\""
    echo "Hold $name. Before you answer, read ${STEP_ABOUT[i]}."
    echo "A no ends the window: nothing but a new commit goes on."
    login=$(kit_login)
    printf 'yes or no: ' >&2
    IFS= read -r answer || true
    case $answer in
        yes | no) ;;
        *) kit_die "answer yes or no: nothing was signed" ;;
    esac
    kit_server sign "$name" "$login" "$answer" || kit_die "the server did not take the signature"
    kit_restart
    echo "Signed $name: $answer."
}

kit_again() {
    local run="" reason="" which="" login
    while [ "$#" -gt 0 ]; do
        case $1 in
            --reason)
                [ "$#" -ge 2 ] || kit_die "--reason needs a text"
                reason=$2
                shift 2
                ;;
            --rehearsal)
                which=rehearsal
                shift
                ;;
            -*) kit_die "again does not take $1" ;;
            *)
                run=$1
                shift
                ;;
        esac
    done
    [ -n "$run" ] || kit_die "again needs a run: lab/window/window-$WINDOW.sh again <run> --reason \"<text>\""
    [ -n "$reason" ] || kit_die "again needs a reason: --reason \"<why the finished run does not count>\""
    case $reason in
        *$'\n'*) kit_die "the reason is one line" ;;
    esac
    kit_existing "$which"
    login=$(kit_login)
    kit_server again "$run" "$login" "$reason" || kit_die "nothing was repeated"
    kit_restart
    echo "$run runs again. Its old result files stay."
}

kit_fetch() {
    kit_existing "${1:-}"
    kit_need jq "install it, for example: brew install jq"
    kit_copy || kit_die "could not copy from $HOST: check that it answers, then give fetch again"
    echo "Copied into ${STATE#"$KIT_REPO"/}."
    kit_report
}

kit_close() {
    local deleted="" billed="" safe=""
    kit_existing "${1:-}"
    kit_need jq "install it, for example: brew install jq"
    if kit_query 2>/dev/null; then
        kit_copy || true
    fi
    kit_report
    [ ! -f "$STATE/safe_at" ] || safe=$(cat "$STATE/safe_at")
    [ "$SAFE" = yes ] || [ -n "$safe" ] || echo "Deleting the server now loses what is listed above."
    echo "Delete the server at the provider yourself. This script never does."
    printf 'Is it deleted? yes or no: ' >&2
    IFS= read -r deleted || true
    [ "$deleted" = yes ] || kit_die "delete it first, then give close again: nothing was recorded"
    printf 'Hours billed: ' >&2
    IFS= read -r billed || true
    printf '%s' "$billed" | grep -Eq '^[0-9]+(\.[0-9]+)?$' || kit_die "the hours billed are a number: nothing was recorded"
    jq -n --arg commit "$COMMIT" --arg closed "$(lab_now)" --arg billed "$billed" \
        --arg allowed "$(cat "$STATE/hours" 2>/dev/null || true)" --arg safe "$safe" \
        '{commit: $commit, closed_utc: $closed, hours_billed: ($billed | tonumber),
          hours_allowed: ($allowed | tonumber? // null), safe_to_delete_utc: (if $safe == "" then null else $safe end)}' \
        >"$STATE/closed.json"
    echo "Recorded in ${STATE#"$KIT_REPO"/}/closed.json."
}

kit_vm_status() {
    limactl list --format '{{.Status}}' "$HOST" 2>/dev/null || true
}

kit_rehearse() {
    local until_step="" commit last="" lost=0 stalled=0
    while [ "$#" -gt 0 ]; do
        case $1 in
            --until)
                [ "$#" -ge 2 ] || kit_die "--until needs a step"
                until_step=$2
                shift 2
                ;;
            *) kit_die "rehearse does not take $1" ;;
        esac
    done
    [ -z "$until_step" ] || lab_index "$until_step" >/dev/null || kit_die "window $WINDOW has no step $until_step"
    kit_need limactl "brew install lima, then make the VM of docs/development-plan/M01"
    kit_need jq "install it, for example: brew install jq"
    kit_clean_tree
    commit=$(kit_resolve HEAD)

    kit_use rehearsal
    HOST=${LAB_VM:-dev}
    COMMIT=$commit
    case $(kit_vm_status) in
        Running) ;;
        '') kit_die "there is no Lima VM $HOST: make it (M01-S1), or name yours with LAB_VM" ;;
        *) limactl start "$HOST" || kit_die "the VM $HOST did not start" ;;
    esac
    echo "Rehearsing window $WINDOW at ${commit:0:12} in the VM $HOST. It changes the VM: lab/machine/setup.sh runs in it."
    kit_send "$commit" "" none "$until_step"
    mkdir -p "$STATE"
    printf '%s\n' "$HOST" >"$STATE/host"
    printf '%s\n' "$commit" >"$STATE/commit"
    [ -f "$STATE/started" ] || date +%s >"$STATE/started"

    while :; do
        if ! kit_query 2>/dev/null; then
            [ "$(kit_vm_status)" = Running ] || kit_die "the VM stopped: give rehearse again to go on"
            lost=$((lost + 1))
            [ "$lost" -lt "${LAB_LOST_POLLS:-60}" ] || kit_die "the VM does not answer: give rehearse again to go on"
            sleep "${LAB_POLL_SECS:-10}"
            continue
        fi
        lost=0
        if [ "$Q_STATE" != "$last" ]; then
            echo "$(date +%H:%M:%S) $Q_STATE"
            last=$Q_STATE
        fi
        case $Q_STATE in
            finished | "stopped after "*) break ;;
            "laptop "*)
                kit_laptop "${Q_STATE#laptop }" || kit_die "the rehearsal failed at ${Q_STATE#laptop }: put it right, commit, rehearse again"
                stalled=0
                ;;
            "hold "*)
                kit_copy || true
                kit_report
                echo "The rehearsal waits at this hold. Sign it, then give rehearse again."
                exit 3
                ;;
            "failed "*)
                kit_copy || true
                printf '%s\n' "$Q_OUT" | sed -n 's/^log /    /p'
                kit_die "the rehearsal failed at ${Q_STATE#failed }: put it right, then give rehearse again"
                ;;
            *)
                # Running, or about to: not running for this long, the unit is gone.
                if [ "$Q_ACTIVE" = yes ]; then
                    stalled=0
                else
                    stalled=$((stalled + 1))
                    [ "$stalled" -lt "${LAB_STALL_POLLS:-30}" ] ||
                        kit_die "nothing runs in the VM and the window is at \"$Q_STATE\": give rehearse again to go on"
                fi
                ;;
        esac
        sleep "${LAB_POLL_SECS:-10}"
    done

    kit_copy || kit_die "could not copy the rehearsal's files from the VM: give rehearse again"
    kit_report
    if [ -n "$until_step" ]; then
        echo "Stopped after $until_step, so no passed rehearsal is recorded."
        return 0
    fi
    if [ "$SAFE" != yes ] || [ "$Q_FINDING" != no ] || [ "$Q_NO" != no ]; then
        kit_die "the rehearsal did not pass: see the lines above"
    fi
    jq -n --arg commit "$commit" --arg finished "$(lab_now)" --argjson window "$WINDOW" \
        '{window: $window, commit: $commit, finished_utc: $finished}' >"$KIT_DIR/state/rehearsal-$WINDOW.json"
    echo "The rehearsal of $commit passed. start may send that commit to a server."
}

kit_main() {
    WINDOW=$1
    shift
    LAB_PROG=window-$WINDOW
    STEP_COUNT=0
    window_steps
    local command=${1:-}
    [ "$#" -eq 0 ] || shift
    local which=""
    case $command in
        status | watch | fetch | close)
            if [ "${1:-}" = --rehearsal ]; then
                which=rehearsal
                shift
            fi
            [ "$#" -eq 0 ] || kit_die "$command takes nothing but --rehearsal"
            "kit_$command" "$which"
            ;;
        sign)
            [ "$#" -ge 1 ] || kit_die "sign needs the name of a hold"
            if [ "${2:-}" = --rehearsal ]; then
                which=rehearsal
            elif [ "$#" -gt 1 ]; then
                kit_die "sign takes a hold, and --rehearsal"
            fi
            kit_sign "$1" "$which"
            ;;
        again) kit_again "$@" ;;
        rehearse) kit_rehearse "$@" ;;
        start) kit_start "$@" ;;
        -h | --help | help) kit_usage ;;
        *)
            kit_usage >&2
            exit 2
            ;;
    esac
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    case ${1:-} in
        -h | --help) kit_usage ;;
        *)
            echo "kit.sh is what the window scripts share: run lab/window/window-<n>.sh --help" >&2
            exit 2
            ;;
    esac
fi
