#!/usr/bin/env bash
# Tests of the window scripts and of the long run. The server, the VM, its drives and the tools
# are pretend ones below fixtures/: nothing here reaches another computer, formats a drive or
# builds anything. Keep it within bash 3.2.
# shellcheck disable=SC2016,SC2317,SC2329 # Text for other shells, and functions called by name.
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: lab/window/tests/run.sh

Runs the tests of lab/window and lab/long-run with pretend machines, in a folder of its own that
it removes. It needs git and jq. A failed test is named with the end of what the script said.
EOF
}

case ${1:-} in
    '') ;;
    -h | --help)
        usage
        exit 0
        ;;
    *)
        usage >&2
        exit 2
        ;;
esac

tests=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
source_repo=$(cd "$tests/../../.." && pwd)
fixtures=$tests/fixtures
for tool in git jq; do
    command -v "$tool" >/dev/null 2>&1 || {
        echo "run.sh: $tool is missing: install it" >&2
        exit 1
    }
done

# A git hook or `git rebase -x` passes these, and the repositories made here must not be ours.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY GIT_PREFIX GIT_NAMESPACE
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.org
export GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.org
unset LAB_BASE LAB_MOUNT LAB_ROOT LAB_VM LAB_TOML LAB_EVIDENCE LAB_AWAKE FAKE_SLEEP_MAX TOKEN RUSTFLAGS
export LAB_POLL_SECS=0 LAB_WATCH_SECS=0 LAB_STALL_POLLS=2 LAB_LOST_POLLS=2

tmp=$(mktemp -d "${TMPDIR:-/tmp}/window-tests.XXXXXX")
# Without links, so that paths compare equal.
tmp=$(cd "$tmp" && pwd -P)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/tmp" "$tmp/userhome"
export TMPDIR=$tmp/tmp HOME=$tmp/userhome
export FAKE=$tmp/fake
mkdir -p "$FAKE/ctl"

total=0
failed=0
out=""
code=0

run() {
    code=0
    out=$("$@" 2>&1) || code=$?
}

# run_in <input> <command...>
run_in() {
    local input=$1
    shift
    code=0
    out=$(printf '%b' "$input" | "$@" 2>&1) || code=$?
}

# ok <what> <command...>
ok() {
    local what=$1
    shift
    total=$((total + 1))
    if ! "$@"; then
        failed=$((failed + 1))
        echo "FAIL: $what (exit $code)"
        printf '%s\n' "$out" | tail -n 20 | sed 's/^/    /'
    fi
}

exits() { [ "$code" = "$1" ]; }
says() { case $out in *"$1"*) return 0 ;; *) return 1 ;; esac }
not() { ! "$@"; }
safe() { says "SAFE TO DELETE: every step is finished"; }
unsafe() { says "NOT SAFE TO DELETE" && not safe; }
refused() { not exits 0 && says "$1"; }

# ---------------------------------------------------------------------------------------------
# The owner's repository, with the toy window 9 beside window 1.

owner=$tmp/owner
mkdir -p "$owner/lab/window" "$owner/lab/machine" "$owner/lab/results"
cp "$source_repo"/lab/window/*.sh "$fixtures/window-9.sh" "$owner/lab/window/"
cp "$fixtures/quiet.sh" "$owner/lab/machine/quiet.sh"
cp "$source_repo/lab/machine/this-machine.example.toml" "$owner/lab/machine/"
cp "$source_repo/lab/.gitignore" "$owner/lab/.gitignore"
: >"$owner/lab/results/.gitkeep"
: >"$owner/lab/notes"
git -C "$owner" init -q -b main
git -C "$owner" config user.email 1234+toy-owner@users.noreply.github.com
git -C "$owner" add -A
git -C "$owner" commit -qm first

w9=$owner/lab/window/window-9.sh
w1=$owner/lab/window/window-1.sh
state=$owner/lab/window/state
plain_path=$PATH
export PATH="$fixtures/remote:$PATH"

new_commit() {
    echo "$1" >>"$owner/lab/notes"
    git -C "$owner" add -A
    git -C "$owner" commit -qm "$1"
}
head_commit() { git -C "$owner" rev-parse HEAD; }
ran() { tr '\n' ' ' <"$FAKE/ran"; }
times_ran() { grep -cx "$1" "$FAKE/ran" || true; }
ledger_of() { cat "$FAKE/hosts/$1/lab/work/window/9/ledger.jsonl"; }
# done_times <host> <step>: how often the ledger holds that step ended well.
done_times() {
    ledger_of "$1" | jq -R -r --arg step "$2" \
        'fromjson? | select(.type == "step" and .step == $step and .exit == 0) | .step' | grep -c . || true
}
all_done_once() {
    local step
    for step in prepare two three four measure check mine uses-mine last; do
        [ "$(done_times "$1" "$step")" = 1 ] || return 1
    done
}
start_on() {
    local host=$1
    shift
    run "$w9" start --host "$host" --commit HEAD --lab-drive none --hours 10 "$@"
}
full_rehearsal() {
    run "$w9" rehearse
    run_in '\nyes\n' "$w9" sign look --rehearsal
    run "$w9" rehearse
}

# ---------------------------------------------------------------------------------------------
# --help of every script.

for script in kit.sh server.sh prepare.sh check-machine.sh datasets.sh window-1.sh tests/run.sh ../long-run/run.sh; do
    case $script in
        tests/*) path=$tests/run.sh ;;
        ../long-run/*) path=$source_repo/lab/long-run/run.sh ;;
        *) path=$owner/lab/window/$script ;;
    esac
    run bash "$path" --help
    ok "$script --help" exits 0
    ok "$script --help says how to use it" says "Usage:"
done

# ---------------------------------------------------------------------------------------------
# A rehearsal.

: >"$FAKE/ran"
: >"$FAKE/quiet.log"
run "$w9" rehearse
ok "a rehearsal waits at the hold" exits 3
ok "it says how to sign" says "window-9.sh sign look --rehearsal"
ok "a rehearsal only shows quiet.sh" [ "$(cat "$FAKE/quiet.log")" = "quiet " ]
ok "no passed rehearsal is recorded at a hold" [ ! -f "$state/rehearsal-9.json" ]
run_in '\nmaybe\n' "$w9" sign look
ok "a hold takes yes or no only" refused "answer yes or no"
run_in '\nyes\n' "$w9" sign two
ok "only a hold is signed" refused "not a hold"
run_in '\nyes\n' "$w9" sign look
ok "a hold is signed" exits 0
ok "the signature has the login and the time" [ "$(ledger_of vm | jq -r 'select(.type == "sign") | "\(.login) \(.answer) \(.time | length)"')" = "toy-owner yes 20" ]
run "$w9" rehearse
ok "the rehearsal then finishes" exits 0
ok "and passes" says "passed"
ok "it records the commit" [ "$(jq -r .commit "$state/rehearsal-9.json")" = "$(head_commit)" ]
ok "every step ran once, in order" [ "$(ran)" = "prepare two three four measure check last " ]
ok "a rehearsal's results stay out of lab/results" [ ! -e "$owner/lab/results/toy" ]
ok "the laptop step ran here" [ "$(cat "$FAKE/laptop-token")" = token=none ]
ok "one reboot, after the step that asks for it" [ "$(grep -c . "$FAKE/hosts/vm/home/reboots")" = 1 ]
ok "the unit has linger" grep -q '^loginctl enable-linger' "$FAKE/calls"

new_commit killed
: >"$FAKE/ran"
: >"$FAKE/ctl/kill-two"
: >"$FAKE/ctl/kill-measure"
run "$w9" rehearse
ok "a killed rehearsal says to give rehearse again" refused "give rehearse again"
run "$w9" rehearse
ok "killed a second time" refused "give rehearse again"
run "$w9" rehearse
ok "it goes on to the hold" exits 3
run_in '\nyes\n' "$w9" sign look
run "$w9" rehearse
ok "a rehearsal killed twice finishes" exits 0
ok "with every step done once" all_done_once vm
ok "a new commit's rehearsal starts its own ledger" [ "$(ledger_of vm | jq -r .commit | sort -u)" = "$(head_commit)" ]

new_commit stopped-vm
echo Stopped >"$FAKE/vm-status"
run "$w9" rehearse --until three
ok "a stopped VM is started" [ "$(cat "$FAKE/vm-status")" = Running ]
ok "--until stops after the step" says "stopped after three"
ok "and records no passed rehearsal" [ "$(jq -r .commit "$state/rehearsal-9.json")" != "$(head_commit)" ]
run "$w9" rehearse --until nothing
ok "--until names a step" refused "no step nothing"

# ---------------------------------------------------------------------------------------------
# What start refuses.

full_rehearsal
ok "rehearsed for the start tests" exits 0

run "$w9" start --commit HEAD --lab-drive none --hours 1
ok "start needs --host" refused "needs --host"
run "$w9" start --host server --lab-drive none --hours 1
ok "start needs --commit" refused "needs --commit"
run "$w9" start --host server --commit HEAD --hours 1
ok "start needs --lab-drive" refused "needs --lab-drive"
run "$w9" start --host server --commit HEAD --lab-drive none
ok "start needs --hours" refused "needs --hours"
run "$w9" start --host -oProxyCommand=x --commit HEAD --lab-drive none --hours 1
ok "a host is not an option of ssh" refused "--host takes"
run "$w9" start --host server --commit HEAD --lab-drive none --hours many
ok "--hours is a number" refused "number above 0"
run "$w9" start --host server --commit HEAD --lab-drive sda --hours 1
ok "--lab-drive is a device" refused "takes a device"
start_on server --set 1X=2
ok "--set takes NAME=VALUE" refused "NAME=VALUE"
run "$w1" start --host server --commit HEAD --lab-drive none --hours 1
ok "window 1 checks its machine, so it needs a drive" refused "needs --lab-drive"
run "$w9" start --host server --commit 0123456789 --lab-drive none --hours 1
ok "the commit must exist" refused "no commit"
git -C "$owner" checkout -q -b side
new_commit side
side=$(head_commit)
git -C "$owner" checkout -q main
run "$w9" start --host server --commit "$side" --lab-drive none --hours 1
ok "a commit that is not on main is refused" refused "not on main"
echo changed >>"$owner/lab/notes"
start_on server
ok "a changed working tree is refused" refused "working tree is changed"
git -C "$owner" checkout -q -- lab/notes
start_on server --with HEAD
ok "--with is an older commit" refused "older than --commit"
new_commit unrehearsed
start_on server
ok "a commit without a passed rehearsal is refused" refused "no passed rehearsal"
full_rehearsal
: >"$FAKE/no-sudo"
start_on server
ok "start stops where sudo -n is refused" refused "sudo -n is refused"
rm "$FAKE/no-sudo"
: >"$FAKE/down"
start_on server
ok "a server that does not answer is named" refused "cannot set up server"
rm "$FAKE/down"
mkdir -p "$FAKE/hosts/server/home/lab-window"
echo "commit=$side" >"$FAKE/hosts/server/home/lab-window/window-9.conf"
: >"$FAKE/hosts/server/home/unit-active"
start_on server
ok "a step of another commit still running is refused" refused "running a step of commit"
rm -rf "$FAKE/hosts/server"
ok "a refused start records nothing" [ ! -e "$state/9/host" ]

# ---------------------------------------------------------------------------------------------
# A window on a server.

: >"$FAKE/ran"
: >"$FAKE/quiet.log"
rm -f "$FAKE/laptop-token"
start_on server --set TOKEN=secret123
ok "start runs up to the hold" exits 0
ok "a measuring step waits for a quiet machine" [ "$(cat "$FAKE/quiet.log")" = "quiet --wait 600 --fio" ]
ok "only its owner reads the --set values" [ -n "$(find "$state/9/set.env" -perm 600)" ]
ok "a --set value never reaches the server" not grep -rq secret123 "$FAKE/hosts/server"
ran_before=$(ran)
run "$w9" status
ok "status shows the waiting hold" says "waiting for you: hold look"
ok "and what to read" says "the toy result"
ok "an unfinished window is not safe to delete" unsafe
ok "status shows the hours" says "of 10 used"
start_on server
ok "start given again leaves a hold waiting" [ "$(ran)" = "$ran_before" ]
run_in '\nyes\n' "$w9" sign look
ok "the hold is signed" exits 0
run "$w9" status
ok "the step for this computer waits" says "waiting for this computer"
start_on server
ok "start runs the waiting laptop step" exits 0
ok "with the --set values" [ "$(cat "$FAKE/laptop-token")" = token=secret123 ]
ok "every step is done" all_done_once server
run "$w9" status
ok "not safe before anything is copied" unsafe
ok "it names what is not copied" says "missing results/toy/day-1.json"
run "$w9" fetch
ok "safe to delete when every copy is equal" safe
ok "the results are also in lab/results" [ -f "$owner/lab/results/toy/day-1.json" ]
start_on server
ok "new result files are not a changed tree" exits 0

copy=$state/9/results/toy/day-1.json
printf X | dd of="$copy" bs=1 seek=3 conv=notrunc 2>/dev/null
run "$w9" status
ok "one changed result byte is not safe" unsafe
ok "and the file is named" says "differs results/toy/day-1.json"
run "$w9" fetch
ok "fetch copies it again" safe
on_server=$FAKE/hosts/server/home/lab-window/repo/lab/results/toy/day-1.json
cp "$on_server" "$tmp/kept"
printf X | dd of="$on_server" bs=1 seek=3 conv=notrunc 2>/dev/null
run "$w9" status
ok "a result changed on the server is not safe either" unsafe
cp "$tmp/kept" "$on_server"
rm "$owner/lab/results/toy/day-1.json"
run "$w9" status
ok "a result missing in lab/results is not safe" says "not in lab/results: results/toy/day-1.json"
run "$w9" fetch
ok "fetch puts it back" safe
: >"$FAKE/down"
run "$w9" status
ok "a server that does not answer is not called safe" unsafe
ok "status remembers when it was" says "It was safe to delete at"
rm "$FAKE/down"

run "$w9" again measure
ok "again without a reason is refused" refused "needs a reason"
run_in '\n' "$w9" again nothing --reason why
ok "again takes a run of the window" refused "no run nothing"
run_in '\n' "$w9" again two --reason why
ok "a step that is no run is not repeated" refused "two is not a run"
run_in '\n' "$w9" again measure --reason "the machine was not quiet"
ok "again repeats the run" exits 0
ok "the whole run, once more" [ "$(times_ran measure)" = 2 ]
ok "and what lies on it" [ "$(times_ran check)" = 2 ]
ok "but nothing else" [ "$(times_ran four)" = 1 ]
ok "the old result file stays" [ -f "$on_server" ]
ok "beside the new one" [ -f "${on_server%-1.json}-2.json" ]
ok "the saved parts went aside" [ -n "$(find "$FAKE/hosts/server/lab/work/progress" -name 'measure.again-*')" ]
ok "the reason is in the ledger" [ "$(ledger_of server | jq -r 'select(.type == "again") | .reason')" = "the machine was not quiet" ]
run "$w9" status
ok "the hold waits again" says "waiting for you: hold look"
ok "and the window is not safe" unsafe
run_in '\nyes\n' "$w9" sign look
run "$w9" fetch
ok "safe again after the repeat" safe
ok "both result files are kept here" [ -f "$owner/lab/results/toy/day-2.json" ]

run_in 'no\n' "$w9" close
ok "close records nothing before the server is deleted" refused "delete it first"
ok "no record" [ ! -f "$state/9/closed.json" ]
run_in 'yes\n7.5\n' "$w9" close
ok "close records the hours" [ "$(jq -r '"\(.hours_billed) \(.hours_allowed)"' "$state/9/closed.json")" = "7.5 10" ]

# ---------------------------------------------------------------------------------------------
# A failed step, a power cut, a finding and a no.

: >"$FAKE/ran"
: >"$FAKE/ctl/fail-two"
start_on broken
run "$w9" status
ok "a failed step stops the window" says "failed: two"
ok "and says why" says "toy failure of two"
ok "a new host leaves the old window's files aside" [ -n "$(find "$state" -maxdepth 1 -name '9-before-*')" ]
ok "nothing is tried again by itself" [ "$(times_ran two)" = 1 ]
run_in '\n' "$w9" again measure --reason why
ok "an unfinished run is not repeated" refused "not finished"
start_on broken
ok "start tries the failed step once more" [ "$(times_ran two)" = 2 ]
rm "$FAKE/ctl/fail-two"
start_on broken
run "$w9" status
ok "and goes on when it passes" says "waiting for you: hold look"

: >"$FAKE/ran"
: >"$FAKE/ctl/kill-four"
start_on cut
ok "stopped after step 3" [ "$(done_times cut three)" = 1 ]
ok "with step 4 not done" [ "$(done_times cut four)" = 0 ]
run "$w9" status
ok "status says the step was interrupted" says "interrupted four"
printf '{"type":"st' >>"$FAKE/hosts/cut/lab/work/window/9/ledger.jsonl"
start_on cut
ok "goes on with step 4" [ "$(ran)" = "prepare two three four four measure check " ]
ok "a torn ledger line does not swallow the next" [ "$(done_times cut four)" = 1 ]

cut=$FAKE/hosts/cut
on_cut() {
    HOME=$cut/home LAB_MOUNT=$cut/lab LAB_ROOT=$cut/root bash "$cut/home/lab-window/repo/lab/window/server.sh" 9 "$@"
}
sed -i.bak "s/f9_step two/f9_step three/g" "$cut/home/lab-window/repo/lab/window/window-9.sh"
run on_cut state
ok "a finished step with another command is an error" refused "with another command"
git -C "$cut/home/lab-window/repo" checkout -q -- lab/window/window-9.sh
sed -i.bak 's/done at \$LAB_COMMIT/done on \$LAB_COMMIT/' "$cut/home/lab-window/repo/lab/window/window-9.sh"
run on_cut state
ok "also when only a function it calls changed" refused "with another command"
git -C "$cut/home/lab-window/repo" checkout -q -- lab/window/window-9.sh

: >"$FAKE/ran"
start_on refused-host
run_in '\nno\n' "$w9" sign look
ok "a hold is answered no" exits 0
start_on refused-host
ok "no gate step runs after a no" [ "$(times_ran last)" = 0 ]
run_in '\n' "$w9" again measure --reason why
ok "again is refused after a no" refused "answered no"
run "$w9" fetch
ok "status says the window ended" says "answered no"
ok "an ended window with every file copied is safe" safe

: >"$FAKE/ran"
: >"$FAKE/ctl/finding"
start_on found
rm "$FAKE/ctl/finding"
ok "no gate step runs after a finding" [ "$(times_ran check)$(times_ran last)" = 00 ]
run "$w9" status
ok "status names the finding" says "FINDING"
ok "a finding with its evidence still on the server is not safe" unsafe
run_in '\n' "$w9" again measure --reason why
ok "again is refused after a finding" refused "there is a finding"
run "$w9" fetch
ok "safe once the evidence is here" safe
rm "$state"/9/findings/*.json
run "$w9" status
ok "a finding's evidence missing here is not safe" unsafe
ok "and it is named" says "missing findings/"

# ---------------------------------------------------------------------------------------------
# watch.

notices() { printf '%s\n' "$out" | grep -c "^NOTICE: $1" || true; }
: >"$FAKE/ran"
start_on watched
echo $(($(date +%s) - 30600)) >"$state/9/started"
rm -f "$FAKE/sleeps"
FAKE_SLEEP_MAX=3 run "$w9" watch
ok "watch tells once that a hold waits" [ "$(notices "the hold look waits")" = 1 ]
ok "and once that 80% of the hours are used" [ "$(notices "80% of the 10 hours")" = 1 ]
echo $(($(date +%s) - 39600)) >"$state/9/started"
rm -f "$FAKE/sleeps"
FAKE_SLEEP_MAX=3 run "$w9" watch
ok "and when all the hours are used" [ "$(notices "all 10 hours")" = 1 ]
ok "watch never stops a run for the hours" [ "$(done_times watched check)" = 1 ]
ok "a notification is shown" grep -q '^osascript\|^notify-send' "$FAKE/calls"
run_in '\nyes\n' "$w9" sign look
FAKE_SLEEP_MAX=5 run "$w9" watch
ok "watch runs the laptop step and ends when it is safe" exits 0
ok "it says so" [ "$(notices "SAFE TO DELETE")" = 1 ]
ok "with every step done" all_done_once watched

: >"$FAKE/ctl/fail-two"
: >"$FAKE/ctl/finding"
start_on watch-failed
rm -f "$FAKE/sleeps"
FAKE_SLEEP_MAX=2 run "$w9" watch
ok "watch tells that a step failed" [ "$(notices "the step two failed")" = 1 ]
rm "$FAKE/ctl/fail-two"
start_on watch-failed
rm -f "$FAKE/sleeps" "$FAKE/ctl/finding"
FAKE_SLEEP_MAX=2 run "$w9" watch
ok "watch tells that there is a finding" [ "$(notices "a run has a finding")" = 1 ]

# ---------------------------------------------------------------------------------------------
# The steps of window 1.

steps=$(cd "$owner" && bash -c 'set -euo pipefail; . lab/window/server.sh; . lab/window/window-1.sh; window_steps
    printf "%s " "${STEP_NAME[@]}"')
ok "window 1 has its steps in order" [ "$steps" = "prepare setup check-machine datasets build facts refusal fingerprints-owner fingerprints baseline by-hand gate1-questions rivals gate1 taxi-parquet judge " ]
repeatable=$(cd "$owner" && bash -c 'set -euo pipefail; . lab/window/server.sh; . lab/window/window-1.sh; window_steps
    for ((i = 0; i < STEP_COUNT; i++)); do ! lab_has "$i" run || printf "%s " "${STEP_NAME[i]}"; done')
ok "again takes the three runs" [ "$repeatable" = "baseline gate1-questions gate1 " ]

box=$tmp/w1
mkdir -p "$box/lab/window" "$box/lab/datasets" "$box/lab/machine" "$box/evidence" "$box/work" \
    "$box/inbox" "$box/out" "$box/base" "$box/root/proc"
cp "$owner/lab/window/server.sh" "$owner/lab/window/window-1.sh" "$box/lab/window/"
cp "$source_repo/lab/datasets/nyc-yellow-taxi.toml" "$box/lab/datasets/"
cp "$source_repo/rust-toolchain.toml" "$box/"
printf 'datasets_dir = "%s/datasets"\n' "$box" >"$box/lab/machine/this-machine.toml"
printf '#!/usr/bin/env bash\necho {} >lab/machine/facts.json\n' >"$box/lab/machine/facts.sh"
printf '#!/usr/bin/env bash\necho setup.sh >>"$FAKE/calls"\n' >"$box/lab/machine/setup.sh"
chmod +x "$box/lab/machine/"*.sh
commit=aaaa

# w1_step <mode> <command>: a step command of window 1, as server.sh would run it.
w1_step() {
    (
        cd "$box"
        LAB_EVIDENCE=$box/evidence LAB_WORK=$box/work LAB_LEDGER=$box/ledger.jsonl LAB_COMMIT=$commit \
            LAB_MODE=$1 LAB_INBOX=$box/inbox LAB_OUT=$box/out LAB_BASE=$box/base LAB_ROOT=$box/root \
            PATH="$fixtures/tools:$fixtures/remote:$plain_path" \
            bash -c 'set -euo pipefail; . lab/window/server.sh; . lab/window/window-1.sh; eval "$1"' w1 "$2"
    )
}

echo "baseline   the seeded rows" >"$FAKE/runs"
run w1_step real w1_refusal
ok "the refusal step needs the run gate1" refused "no run gate1"
printf 'baseline   x\ngate1      y\ngate1-questions z\n' >"$FAKE/runs"
echo "flags : fpu avx2" >"$box/root/proc/cpuinfo"
echo 'bench: set RUSTFLAGS="-C target-cpu=native"' >"$FAKE/gate1-says"
echo 1 >"$FAKE/gate1-code"
: >"$FAKE/cargo.log"
run w1_step real w1_refusal
ok "gate1 that refuses passes the step" exits 0
ok "it was built without RUSTFLAGS" grep -q -- '-- run gate1 --scale 10 \[RUSTFLAGS=\]$' "$FAKE/cargo.log"
ok "what it said is evidence" grep -q target-cpu "$box/evidence/gate1-refusal.txt"
echo 0 >"$FAKE/gate1-code"
run w1_step real w1_refusal
ok "gate1 that runs without them fails the step" refused "ran instead of refusing"
echo 1 >"$FAKE/gate1-code"
echo "bench: something else" >"$FAKE/gate1-says"
run w1_step real w1_refusal
ok "another failure is not the refusal" refused "another reason"
run w1_step real 'w1_bench list'
ok "a build may use every instruction" grep -q '\[RUSTFLAGS=-C target-cpu=native\]$' "$FAKE/cargo.log"
gather=$box/root/sys/devices/system/cpu/vulnerabilities
mkdir -p "$gather"
echo "Mitigation: Microcode" >"$gather/gather_data_sampling"
run w1_step real 'w1_bench list; echo "$NATIVE"'
ok "but not gather where the microcode makes it slow" \
    grep -q '\[RUSTFLAGS=-C target-cpu=native -C target-feature=+prefer-no-gather\]$' "$FAKE/cargo.log"
ok "nor do the steps" says '"-C target-cpu=native -C target-feature=+prefer-no-gather"'
rm "$gather/gather_data_sampling"
echo "flags : fpu" >"$box/root/proc/cpuinfo"
run w1_step rehearsal w1_refusal
ok "without AVX2 a rehearsal has nothing to refuse" exits 0
run w1_step real w1_refusal
ok "a lab machine has AVX2" refused "no AVX2"

mkdir -p "$box/lab/results/baseline" "$box/work/baseline/"{sqlite-run1,sqlite-run2,duckdb-run1,parquet-run1,rocksdb-run1}
echo '{"dataset": {"rows": 7}}' >"$box/lab/results/baseline/day-1.json"
echo '{"dataset": {"rows": 10}}' >"$box/lab/results/baseline/day-2.json"
ledger_line() {
    jq -n -c --arg step "$1" --arg commit "$commit" --arg file "$2" \
        '{type: "step", step: $step, commit: $commit, exit: 0, results: {($file): "x"}}'
}
{
    ledger_line baseline results/baseline/day-1.json
    ledger_line baseline results/baseline/day-2.json
} >"$box/ledger.jsonl"
echo 10 >"$FAKE/count-sqlite"
echo 10 >"$FAKE/count-duckdb"
echo 10 >"$FAKE/count-parquet"
run w1_step real w1_by_hand
ok "by-hand agrees with the last baseline" exits 0
ok "it holds each count with its command" [ "$(grep -c '^\$ sqlite3\|^\$ duckdb' "$box/evidence/by-hand.md")" = 4 ]
ok "a command can be pasted into a shell" grep -qF 'data.sqlite "SELECT count(*) FROM t;"' "$box/evidence/by-hand.md"
ok "with the quotes inside a query kept" grep -qF -- "-c \"SELECT count(*) FROM read_parquet('" "$box/evidence/by-hand.md"
ok "and the bytes of each work folder" grep -q 'rocksdb-run1' "$box/evidence/by-hand.md"
echo 9 >"$FAKE/count-parquet"
run w1_step real w1_by_hand
ok "a count that differs fails the step" refused "holds 9 rows"
echo 10 >"$FAKE/count-parquet"
run w1_step real w1_by_hand

: >"$FAKE/copy.log"
run w1_step real w1_taxi
ok "the taxi data becomes one Parquet file" exits 0
ok "with zstd level 3" grep -q "COMPRESSION zstd, COMPRESSION_LEVEL 3" "$FAKE/copy.log"
ok "from the three files of the manifest" [ "$(grep -o 'yellow_tripdata_2025-0.\.parquet' "$FAKE/copy.log" | grep -c .)" = 3 ]
ok "its size is in by-hand.md" grep -q '^1234 bytes, zstd level 3' "$box/evidence/by-hand.md"
run w1_step real w1_taxi
ok "run again it replaces its own lines" [ "$(grep -c '^## The taxi data' "$box/evidence/by-hand.md")" = 1 ]
ok "and keeps the counts" grep -q '^# By hand' "$box/evidence/by-hand.md"

{
    ledger_line gate1 results/gate1/old.json
    ledger_line gate1 results/gate1/new.json
} >>"$box/ledger.jsonl"
printf 'gate1: NOT A PASS\n  blocked: a rehearsal\n' >"$FAKE/judge-says"
echo 3 >"$FAKE/judge-code"
run w1_step rehearsal w1_judge
ok "a rehearsal's judge says that it does not count" exits 0
ok "it judges only the last gate1" [ "$(cat "$box/evidence/report.md")" = "# report of lab/results/gate1/new.json" ]
echo 'gate1: NOT A PASS' >"$FAKE/judge-says"
run w1_step rehearsal w1_judge
ok "a rehearsal without a block fails" refused "does not count"
run w1_step real w1_judge
ok "a verdict that fails is an answer" exits 0
echo 1 >"$FAKE/judge-code"
run w1_step real w1_judge
ok "a judge that breaks fails the step" refused "ended with exit 1"

run w1_step real w1_fingerprints_owner
ok "the owner's fingerprints" [ "$(grep -c '^fingerprint of' "$box/out/fingerprints-owner.txt")" = 4 ]
run w1_step real w1_fingerprints
ok "the server waits for them" refused "have not arrived"
cp "$box/out/fingerprints-owner.txt" "$box/inbox/"
run w1_step real w1_fingerprints
ok "equal fingerprints pass" exits 0
echo 2 >"$FAKE/fingerprint"
run w1_step real w1_fingerprints
ok "differing fingerprints fail" refused "differ between"
rm "$FAKE/fingerprint"

run w1_step real w1_facts
ok "facts.json becomes evidence" [ -f "$box/evidence/facts.json" ]

mkdir -p "$box/base/tools" "$FAKE/web"
printf '#!/usr/bin/env bash\necho rustup "$@" >>"$FAKE/calls"\n' >"$box/base/tools/rustup"
chmod +x "$box/base/tools/rustup"
echo "not duckdb" >"$FAKE/web/duckdb-cli-linux-amd64.tar.gz"
echo "not duckdb" >"$FAKE/web/duckdb-cli-linux-arm64.tar.gz"
: >"$FAKE/calls"
run w1_step real 'PATH=$LAB_BASE/tools:$PATH; w1_setup'
ok "setup runs setup.sh" grep -q '^setup.sh' "$FAKE/calls"
ok "and installs the pinned Rust" grep -q '^rustup toolchain install [0-9]' "$FAKE/calls"
ok "a DuckDB download with another hash is refused" refused "not the file this script was written for"
printf '#!/usr/bin/env bash\necho "v2.0.1 (Test) abc"\n' >"$box/base/tools/duckdb"
chmod +x "$box/base/tools/duckdb"
: >"$FAKE/curl.log"
run w1_step real 'PATH=$LAB_BASE/tools:$PATH; w1_setup'
ok "the right DuckDB that is there is kept" [ ! -s "$FAKE/curl.log" ]

# ---------------------------------------------------------------------------------------------
# datasets.sh.

data=$tmp/datasets
mkdir -p "$data/repo/lab/window" "$data/repo/lab/datasets" "$FAKE/web"
cp "$owner/lab/window/datasets.sh" "$data/repo/lab/window/"
printf 'datasets_dir = "%s/files"\n' "$data" >"$data/this-machine.toml"
echo "the first file, long enough to cut in half" >"$FAKE/web/one.parquet"
echo "the second file" >"$FAKE/web/two.parquet"
manifest_file() {
    printf '\n[[files]]\nurl = "https://example.org/data/%s"\nfile = "%s"\nsha256 = "%s"\nbytes = %s\n' \
        "$1" "$1" "$(lab_hash "$FAKE/web/$1")" "$(($(wc -c <"$FAKE/web/$1")))"
}
lab_hash() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -c 1-64
}
{
    echo 'name = "toy"'
    manifest_file one.parquet
    manifest_file two.parquet
    printf '\n[[columns]]\nsource = "a"\n'
} >"$data/repo/lab/datasets/toy.toml"
datasets() {
    LAB_TOML=$data/this-machine.toml PATH="$fixtures/tools:$plain_path" bash "$data/repo/lab/window/datasets.sh"
}
: >"$FAKE/curl.log"
: >"$FAKE/cargo.log"
: >"$FAKE/cut"
run datasets
ok "a cut download stops the step" refused "goes on where it stopped"
run datasets
ok "and goes on from what it has" grep -q 'one.parquet from [1-9]' "$FAKE/curl.log"
ok "the files are the manifest's" cmp -s "$FAKE/web/one.parquet" "$data/files/toy/one.parquet"
ok "then bench checks the dataset" grep -q 'dataset verify toy' "$FAKE/cargo.log"
: >"$FAKE/curl.log"
run datasets
ok "a file that is there is not downloaded again" [ ! -s "$FAKE/curl.log" ]
tr '[:lower:]' '[:upper:]' <"$FAKE/web/two.parquet" >"$data/files/toy/two.parquet"
run datasets
ok "a file of the right length and wrong bytes is downloaded again" cmp -s "$FAKE/web/two.parquet" "$data/files/toy/two.parquet"
sed 's|https://example.org|http://example.org|' "$data/repo/lab/datasets/toy.toml" >"$data/toy.toml"
mv "$data/toy.toml" "$data/repo/lab/datasets/toy.toml"
rm "$data/files/toy/one.parquet"
run datasets
ok "only https addresses are used" refused "https://"

# ---------------------------------------------------------------------------------------------
# prepare.sh: which drives it formats.

m=$FAKE/machine
r=$tmp/server-root
user=$(id -un)
disk() {
    mkdir -p "$m/disks/$1"
    echo disk >"$m/disks/$1/type"
    echo "$2" >"$m/disks/$1/size"
    : >"$m/disks/$1/mounted"
    : >"$m/disks/$1/children"
    : >"$m/disks/$1/blkid"
    : >"$m/disks/$1/wipefs"
    mkdir -p "$r/dev"
    : >"$r/dev/$1"
}
new_server() {
    rm -rf "$m" "$r"
    mkdir -p "$m/disks" "$r/etc/ssh" "$r/home/$user/.ssh"
    disk nvme0n1 960197124096
    printf '/boot/efi\n/\n' >"$m/disks/nvme0n1/mounted"
    printf 'nvme0n1p1\nnvme0n1p2\n' >"$m/disks/nvme0n1/children"
    echo 'PTTYPE="gpt"' >"$m/disks/nvme0n1/blkid"
    disk nvme1n1 1920383410176
    echo /dev/nvme0n1p2 >"$m/root-source"
    : >"$r/dev/nvme0n1p2"
    echo "ssh-ed25519 AAAA test" >"$r/home/$user/.ssh/authorized_keys"
    : >"$r/etc/fstab"
    : >"$m/mkfs.log"
}
prepare() {
    LAB_ROOT=$r SUDO_USER=$user PATH="$fixtures/machine:$plain_path" bash "$owner/lab/window/prepare.sh" "$@"
}
formats() { grep -c . "$m/mkfs.log" || true; }

new_server
run prepare --lab-drive /dev/nvme1n1
ok "an empty drive is formatted and mounted" exits 0
ok "as ext4 with the label lab" [ "$(cat "$m/mkfs.log")" = "-q -m 0 -L lab /dev/nvme1n1" ]
ok "in fstab by its label, with noatime" grep -qx 'LABEL=lab /lab ext4 noatime,nofail 0 2' "$r/etc/fstab"
ok "with work and datasets folders" [ -d "$r/lab/work" ] && [ -d "$r/lab/datasets" ]
ok "sign-in by key only" grep -qx 'PasswordAuthentication no' "$r/etc/ssh/sshd_config.d/00-lab.conf"
ok "SSH is the one open port" [ "$(grep -c '^ufw allow' "$m/calls")" = 1 ] && grep -qx 'ufw allow 22/tcp' "$m/calls"
ok "and the firewall is on" grep -qx 'ufw --force enable' "$m/calls"
run prepare --lab-drive /dev/nvme1n1
ok "a second start mounts it" exits 0
ok "and formats exactly once over two starts" [ "$(formats)" = 1 ]
ok "with one fstab line" [ "$(grep -c LABEL=lab "$r/etc/fstab")" = 1 ]
rm "$m/lab-mounted"
run prepare --lab-drive /dev/nvme1n1
ok "unmounted, it is mounted again" exits 0
ok "and still not formatted" [ "$(formats)" = 1 ]

refuses() {
    ok "$1: refused" refused "$2"
    ok "$1: not formatted" [ "$(formats)" = 0 ]
}
new_server
echo /mnt/data >"$m/disks/nvme1n1/mounted"
run prepare --lab-drive /dev/nvme1n1
refuses "a mounted drive" "is mounted"
new_server
run prepare --lab-drive /dev/nvme0n1
refuses "the drive of the system" "holds the system"
new_server
echo 1000204886016 >"$m/disks/nvme1n1/size"
run prepare --lab-drive /dev/nvme1n1
refuses "a drive under 1.5 TB" "1.5 TB"
new_server
echo nvme1n1p1 >"$m/disks/nvme1n1/children"
run prepare --lab-drive /dev/nvme1n1
refuses "a drive with a partition" "has partitions"
new_server
echo 'TYPE="xfs"' >"$m/disks/nvme1n1/blkid"
run prepare --lab-drive /dev/nvme1n1
refuses "a drive with a file system" "blkid finds"
new_server
echo '0x438 ext4' >"$m/disks/nvme1n1/wipefs"
run prepare --lab-drive /dev/nvme1n1
refuses "a drive with a signature" "wipefs finds"
new_server
echo part >"$m/disks/nvme1n1/type"
run prepare --lab-drive /dev/nvme1n1
refuses "a partition" "not a whole drive"
new_server
run prepare --lab-drive /dev/nvme9n1
refuses "a drive that is not there" "there is no /dev/nvme9n1"
new_server
echo /dev/nvme0n1 >"$m/label"
run prepare --lab-drive /dev/nvme1n1
refuses "the label lab on another drive" "has the label lab, not"
new_server
rm "$r/home/$user/.ssh/authorized_keys"
run prepare --lab-drive /dev/nvme1n1
refuses "no key to sign in with" "authorized_keys is empty"
ok "and passwords stay on" [ ! -e "$r/etc/ssh/sshd_config.d/00-lab.conf" ]
new_server
: >"$m/passwords-on"
run prepare --lab-drive /dev/nvme1n1
refuses "sshd that still takes passwords" "still takes passwords"
new_server
run prepare --rehearsal
ok "a rehearsal only makes /lab" exits 0
ok "with its folders" [ -d "$r/lab/work" ]
ok "formats nothing" [ "$(formats)" = 0 ]
ok "and leaves sshd alone" [ ! -e "$r/etc/ssh/sshd_config.d/00-lab.conf" ]
ok "wipefs is only ever asked to look" [ ! -e "$m/wiped" ]

# ---------------------------------------------------------------------------------------------
# check-machine.sh.

cm=$tmp/check-machine
good_machine() {
    new_server
    rm -rf "$cm"
    mkdir -p "$cm" "$r/proc/sys/kernel" "$r/lab/work" "$r/sys/fs/cgroup"
    echo 16 >"$m/cores"
    echo x86_64 >"$m/arch"
    echo 6.8.0-31-generic >"$m/kernel"
    echo none >"$m/virt"
    echo cgroup2fs >"$m/cgroup"
    echo /dev/nvme1n1 >"$m/lab-mounted"
    echo "flags : fpu avx2 avx512f" >"$r/proc/cpuinfo"
    echo "MemTotal:       65700000 kB" >"$r/proc/meminfo"
    echo 'PRETTY_NAME="Ubuntu 24.04.1 LTS"' >"$r/etc/os-release"
}
check_machine() {
    LAB_ROOT=$r LAB_MOUNT=$r/lab LAB_TOML=$cm/this-machine.toml LAB_EVIDENCE=$cm/evidence \
        PATH="$fixtures/machine:$plain_path" bash "$owner/lab/window/check-machine.sh" "$@"
}
toml_has() { grep -qxF "$1" "$cm/this-machine.toml"; }

good_machine
run check_machine
ok "the machine of A12 passes" exits 0
ok "its file is filled from the template" toml_has 'cores = 16'
ok "with the drives" toml_has 'lab_drive = "/dev/nvme1n1"'
ok "and the system's" toml_has 'system_drive = "/dev/nvme0n1"'
ok "and the simd it has" toml_has 'simd = ["avx2", "avx512f"]'
ok "and the fio numbers" toml_has 'randread_qd1_p99_us = 90'
ok "the sync too" toml_has 'sync_p99_us = 3000'
ok "turbo is not chosen for the owner" toml_has 'turbo = "unset"'
ok "the report names the drive's model" grep -q 'TESTDRIVE LAB' "$cm/evidence/machine.md"
ok "and each command" [ "$(grep -c '^\$ fio' "$cm/evidence/machine.md")" = 4 ]
ok "200 GB for 300 seconds" grep -q -- '--name=qd1 --filename=[^ ]* --size=200G .*--runtime=300 .*--iodepth=1' "$m/fio.log"
ok "70% reads at queue depth 16" grep -q -- '--rwmixread=70 --iodepth=16' "$m/fio.log"
ok "a sync after each write for 60 seconds" grep -q -- '--fdatasync=1 --ioengine=psync --runtime=60' "$m/fio.log"
ok "the files are deleted" [ ! -e "$r/lab/work/fio.dat" ]
sed -i.bak 's/^turbo = "unset"/turbo = "off"/' "$cm/this-machine.toml"
run check_machine
ok "the owner's turbo is kept" toml_has 'turbo = "off"'

# misses <what> <words>: the machine as changed fails, before fio.
misses() {
    run check_machine
    ok "$1 fails and is named" refused "$2"
    ok "$1: fio is not run" [ ! -e "$m/fio.log" ]
}
good_machine
echo kvm >"$m/virt"
misses "a virtual machine" "virtual machine (kvm)"
good_machine
echo aarch64 >"$m/arch"
misses "another processor" "not x86_64"
good_machine
echo 4 >"$m/cores"
misses "too few cores" "4 physical cores"
good_machine
echo "flags : fpu" >"$r/proc/cpuinfo"
misses "no AVX2" "no AVX2"
good_machine
echo "MemTotal:       32000000 kB" >"$r/proc/meminfo"
misses "too little RAM" "under 64 GB"
good_machine
rm -rf "$m/disks/nvme0n1"
misses "one NVMe drive" "under 2"
good_machine
echo 1000204886016 >"$m/disks/nvme1n1/size"
misses "a small lab drive" "under 1.5 TB"
good_machine
echo 6.0.9 >"$m/kernel"
misses "an old kernel" "older than 6.1"
good_machine
echo tmpfs >"$m/cgroup"
misses "no cgroup2" "not cgroup2fs"
good_machine
mkdir -p "$r/proc/sys/kernel"
echo 2 >"$r/proc/sys/kernel/io_uring_disabled"
misses "io_uring off" "io_uring is disabled"
good_machine
echo 4 >"$m/disks/nvme1n1/warning"
misses "a SMART warning" "critical warning 4"
good_machine
echo 3 >"$m/disks/nvme0n1/errors"
misses "media errors" "3 media errors"
good_machine
echo 500 >"$m/p99"
run check_machine
ok "a slow lab drive fails and is named" refused "above 400"
good_machine
echo kvm >"$m/virt"
run check_machine --rehearsal
ok "a rehearsal lists a miss and passes" exits 0
ok "naming it" says "MISS: it is a virtual machine"
ok "with small files" grep -q -- '--size=256M' "$m/fio.log"

# ---------------------------------------------------------------------------------------------
# The long run.

lr=$tmp/long
mkdir -p "$lr/lab/long-run" "$lr/lab/results/long" "$lr/.github/scripts"
cp "$source_repo/lab/long-run/run.sh" "$lr/lab/long-run/"
cp "$source_repo/.github/scripts/nightly-issue.sh" "$lr/.github/scripts/"
git -C "$lr" init -q -b main
git -C "$lr" add -A
git -C "$lr" commit -qm first
long() {
    PATH="$fixtures/tools:$plain_path" bash "$lr/lab/long-run/run.sh" "$@"
}
newest() { find "$lr/lab/results/long" -name '*.json' | sort -t - -k 4 -n | tail -n 1; }

: >"$FAKE/cargo.log"
run long
ok "a long run passes" exits 0
ok "its file is complete and green" [ "$(jq -r '"\(.complete) \(.green) \(.dirty)"' "$(newest)")" = "true true false" ]
ok "with every job" [ "$(jq -r '[.jobs[].name] | join(",")' "$(newest)")" = "fuzz base,fuzz format,crash planted,slow tests,rivals tests" ]
ok "the first seeds" [ "$(jq -r .seeds.start "$(newest)")" = 10000000000 ]
ok "an hour of fuzzing a group" grep -q 'nightly fuzz --group format --secs 3600' "$FAKE/cargo.log"
ok "20,000 seeds a suite" grep -q 'sim planted --seeds 20000 --start 10000000000' "$FAKE/cargo.log"
ok "a green run opens no issue" [ ! -e "$FAKE/gh.log" ]
echo "xtask sim planted" >"$FAKE/fail"
run long
ok "a failed job fails the run" exits 1
ok "the file is written also then" [ "$(jq -r '"\(.complete) \(.green)"' "$(newest)")" = "true false" ]
ok "with new seeds" [ "$(jq -r .seeds.start "$(newest)")" = 10000020000 ]
ok "the jobs after it still run" [ "$(jq -r '.jobs[-1].outcome' "$(newest)")" = passed ]
ok "the issue names the job and its seed" grep -q 'TEST_SEED=42' "$FAKE/issue.md"
ok "and no folder of this computer's user" not grep -q "$HOME" "$FAKE/issue.md"
ok "nightly-issue.sh opens it" grep -q 'gh issue create' "$FAKE/gh.log"
rm "$FAKE/fail"
if [ "$(uname -s)" = Darwin ]; then
    ok "a Mac stays awake" [ -s "$FAKE/caffeinate.log" ]
fi

# seven <count>: that many good runs, on the commit that is checked out.
seven() {
    local i
    rm -f "$lr"/lab/results/long/*.json
    for ((i = 1; i <= $1; i++)); do
        jq -n --arg commit "$(git -C "$lr" rev-parse HEAD)" --argjson i "$i" '
            {commit: $commit, dirty: false, started_utc: "2026-12-\(10 + $i)T01:00:00Z",
             seeds: {start: (10000000000 + 20000 * $i), count: 20000}, complete: true, green: true}' \
            >"$lr/lab/results/long/2026-12-$((10 + i))-1.json"
    done
}
# change <day> <jq filter>
change() {
    local file=$lr/lab/results/long/2026-12-$1-1.json
    jq "$2" "$file" >"$file.new"
    mv "$file.new" "$file"
}
proof() { long --proof HEAD; }

seven 7
run proof
ok "seven good runs prove it" exits 0
ok "and say so" says "Long runs green"
seven 6
run proof
ok "six runs are not enough" refused "only 6 long runs"
seven 8
change 14 '.green = false'
run proof
ok "a red run among the seven" refused "2026-12-14-1.json is not green"
seven 8
change 11 '.green = false'
run proof
ok "a red run before the seven does not count" exits 0
seven 7
change 15 '.complete = false'
run proof
ok "an incomplete run" refused "is not complete"
seven 7
change 13 '.seeds.start = 10000020000'
run proof
ok "repeated seeds" refused "ran seeds that"
seven 7
change 17 '.commit = "0000000000000000000000000000000000000000"'
run proof
ok "the last run on another commit" refused "was on commit 000000000000"
seven 7
change 12 '.dirty = true'
run proof
ok "a run on a changed tree" refused "changed working tree"
run long --proof 0123456789
ok "--proof names a commit" refused "no commit"

echo "$total tests, $failed failed"
[ "$failed" = 0 ]
