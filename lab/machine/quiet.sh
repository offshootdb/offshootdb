#!/usr/bin/env bash
# Says whether the machine is ready for a measured run, and names every reason when it is not.
# It changes nothing and writes no file. Keep it within bash 3.2: the tests also run on macOS.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
toml=${LAB_TOML:-$here/this-machine.toml}
# The tests point this at a pretend machine.
root=${LAB_ROOT:-}
reasons=""
tmp_report=""
no_sensor_said=0

usage() {
    cat <<'EOF'
Usage: quiet.sh [--wait <seconds>] [--need-gb <n>] [--fio] [--help]

Exits with 0 when the machine is ready for a measured run. Otherwise it exits with 1 and
prints every reason. It exits with 2 on wrong use or a missing file. It reads lab_drive,
turbo, work_dir and [fio] from lab/machine/this-machine.toml, or from the file that
LAB_TOML names.

  --wait <seconds>  Try again every 10 seconds for this long.
  --need-gb <n>     Free space that work_dir must have, in GB of 1,000,000,000 bytes (200).
  --fio             Also read the drive for 10 seconds. Run facts.sh --fio once before.
EOF
}

die() {
    echo "quiet: $*" >&2
    exit 2
}

add() {
    reasons="$reasons- $1"$'\n'
}

# toml_get <table> <key>: a value of this-machine.toml without its quotes. The top level is "".
toml_get() {
    awk -v table="$1" -v key="$2" '
        /^[[:space:]]*\[/ {
            current = $0
            sub(/^[[:space:]]*\[/, "", current)
            sub(/\].*$/, "", current)
            next
        }
        current == table && $0 ~ ("^[[:space:]]*" key "[[:space:]]*=") {
            value = $0
            sub(/^[^=]*=[[:space:]]*/, "", value)
            if (value ~ /^"/) {
                sub(/^"/, "", value)
                sub(/".*$/, "", value)
            } else {
                sub(/[[:space:]]*(#.*)?$/, "", value)
            }
            print value
            exit
        }' "$toml"
}

# The first line of a file, or nothing when it cannot be read.
first_line() {
    local line=""
    { IFS= read -r line <"$1"; } 2>/dev/null || true
    printf '%s' "$line"
}

check_load() {
    local load rest=""
    load=$(first_line "$root/proc/loadavg")
    rest=${load%% *}
    case $rest in
        '' | *[!0-9.]*) add "the load average cannot be read from /proc/loadavg: this needs Linux" ;;
        *)
            # Asked this way round, an awk that fails counts against the machine.
            if ! awk -v value="$rest" 'BEGIN { exit !(value < 0.5) }'; then
                add "the 1-minute load average is $rest, and must be below 0.5: wait, or stop the busy process (top shows it)"
            fi
            ;;
    esac
}

check_governor() {
    local file line found=0 wrong=""
    for file in "$root"/sys/devices/system/cpu/cpu[0-9]*/cpufreq/scaling_governor; do
        line=$(first_line "$file")
        [ -n "$line" ] || continue
        found=1
        [ "$line" = performance ] || wrong="$wrong$line"$'\n'
    done
    if [ "$found" = 0 ]; then
        add "the kernel shows no CPU governor (no cpufreq), so it is not performance: a virtual machine cannot do a measured run"
    elif [ -n "$wrong" ]; then
        wrong=$(printf '%s' "$wrong" | sort -u | paste -sd, -)
        add "the CPU governor is $wrong, not performance: run sudo systemctl restart lab-tune.service, which setup.sh installs"
    fi
}

check_swap() {
    local total free
    total=$(awk '$1 == "SwapTotal:" { print $2; exit }' "$root/proc/meminfo" 2>/dev/null || true)
    free=$(awk '$1 == "SwapFree:" { print $2; exit }' "$root/proc/meminfo" 2>/dev/null || true)
    case $total:$free in
        *[!0-9:]* | :* | *:) add "swap cannot be read from /proc/meminfo: this needs Linux" ;;
        0:*) ;;
        *)
            add "swap is in use: $total KiB of swap is on, $((total - free)) KiB of it taken: run sudo swapoff -a, and see setup.sh"
            ;;
    esac
}

check_scheduler() {
    local drive=${lab_drive#/dev/} scheduler
    if [ -z "$drive" ]; then
        add "lab_drive is empty in $toml: name the drive that holds the lab, such as nvme1n1"
        return
    fi
    scheduler=$(first_line "$root/sys/block/$drive/queue/scheduler")
    if [ -z "$scheduler" ]; then
        add "there is no drive $drive in /sys/block: give lab_drive in $toml as a whole drive, not a partition"
        return
    fi
    case $scheduler in
        *\[*\]*)
            scheduler=${scheduler#*\[}
            scheduler=${scheduler%%\]*}
            ;;
    esac
    [ "$scheduler" = none ] ||
        add "the I/O scheduler of $drive is $scheduler, not none: run sudo systemctl restart lab-tune.service"
}

check_turbo() {
    local have=unknown
    case $want_turbo in
        '' | unset) return ;;
        on | off) ;;
        *)
            add "turbo is \"$want_turbo\" in $toml: write \"on\", \"off\" or \"unset\""
            return
            ;;
    esac
    case $(first_line "$root/sys/devices/system/cpu/intel_pstate/no_turbo") in
        0) have=on ;;
        1) have=off ;;
        *)
            case $(first_line "$root/sys/devices/system/cpu/cpufreq/boost") in
                1) have=on ;;
                0) have=off ;;
            esac
            ;;
    esac
    [ "$have" = "$want_turbo" ] ||
        add "turbo is $have, and this-machine.toml says $want_turbo: run sudo lab/machine/setup.sh again, or correct the file"
}

check_package_tools() {
    local file name busy=""
    for file in "$root"/proc/[0-9]*/comm; do
        name=$(first_line "$file")
        # A process name is cut at 15 characters. The unattended-upgrades service always runs,
        # waiting for a shutdown; what it starts to install anything is in this list.
        case $name in
            apt | apt-get | aptitude | apt.systemd.dai | dpkg | dpkg-*) busy="$busy$name"$'\n' ;;
        esac
    done
    [ -z "$busy" ] && return
    busy=$(printf '%s' "$busy" | sort -u | paste -sd, -)
    add "a package tool is running ($busy): wait until it is done"
}

check_free_space() {
    local kib free
    if [ -z "$work_dir" ]; then
        add "work_dir is empty in $toml: name a folder on the lab drive"
    elif [ ! -d "$work_dir" ]; then
        add "work_dir $work_dir does not exist: run sudo lab/machine/setup.sh"
    else
        kib=$(df -Pk "$work_dir" | awk 'NR == 2 { print $4 }' || true)
        case $kib in
            '' | *[!0-9]*)
                add "df cannot say how much space $work_dir has"
                return
                ;;
        esac
        free=$((kib * 1024 / 1000000000))
        [ "$free" -ge "$need_gb" ] ||
            add "work_dir has $free GB free, and this run needs $need_gb GB: remove old work files, or give --need-gb"
    fi
}

check_temperature() {
    local dir heat sensors=0
    for dir in "$root"/sys/class/hwmon/hwmon*; do
        case $(first_line "$dir/name") in
            nvme | drivetemp) ;;
            *) continue ;;
        esac
        # In thousandths of a degree. The first sensor of an NVMe drive is the whole drive's.
        heat=$(first_line "$dir/temp1_input")
        case $heat in
            '' | *[!0-9]*) continue ;;
        esac
        sensors=1
        [ "$heat" -lt 70000 ] ||
            add "a drive is at $((heat / 1000)) degrees Celsius (${dir##*/}), and must be below 70: let it cool, and see to the server's fans"
    done
    if [ "$sensors" = 0 ] && [ "$no_sensor_said" = 0 ]; then
        echo "quiet: no drive has a temperature sensor here, so heat is not checked" >&2
        no_sensor_said=1
    fi
}

check_read() {
    local probe p99
    probe=$work_dir/lab-fio-probe.dat
    case $limit_us in
        '' | *[!0-9.]*) limit_us=0 ;;
    esac
    if ! awk -v limit="$limit_us" 'BEGIN { exit !(limit > 0) }'; then
        add "randread_qd1_p99_us is not set under [fio] in $toml: measure the drive (lab/machine/README.md)"
        return
    fi
    if ! command -v fio >/dev/null 2>&1 || ! command -v jq >/dev/null 2>&1; then
        add "fio or jq is missing: run sudo lab/machine/setup.sh"
        return
    fi
    if [ ! -f "$probe" ]; then
        add "there is no probe file $probe: run lab/machine/facts.sh --fio once"
        return
    fi
    tmp_report=$(mktemp "${TMPDIR:-/tmp}/lab-fio.XXXXXX")
    if ! fio --name=quiet --filename="$probe" --size=4G --rw=randread --bs=4k --iodepth=1 \
        --ioengine=io_uring --direct=1 --runtime=10 --time_based --percentile_list=99 \
        --output-format=json --output="$tmp_report" >&2; then
        add "fio could not read $probe: see its message above"
    else
        p99=$(jq -r '.jobs[0].read.clat_ns.percentile."99.000000" / 1000' "$tmp_report" 2>/dev/null || true)
        case $p99 in
            '' | *[!0-9.]*) add "fio's report does not hold the 99th percentile: check the version of fio" ;;
            *)
                if ! awk -v p99="$p99" -v limit="$limit_us" 'BEGIN { exit !(p99 <= 1.5 * limit) }'; then
                    add "a 10 second random read has a p99 of $p99 us, over 1.5 times the $limit_us us of this-machine.toml: something else uses the drive, or it is hot"
                fi
                ;;
        esac
    fi
    rm -f "$tmp_report"
}

wait_s=0
need_gb=200
with_fio=0
while [ "$#" -gt 0 ]; do
    case $1 in
        --wait | --need-gb)
            case ${2:-} in
                '' | *[!0-9]*) die "$1 needs a whole number: see --help" ;;
            esac
            if [ "$1" = --wait ]; then wait_s=$2; else need_gb=$2; fi
            shift
            ;;
        --fio) with_fio=1 ;;
        -h | --help)
            usage
            exit 0
            ;;
        *) die "unknown argument $1: see --help" ;;
    esac
    shift
done

[ -r "$toml" ] || die "$toml is missing: copy lab/machine/this-machine.example.toml to it and fill it in"
lab_drive=$(toml_get "" lab_drive)
want_turbo=$(toml_get "" turbo)
work_dir=$(toml_get "" work_dir)
case $work_dir in
    '' | /*) ;;
    *) work_dir=$repo/$work_dir ;;
esac
limit_us=$(toml_get fio randread_qd1_p99_us)

trap 'rm -f "$tmp_report"' EXIT

SECONDS=0
while :; do
    last=0
    [ "$SECONDS" -lt "$wait_s" ] || last=1
    reasons=""
    check_load
    check_governor
    check_swap
    check_scheduler
    check_turbo
    check_package_tools
    check_free_space
    check_temperature
    # The read takes 10 seconds and is itself some load, so while there is still time to wait it
    # runs only on a machine that passed everything else.
    if [ "$with_fio" = 1 ] && { [ -z "$reasons" ] || [ "$last" = 1 ]; }; then
        check_read
    fi
    if [ -z "$reasons" ]; then
        echo "quiet: the machine is ready"
        exit 0
    fi
    [ "$last" = 0 ] || break
    left=$((wait_s - SECONDS))
    [ "$left" -le 10 ] || left=10
    [ "$left" -ge 0 ] || left=0
    echo "quiet: not ready yet, trying again in $left s" >&2
    sleep "$left"
done

{
    echo "quiet: the machine is not ready:"
    printf '%s' "$reasons"
} >&2
exit 1
