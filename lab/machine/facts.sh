#!/usr/bin/env bash
# Writes facts.json beside this script: what this machine is, with the fields of `Machine` in
# crates/bench/src/record.rs. It holds no host name, address, serial number or user name.
# Keep it within bash 3.2: the tests also run on macOS.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
toml=${LAB_TOML:-$here/this-machine.toml}
# The tests point this at a pretend machine.
root=${LAB_ROOT:-}
tmp_facts=""
tmp_report=""

usage() {
    cat <<'EOF'
Usage: facts.sh [--fio] [--help]

Writes lab/machine/facts.json: the processor, memory, kernel, drives and settings of this
machine. It reads label and work_dir from lab/machine/this-machine.toml, or from the file
that LAB_TOML names.

  --fio    Also measure the lab drive: 60 seconds of 4 KB random reads at queue depth 1,
           with direct I/O, on a 4 GiB file that it keeps in work_dir for quiet.sh.
           Without it, "fio" is null, and no result counts for a gate.
EOF
}

die() {
    echo "facts: $*" >&2
    exit 1
}

cleanup() {
    rm -f "$tmp_facts" "$tmp_report"
}

need() {
    command -v "$1" >/dev/null 2>&1 || die "$1 is missing: run sudo lab/machine/setup.sh"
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

trim() {
    printf '%s' "$1" | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//'
}

# cpu_field <name>: one line of lscpu, without its name. Newer versions indent some lines.
cpu_field() {
    printf '%s\n' "$lscpu_text" | awk -v name="$1:" '
        {
            sub(/^[[:space:]]+/, "")
            if (index($0, name) == 1) {
                value = substr($0, length(name) + 1)
                sub(/^[[:space:]]+/, "", value)
                print value
                exit
            }
        }'
}

# mem_bytes <name>: a line of /proc/meminfo, which counts in KiB.
mem_bytes() {
    local kib
    kib=$(awk -v name="$1:" '$1 == name { print $2; exit }' "$root/proc/meminfo")
    case $kib in
        '' | *[!0-9]*) die "$root/proc/meminfo has no number for $1: is this Linux?" ;;
    esac
    printf '%s' $((kib * 1024))
}

governor() {
    local file line all=""
    for file in "$root"/sys/devices/system/cpu/cpu[0-9]*/cpufreq/scaling_governor; do
        line=$(first_line "$file")
        [ -z "$line" ] || all="$all$line"$'\n'
    done
    # All the processors have one governor, unless something is wrong: then every one is named.
    printf '%s' "$all" | sort -u | paste -sd, -
}

# true or false, or null when the kernel does not say.
turbo() {
    case $(first_line "$root/sys/devices/system/cpu/intel_pstate/no_turbo") in
        0) echo true && return ;;
        1) echo false && return ;;
    esac
    case $(first_line "$root/sys/devices/system/cpu/cpufreq/boost") in
        1) echo true && return ;;
        0) echo false && return ;;
    esac
    echo null
}

# The drives, as JSON. A device without a "device" folder is made by the kernel, not a drive.
drives() {
    local dir name sectors model scheduler list='[]'
    for dir in "$root"/sys/block/*; do
        name=${dir##*/}
        case $name in
            loop* | ram* | zram* | dm-* | md* | sr* | fd* | nbd*) continue ;;
        esac
        [ -e "$dir/device" ] || continue
        # A hidden device is one path of a drive that is listed under its own name.
        [ "$(first_line "$dir/hidden")" != 1 ] || continue
        sectors=$(first_line "$dir/size")
        case $sectors in
            '' | 0 | *[!0-9]*) continue ;;
        esac
        model=$(trim "$(first_line "$dir/device/model")")
        scheduler=$(first_line "$dir/queue/scheduler")
        # "[none] mq-deadline": the one in use is in brackets.
        case $scheduler in
            *\[*\]*)
                scheduler=${scheduler#*\[}
                scheduler=${scheduler%%\]*}
                ;;
        esac
        # The size file counts sectors of 512 bytes, whatever the drive's own sectors are.
        list=$(jq -c --arg name "$name" --arg model "$model" --argjson bytes $((sectors * 512)) \
            --arg scheduler "$scheduler" \
            '. + [{name: $name, model: $model, bytes: $bytes, scheduler: $scheduler}]' \
            <<<"$list")
    done
    printf '%s' "$list"
}

# Mount options can hold addresses, user names and paths. Of the options that have a value, only
# those known to be numbers or plain words are kept.
safe_options() {
    printf '%s\n' "$1" | tr ',' '\n' | awk -F= '
        NF == 1 { print; next }
        $1 ~ /^(allocsize|barrier|commit|compress|data|discard|errors|logbsize|logbufs|stripe|sunit|swidth)$/ { print }
    ' | paste -sd, -
}

# Measures the drive and prints the "fio" object.
measure() {
    local probe=$1 size=0 want=$((4 * 1024 * 1024 * 1024))
    [ ! -f "$probe" ] || size=$(wc -c <"$probe")
    if [ "$size" -lt "$want" ]; then
        echo "facts: writing the 4 GiB probe file $probe" >&2
        # Written whole: a read of a part that was never written would not reach the drive.
        fio --name=probe --filename="$probe" --size=4G --rw=write --bs=1M --direct=1 \
            --ioengine=io_uring --fallocate=none --end_fsync=1 >&2 ||
            die "fio could not write $probe: see its message above; work_dir needs 4 GiB free and direct I/O"
    fi
    echo "facts: 60 seconds of random reads on $probe" >&2
    fio --name=qd1 --filename="$probe" --size=4G --rw=randread --bs=4k --iodepth=1 \
        --ioengine=io_uring --direct=1 --runtime=60 --time_based --percentile_list=50:99:99.9 \
        --output-format=json --output="$tmp_report" >&2 ||
        die "fio could not read $probe: see its message above; io_uring must not be disabled"
    jq -c --arg taken "$(date -u +%Y-%m-%dT%H:%M:%SZ)" '
        .jobs[0].read.clat_ns.percentile
        | {p50_us: (."50.000000" / 1000), p99_us: (."99.000000" / 1000),
           p999_us: (."99.900000" / 1000), taken_utc: $taken}' "$tmp_report" ||
        die "fio's report does not hold the percentiles 50, 99 and 99.9: check the version of fio"
}

with_fio=0
while [ "$#" -gt 0 ]; do
    case $1 in
        --fio) with_fio=1 ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            echo "facts: unknown argument $1: see --help" >&2
            exit 2
            ;;
    esac
    shift
done

[ -r "$toml" ] || die "$toml is missing: copy lab/machine/this-machine.example.toml to it and fill it in"
need jq
need lscpu
need findmnt
need systemd-detect-virt
[ "$with_fio" = 0 ] || need fio

label=$(toml_get "" label)
[ -n "$label" ] || die "label is empty in $toml: give this machine a name that is not its host name"
work_dir=$(toml_get "" work_dir)
[ -n "$work_dir" ] || die "work_dir is empty in $toml: name a folder on the lab drive"
case $work_dir in
    /*) ;;
    *) work_dir=$repo/$work_dir ;;
esac
[ -d "$work_dir" ] || die "work_dir $work_dir does not exist: run sudo lab/machine/setup.sh, or create it"

trap cleanup EXIT

lscpu_text=$(LC_ALL=C lscpu)
cpu_model=$(cpu_field "Model name")
[ "$cpu_model" != "-" ] || cpu_model=""
flags=" $(cpu_field Flags) "
simd=""
for flag in avx2 avx512f avx512vbmi; do
    case $flags in
        *" $flag "*) simd="$simd $flag" ;;
    esac
done
# One line for each thread that is running: its core and its socket.
topology=$(LC_ALL=C lscpu -p=CORE,SOCKET | grep -v '^#')
threads=$(printf '%s\n' "$topology" | wc -l | tr -d ' ')
cores=$(printf '%s\n' "$topology" | sort -u | wc -l | tr -d ' ')
sockets=$(printf '%s\n' "$topology" | cut -d, -f2 | sort -u | wc -l | tr -d ' ')

case $(first_line "$root/sys/devices/system/cpu/smt/active") in
    1) smt=true ;;
    0) smt=false ;;
    *) if [ "$threads" -gt "$cores" ]; then smt=true; else smt=false; fi ;;
esac

ram_bytes=$(mem_bytes MemTotal)
swap_bytes=$(mem_bytes SwapTotal)
kernel=$(uname -r)
distro=$(sed -n 's/^PRETTY_NAME=//p' "$root/etc/os-release" | tr -d "\"'")
# It exits with 1 when it finds no virtual machine, and prints "none".
virtualised=$(systemd-detect-virt || true)
[ -n "$virtualised" ] || die "systemd-detect-virt printed nothing: run it by hand and see why"
filesystem=$(findmnt -n -o FSTYPE --target "$work_dir") ||
    die "findmnt cannot say which file system holds $work_dir: check that the drive is mounted"
mount_options=$(safe_options "$(findmnt -n -o OPTIONS --target "$work_dir")")

fio_json=null
if [ "$with_fio" = 1 ]; then
    # Made here: measure runs in a shell of its own, whose files the trap would not know.
    tmp_report=$(mktemp "${TMPDIR:-/tmp}/lab-fio.XXXXXX")
    fio_json=$(measure "$work_dir/lab-fio-probe.dat")
fi

tmp_facts=$(mktemp "$here/.facts.XXXXXX")
# "label" is a word of jq's own, hence $name.
jq -n \
    --arg name "$label" \
    --arg cpu_model "$cpu_model" \
    --argjson sockets "$sockets" \
    --argjson cores "$cores" \
    --argjson threads "$threads" \
    --arg simd "$simd" \
    --argjson ram_bytes "$ram_bytes" \
    --argjson swap_bytes "$swap_bytes" \
    --arg kernel "$kernel" \
    --arg distro "$distro" \
    --arg virtualised "$virtualised" \
    --arg governor "$(governor)" \
    --argjson turbo "$(turbo)" \
    --argjson smt "$smt" \
    --argjson drives "$(drives)" \
    --arg filesystem "$filesystem" \
    --arg mount_options "$mount_options" \
    --argjson fio "$fio_json" \
    '{label: $name, cpu_model: $cpu_model, sockets: $sockets, cores: $cores, threads: $threads,
      simd: ($simd | split(" ") | map(select(length > 0))), ram_bytes: $ram_bytes,
      swap_bytes: $swap_bytes, kernel: $kernel, distro: $distro, virtualised: $virtualised,
      governor: $governor, turbo: $turbo, smt: $smt, drives: $drives, filesystem: $filesystem,
      mount_options: $mount_options, fio: $fio}' >"$tmp_facts"
chmod 644 "$tmp_facts"
mv -f "$tmp_facts" "$here/facts.json"
echo "facts: wrote $here/facts.json"
