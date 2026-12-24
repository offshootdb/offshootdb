#!/usr/bin/env bash
# Tests the scripts of lab/machine against a pretend machine: fixtures/root stands for /, and
# fixtures/bin for the programs that look at the hardware. The scripts run from a copy in a
# temporary folder, and nothing outside it changes. Needs jq. It runs on Linux and macOS, where
# the scripts run under /bin/bash 3.2.
#
# The changes that a test makes are text for eval, so their names must not expand before then.
# shellcheck disable=SC2016
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: lab/machine/tests/run.sh [--help]

Runs the tests of the lab scripts and prints one line for each. Exits with 1 when one fails.
EOF
}

case ${1:-} in
    '') ;;
    -h | --help)
        usage
        exit 0
        ;;
    *)
        echo "run.sh: unknown argument $1: see --help" >&2
        exit 2
        ;;
esac
command -v jq >/dev/null 2>&1 || {
    echo "run.sh: jq is missing: install it (sudo apt-get install jq, or brew install jq)" >&2
    exit 1
}

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
fixtures=$here/fixtures
tmp=$(mktemp -d "${TMPDIR:-/tmp}/lab-scripts.XXXXXX")
# The real name of the folder: on macOS the temporary folder is reached through a link.
tmp=$(cd "$tmp" && pwd -P)
trap 'rm -rf "$tmp"' EXIT

repo=$tmp/repo
lab=$repo/lab/machine
machine=$tmp/root
log=$tmp/output.log
calls=$tmp/calls.log
failed=0
total=0
code=0
out=""
# What a real run could leave in the environment must not reach the scripts under test.
unset LAB_TOML LAB_ROOT SUDO_USER

mkdir -p "$lab" "$repo/lab/work"
cp "$here"/../*.sh "$here"/../this-machine.example.toml "$lab/"
: >"$log"
: >"$calls"

# fill_toml <file> [key=value...]: the real template, filled in for the pretend machine.
fill_toml() {
    local file=$1 pair
    shift
    sed -e 's/^label = .*/label = "lab-test"/' \
        -e 's/^turbo = .*/turbo = "off"/' \
        -e 's/^lab_drive = .*/lab_drive = "nvme1n1"/' \
        -e 's|^work_dir = .*|work_dir = "lab/work"|' \
        -e 's|^datasets_dir = .*|datasets_dir = "lab/dataset-files"|' \
        -e 's/^randread_qd1_p99_us = .*/randread_qd1_p99_us = 95/' \
        "$lab/this-machine.example.toml" >"$file"
    for pair in "$@"; do
        sed "s|^${pair%%=*} = .*|${pair%%=*} = ${pair#*=}|" "$file" >"$file.new"
        mv "$file.new" "$file"
    done
}

fresh_machine() {
    rm -rf "$machine"
    cp -R "$fixtures/root" "$machine"
    fill_toml "$lab/this-machine.toml"
}

# run <script> [argument...]: a script of the copy on the pretend machine. Sets $code and $out.
run() {
    local script=$1
    shift
    code=0
    out=$(LAB_ROOT=$machine FAKE_LOG=$calls PATH="$fixtures/bin:$PATH" /bin/bash "$lab/$script" "$@" 2>&1) || code=$?
    printf '%s\n' "$out" >>"$log"
}

# ok <what> <command...>: a test passes when the command succeeds.
ok() {
    local what=$1
    shift
    total=$((total + 1))
    if "$@"; then
        echo "ok   $what"
    else
        echo "FAIL $what (exit code $code)"
        printf '%s\n' "$out" | sed 's/^/     | /'
        failed=$((failed + 1))
    fi
}

exits() { [ "$code" = "$1" ]; }
says() { case $out in *"$1"*) ;; *) return 1 ;; esac }
silent_on() { ! says "$1"; }
gives() { exits "$1" && says "$2"; }
reasons() { [ "$(printf '%s\n' "$out" | grep -c '^- ')" = "$1" ]; }
facts() { jq -e "$1" "$lab/facts.json" >/dev/null; }
same_json() { diff <(jq -S "$1" "$2") <(jq -S "$1" "$3"); }
called() { grep -q -- "$1" "$calls"; }
times_called() { [ "$(grep -c -- "$1" "$calls")" = "$2" ]; }

echo "# facts.sh"
fresh_machine
mkdir "$tmp/scratch"
TMPDIR=$tmp/scratch run facts.sh --fio
ok "facts.sh --fio succeeds" exits 0
ok "facts.json is the expected one" same_json . "$fixtures/facts-expected.json" "$lab/facts.json"
ok "the fio read is 60 seconds at queue depth 1 with direct I/O" \
    called 'name=qd1 .*--rw=randread --bs=4k --iodepth=1 .*--direct=1 --runtime=60 '
ok "facts.sh leaves no temporary file" [ -z "$(find "$lab" -name '.facts.*'; ls -A "$tmp/scratch")" ]
run facts.sh --fio
ok "the probe file is written once, not again" times_called '--rw=write' 1
run facts.sh
ok "without --fio, fio is null" facts '.fio == null'
ok "without --fio, the rest is the same" same_json 'del(.fio)' "$fixtures/facts-expected.json" "$lab/facts.json"

rm -rf "$machine"/sys/devices/system/cpu/cpu*/cpufreq "$machine"/sys/devices/system/cpu/intel_pstate
run facts.sh
ok "without cpufreq, facts.sh still writes valid JSON" facts '.governor == "" and .turbo == null and .smt'
mkdir -p "$machine/sys/devices/system/cpu/cpufreq"
echo 1 >"$machine/sys/devices/system/cpu/cpufreq/boost"
run facts.sh
ok "turbo is read from the boost file" facts '.turbo == true'

rmdir "$repo/lab/work" 2>/dev/null || mv "$repo/lab/work" "$tmp/work.kept"
run facts.sh
ok "facts.sh says what to do without work_dir" gives 1 'run sudo lab/machine/setup.sh'
mv "$tmp/work.kept" "$repo/lab/work"
LAB_TOML=$tmp/none.toml run facts.sh
ok "facts.sh says what to do without this-machine.toml" gives 1 'copy lab/machine/this-machine.example.toml'
run facts.sh --bogus
ok "facts.sh refuses an unknown argument" exits 2

echo "# quiet.sh"
fresh_machine
run quiet.sh
ok "quiet.sh passes on the good machine" gives 0 'the machine is ready'
run quiet.sh --fio
ok "quiet.sh --fio passes on the good machine" gives 0 'the machine is ready'

busy() {
    echo '3.14 2.00 1.00 5/412 31337' >"$machine/proc/loadavg"
}
swapping() {
    sed -e 's/^SwapTotal:.*/SwapTotal:       8388604 kB/' -e 's/^SwapFree:.*/SwapFree:        8000000 kB/' \
        "$fixtures/root/proc/meminfo" >"$machine/proc/meminfo"
}
busy
swapping
run quiet.sh
ok "a busy machine that swaps is refused" exits 1
ok "  the load is named" says 'load average is 3.14'
ok "  swap is named" says 'swap is in use: 8388604 KiB of swap is on, 388604 KiB of it taken'
ok "  and nothing else" reasons 2

# refuses <what> <phrase> <change> [quiet.sh argument...]: one fault on a good machine gives
# exactly one reason.
refuses() {
    local what=$1 phrase=$2 change=$3
    shift 3
    fresh_machine
    eval "$change"
    run quiet.sh "$@"
    ok "$what is refused" gives 1 "$phrase"
    ok "  with that reason alone" reasons 1
}
# passes <what> <change> [quiet.sh argument...]
passes() {
    local what=$1 change=$2
    shift 2
    fresh_machine
    eval "$change"
    run quiet.sh "$@"
    ok "$what passes" gives 0 'the machine is ready'
}
cpu=sys/devices/system/cpu
passes "a load of 0.49" 'echo "0.49 0 0 1/1 1" >"$machine/proc/loadavg"'
refuses "a load of 0.50" 'load average is 0.50' 'echo "0.50 0 0 1/1 1" >"$machine/proc/loadavg"'
refuses "one core in powersave" 'governor is powersave' 'echo powersave >"$machine/$cpu/cpu10/cpufreq/scaling_governor"'
refuses "a machine without cpufreq" 'no CPU governor' 'rm -rf "$machine"/$cpu/cpu*/cpufreq'
refuses "swap that is on and empty" 'swap is in use' \
    'sed -e "s/^SwapTotal:.*/SwapTotal: 4 kB/" -e "s/^SwapFree:.*/SwapFree: 4 kB/" "$fixtures/root/proc/meminfo" >"$machine/proc/meminfo"'
refuses "a scheduler on the lab drive" 'scheduler of nvme1n1 is mq-deadline' \
    'echo "none [mq-deadline]" >"$machine/sys/block/nvme1n1/queue/scheduler"'
passes "a scheduler on another drive" 'echo "none [mq-deadline]" >"$machine/sys/block/nvme0n1/queue/scheduler"'
refuses "a lab_drive that is a partition" 'not a partition' 'fill_toml "$lab/this-machine.toml" "lab_drive=\"nvme1n1p1\""'
refuses "an empty lab_drive" 'lab_drive is empty' 'fill_toml "$lab/this-machine.toml" "lab_drive=\"\""'
passes "a lab_drive with /dev/" 'fill_toml "$lab/this-machine.toml" "lab_drive=\"/dev/nvme1n1\""'
refuses "turbo on where the file says off" 'turbo is on, and this-machine.toml says off' \
    'echo 0 >"$machine/$cpu/intel_pstate/no_turbo"'
refuses "turbo that the kernel does not show" 'turbo is unknown' 'rm -rf "$machine/$cpu/intel_pstate"'
passes "any turbo where the file says unset" \
    'echo 0 >"$machine/$cpu/intel_pstate/no_turbo"; fill_toml "$lab/this-machine.toml" "turbo=\"unset\""'
refuses "a running apt-get" 'package tool is running (apt-get)' 'echo apt-get >"$machine/proc/812/comm"'
refuses "a running dpkg" 'package tool is running (dpkg)' 'echo dpkg >"$machine/proc/812/comm"'
FAKE_DF_KIB=100000000 refuses "too little space" 'work_dir has 102 GB free, and this run needs 200 GB' true
FAKE_DF_KIB=100000000 passes "the same space when less is needed" true --need-gb 100
refuses "a missing work_dir" 'does not exist' 'fill_toml "$lab/this-machine.toml" "work_dir=\"lab/nowhere\""'
passes "a drive at 69.999 degrees" 'echo 69999 >"$machine/sys/class/hwmon/hwmon2/temp1_input"'
refuses "a drive at 70 degrees" 'a drive is at 70 degrees Celsius (hwmon2)' \
    'echo 70000 >"$machine/sys/class/hwmon/hwmon2/temp1_input"'
FAKE_P99_NS=142500 passes "a p99 of 1.5 times the drive's" true --fio
FAKE_P99_NS=142600 refuses "a slower p99" 'p99 of 142.6 us, over 1.5 times the 95 us' true --fio
FAKE_P99_NS=500000 passes "a slow drive without --fio" true
refuses "--fio without a measured p99" 'randread_qd1_p99_us is not set' \
    'fill_toml "$lab/this-machine.toml" "randread_qd1_p99_us=0"' --fio
refuses "--fio without the probe file" 'run lab/machine/facts.sh --fio once' \
    'mv "$repo/lab/work/lab-fio-probe.dat" "$tmp/probe.kept"' --fio
mv "$tmp/probe.kept" "$repo/lab/work/lab-fio-probe.dat"

# A comparison that cannot be made must count against the machine, never for it. GNU awk once
# refused a variable name here, and a loaded machine passed.
mkdir "$tmp/bad-awk"
printf '#!/bin/sh\ncase "$*" in *BEGIN*) exit 2 ;; esac\nexec %s "$@"\n' "$(command -v awk)" >"$tmp/bad-awk/awk"
chmod +x "$tmp/bad-awk/awk"
fresh_machine
busy
PATH="$tmp/bad-awk:$PATH" run quiet.sh
ok "a load that cannot be compared is refused" gives 1 'load average is 3.14'

fresh_machine
rm -rf "$machine/sys/class/hwmon"
run quiet.sh
ok "without a temperature sensor, quiet.sh says so and passes" gives 0 'heat is not checked'

# A sleep that ends the load: the second try must see it.
mkdir "$tmp/sleep"
cat >"$tmp/sleep/sleep" <<'EOF'
#!/bin/sh
echo "0.01 0.01 0.01 1/1 1" >"$LAB_ROOT/proc/loadavg"
EOF
chmod +x "$tmp/sleep/sleep"
fresh_machine
busy
: >"$calls"
PATH="$tmp/sleep:$PATH" run quiet.sh --wait 60 --fio
ok "--wait tries again until the machine is ready" gives 0 'the machine is ready'
ok "  and says so while it waits" says 'trying again in 10 s'
ok "  the drive is read once, after the rest has passed" times_called '--name=quiet' 1
fresh_machine
busy
: >"$calls"
run quiet.sh --wait 1 --fio
ok "--wait gives up in time" gives 1 'load average is 3.14'
ok "  and the last try reads the drive all the same" times_called '--name=quiet' 1

fresh_machine
run quiet.sh --wait soon
ok "quiet.sh refuses a wait that is no number" exits 2
run quiet.sh --bogus
ok "quiet.sh refuses an unknown argument" exits 2
LAB_TOML=$tmp/none.toml run quiet.sh
ok "quiet.sh says what to do without this-machine.toml" gives 2 'copy lab/machine/this-machine.example.toml'

echo "# setup.sh"
# Whatever changes a system: a dry run must call none of them.
mkdir "$tmp/trap"
for tool in apt-get apt-cache systemctl swapoff loginctl visudo install cp mv curl gpg chmod chown mkdir; do
    printf '#!/bin/sh\necho "%s $*" >>"%s"\nexit 1\n' "$tool" "$tmp/trapped" >"$tmp/trap/$tool"
    chmod +x "$tmp/trap/$tool"
done
dry_run() {
    SUDO_USER=${as_user:-labuser} LAB_TOML=$tmp/setup.toml PATH="$tmp/trap:$PATH" run setup.sh --dry-run
}
snapshot() {
    find "$repo" "$machine" | sort
    find "$repo" "$machine" -type f ! -name '*.dat' -exec cksum {} + | sort
}
sudoers_rule='labuser ALL=(root) NOPASSWD: /usr/local/lib/lab/drop-caches.sh ""'
# The text a dry run would write to a file.
written() {
    printf '%s\n' "$out" | awk -v head="+ write $1 " '
        index($0, head) == 1 { inside = 1; next }
        !/^    \| / { inside = 0 }
        inside { sub(/^    \| /, ""); print }'
}

fresh_machine
fill_toml "$tmp/setup.toml" 'work_dir="lab/fresh-work"'
before=$(snapshot)
dry_run
ok "the dry run succeeds" exits 0
ok "it changes nothing" [ "$(snapshot)" = "$before" ]
ok "it runs no program that could" [ ! -e "$tmp/trapped" ]
ok "it never prints mkfs" silent_on mkfs
ok "it does not name run-in-64m.sh" silent_on run-in-64m.sh
ok "it installs the tools" says 'install -y build-essential clang libclang-dev cmake pkg-config git jq fio nvme-cli shellcheck'
ok "it installs cpupower for the running kernel" says 'linux-tools-common linux-tools-6.8.0-99-generic'
ok "it installs PostgreSQL 18" says 'install -y postgresql-18'
ok "from the project's repository, with its key" \
    says 'deb [signed-by=/etc/apt/keyrings/lab-pgdg.asc] https://apt.postgresql.org/pub/repos/apt noble-pgdg main'
ok "it checks the key's fingerprint" says 'B97B0AFCAA1A47F044F244A07FCC7D46ACCC4CF8'
ok "it stops the packaged PostgreSQL" says 'systemctl disable --now postgresql.service'
ok "it turns swap off" says '+ swapoff -a'
ok "it saves fstab first" says '+ cp -p /etc/fstab /etc/fstab.lab-backup'
ok "it comments the swap line out" says '# off for the lab (setup.sh): /swapfile none swap sw 0 0'
ok "it disables the apt timers" says 'systemctl disable --now apt-daily.timer apt-daily-upgrade.timer'
ok "it makes work_dir for the user" says "install -d -o labuser -g labuser $repo/lab/fresh-work"
ok "it installs a root-owned copy of drop-caches.sh" \
    says "install -o root -g root -m 0755 $lab/drop-caches.sh /usr/local/lib/lab/drop-caches.sh"
ok "the sudoers rule is that copy alone, without arguments" [ "$(written /etc/sudoers.d/lab-drop-caches)" = "$sudoers_rule" ]
ok "the rule is checked with visudo" says '+ visudo -c'
ok "it keeps the user's manager running" says '+ loginctl enable-linger labuser'
ok "the unit applies the turbo of the file" says 'ExecStart=/usr/local/lib/lab/tune.sh off'
written /usr/local/lib/lab/tune.sh >"$tmp/tune.sh"

# What the boot unit would run, on the pretend machine.
tune() {
    code=0
    out=$(LAB_ROOT=$machine /bin/bash "$tmp/tune.sh" "$1" 2>&1) || code=$?
}
holds() { [ "$(cat "$machine/$1")" = "$2" ]; }
fresh_machine
echo powersave >"$machine/$cpu/cpu10/cpufreq/scaling_governor"
echo 'none [mq-deadline]' >"$machine/sys/block/nvme1n1/queue/scheduler"
echo 0 >"$machine/$cpu/intel_pstate/no_turbo"
tune off
ok "tune.sh succeeds" exits 0
ok "  sets the performance governor" holds "$cpu/cpu10/cpufreq/scaling_governor" performance
ok "  sets no scheduler on NVMe drives" holds sys/block/nvme1n1/queue/scheduler none
ok "  turns turbo off" holds "$cpu/intel_pstate/no_turbo" 1
ok "  leaves other drives alone" holds sys/block/sr0/queue/scheduler '[mq-deadline] none'
tune on
ok "tune.sh turns turbo on" holds "$cpu/intel_pstate/no_turbo" 0
tune unset
ok "tune.sh leaves turbo as it is when unset" holds "$cpu/intel_pstate/no_turbo" 0
rm -rf "$machine/$cpu/intel_pstate"
mkdir -p "$machine/$cpu/cpufreq"
echo 0 >"$machine/$cpu/cpufreq/boost"
tune on
ok "tune.sh turns boost on" holds "$cpu/cpufreq/boost" 1
rm -rf "$machine/$cpu/cpufreq"
tune off
ok "tune.sh fails when turbo cannot be set" gives 1 'this kernel has no switch for it'

fresh_machine
fill_toml "$tmp/setup.toml" 'work_dir="lab/fresh-work"' 'turbo="unset"'
dry_run
ok "turbo unset reaches the unit as unset" says 'ExecStart=/usr/local/lib/lab/tune.sh unset'
echo 'deb [signed-by=/x] https://apt.postgresql.org/pub/repos/apt noble-pgdg main' >"$machine/etc/apt/sources.list.d/pgdg.list"
dry_run
ok "a PostgreSQL repository that is there is kept" says "keeping the PostgreSQL project's repository"
ok "  and no second one is written" silent_on 'lab-pgdg'

fresh_machine
printf '%s\n' 'PRETTY_NAME="Debian GNU/Linux 13 (trixie)"' 'ID=debian' 'VERSION_CODENAME=trixie' >"$machine/etc/os-release"
dry_run
ok "Debian is set up too" gives 0 'trixie-pgdg main'
ok "  with its own cpupower package" says 'linux-cpupower'
ok "  and no Ubuntu one" silent_on 'linux-tools'

refused() {
    local what=$1 phrase=$2
    dry_run
    ok "setup.sh refuses $what" gives 1 "$phrase"
    ok "  before any action" silent_on '+ '
}
printf '%s\n' 'ID=fedora' 'VERSION_CODENAME=rawhide' >"$machine/etc/os-release"
refused "another distribution" 'not Ubuntu or Debian'
fresh_machine
as_user=root refused "a root shell without a lab user" 'there is no lab user'
as_user='evil ALL' refused "a user name that does not belong in sudoers" 'does not put in a sudoers file'
fill_toml "$tmp/setup.toml" 'work_dir="lab/fresh-work"' 'turbo="maybe"'
refused "an unknown turbo" 'write "on", "off" or "unset"'
fill_toml "$tmp/setup.toml" 'work_dir=""'
refused "an empty work_dir" 'work_dir is empty'
mkdir -p "$repo/lab/taken"
: >"$repo/lab/taken/file"
fill_toml "$tmp/setup.toml" 'datasets_dir="lab/taken"'
refused "a folder of someone else that is not empty" 'does not belong to labuser'
ln -s "$repo/lab/taken" "$repo/lab/link"
fill_toml "$tmp/setup.toml" 'work_dir="lab/link"'
refused "a folder that is a symbolic link" 'symbolic link'
fill_toml "$tmp/setup.toml" 'work_dir="lab/work/../.."'
refused "a path with .." 'must not hold . or ..'
rm "$repo/lab/link"
rm -rf "$repo/lab/taken"
if [ "$(id -u)" != 0 ]; then
    run setup.sh
    ok "setup.sh refuses to run without root" gives 1 'run sudo lab/machine/setup.sh'
fi
# Writing root's files needs root, so the function that does it is tried by itself.
mkdir "$tmp/put"
code=0
out=$(/bin/bash -c '
    set -euo pipefail
    dry=0
    tmp_file=""
    die() { echo "setup: $*" >&2; exit 1; }
    eval "$(sed -n "/^put_file()/,/^}/p" "$1")"
    echo text | put_file "$2/kept" 0600
    echo text | put_file "$2/refused" 0600 false
' - "$lab/setup.sh" "$tmp/put" 2>&1) || code=$?
ok "a file that fails its check stops the script" gives 1 'did not pass "false"'
ok "  and only the file that passed is there" [ "$(ls -A "$tmp/put")" = kept ]

echo "# drop-caches.sh"
if [ "$(id -u)" != 0 ]; then
    run drop-caches.sh
    ok "drop-caches.sh says that it needs root" gives 1 'not root'
fi
run drop-caches.sh now
ok "drop-caches.sh takes no argument" exits 2

echo "# run-in-64m.sh"
# It refuses root, so there is nothing more to try as root.
if [ "$(id -u)" != 0 ]; then
    cg=sys/fs/cgroup/user.slice/lab.scope
    fresh_machine
    : >"$calls"
    run run-in-64m.sh -- sh -c 'echo to-stderr >&2; exit 3'
    ok "the command's exit code comes back" exits 3
    ok "  and what it writes to standard error" says 'to-stderr'
    ok "  with the peak and the counts" says 'peak_bytes=5242880 oom=0 oom_kill=0'
    ok "  in a user scope with the limit and no swap" \
        called 'systemd-run --user --scope --quiet -p MemoryMax=64M -p MemorySwapMax=0 -p OOMPolicy=continue -- '
    echo 134217728 >"$machine/$cg/memory.max"
    run run-in-64m.sh --mb 128 -- echo "a b" c
    ok "--mb sets the limit, and arguments stay whole" gives 0 'a b c'
    ok "  in the scope" called 'MemoryMax=128M'
    run run-in-64m.sh -- touch "$tmp/ran"
    ok "a limit that differs from what was asked stops with 125" gives 125 'memory.max is 134217728 and should be 67108864'
    ok "  and the command never runs" [ ! -e "$tmp/ran" ]
    fresh_machine
    echo max >"$machine/$cg/memory.swap.max"
    run run-in-64m.sh -- touch "$tmp/ran"
    ok "swap that is left on stops with 125" gives 125 'memory.swap.max is max and should be 0'
    ok "  and the command never runs" [ ! -e "$tmp/ran" ]
    fresh_machine
    printf '%s\n' 'oom 2' 'oom_kill 1' >"$machine/$cg/memory.events"
    run run-in-64m.sh -- true
    ok "a kill for memory gives 137, even when the command ends well" gives 137 'oom=2 oom_kill=1'
    mkdir "$tmp/broken"
    printf '#!/bin/sh\n[ "$1" = --version ] && echo "systemd 255" && exit 0\nexit 1\n' >"$tmp/broken/systemd-run"
    chmod +x "$tmp/broken/systemd-run"
    code=0
    out=$(LAB_ROOT=$machine PATH="$tmp/broken:$PATH" /bin/bash "$lab/run-in-64m.sh" -- true 2>&1) || code=$?
    ok "a scope that cannot be started gives 125" gives 125 'no scope was started'
    run run-in-64m.sh
    ok "run-in-64m.sh needs a command" exits 2
    run run-in-64m.sh --mb 0 -- true
    ok "run-in-64m.sh refuses a limit of 0" exits 2
    run run-in-64m.sh true
    ok "run-in-64m.sh wants -- before the command" exits 2
fi

echo "# every script"
for script in setup.sh facts.sh quiet.sh drop-caches.sh run-in-64m.sh; do
    run "$script" --help
    ok "$script --help" gives 0 'Usage: '
done
# A tool that erases a drive has no place in these scripts.
ok "no script calls a tool that erases a drive" \
    [ -z "$(grep -nwE 'mkfs|wipefs|parted|fdisk|sgdisk|sfdisk|blkdiscard|shred' "$lab"/*.sh || true)" ]
fresh_machine
run facts.sh --fio
out=""
ok "no output holds the host name, a serial number or the drive's address and user" \
    [ -z "$(grep -E 'fixture-host-7f3a|FIXTURESERIAL|fixtureuser|192\.0\.2\.7' "$log" "$lab/facts.json" || true)" ]

echo "$total tests, $failed failed"
[ "$failed" = 0 ]
