#!/usr/bin/env bash
# Checks that this is the CPU server of contracts A12, measures the lab drive with fio, fills
# lab/machine/this-machine.toml from the template and writes evidence/machine.md. A miss fails.
# Keep it within bash 3.2: the tests also run on macOS.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
# The tests point this at a pretend machine.
root=${LAB_ROOT:-}
mount_point=${LAB_MOUNT:-/lab}
toml=${LAB_TOML:-$repo/lab/machine/this-machine.toml}
evidence=${LAB_EVIDENCE:-$repo/lab/machine}
misses=""
rehearsal=false

usage() {
    cat <<'EOF'
Usage: lab/window/check-machine.sh [--rehearsal]

A lab machine is x86_64, not virtual, with 8 physical cores or more, AVX2, 64 GB of RAM, two
NVMe drives of which the one on /lab holds 1.5 TB, Linux 6.1 or newer, cgroup2 and io_uring, and
drives without a SMART critical warning or media error. Its lab drive reads 4 KB at queue depth 1
with a p99 of 400 microseconds or less.

It then runs fio on /lab for about 16 minutes: a 200 GB file, 4 KB random reads at queue depth 1
for 300 seconds, 70% reads at queue depth 16 for 300 seconds, and 4 KB writes each followed by
fdatasync for 60 seconds. It deletes the files.

--rehearsal  Small files and short runs; a miss is listed and does not fail.
EOF
}

die() {
    echo "check-machine: $*" >&2
    exit 1
}

miss() {
    echo "check-machine: MISS: $1"
    misses="$misses- $1
"
}

case ${1:-} in
    '') ;;
    --rehearsal) rehearsal=true ;;
    -h | --help)
        usage
        exit 0
        ;;
    *)
        usage >&2
        exit 2
        ;;
esac

for tool in fio jq lscpu lsblk findmnt; do
    command -v "$tool" >/dev/null 2>&1 || die "$tool is missing: run sudo lab/machine/setup.sh"
done
[ -d "$mount_point" ] || die "$mount_point is not there: the step prepare makes it"
mkdir -p "$evidence"

# ---------------------------------------------------------------------------------------------
# What the machine is.

arch=$(uname -m)
cpu_model=$(lscpu | sed -n 's/^ *Model name: *//p' | head -n 1)
cores=$(($(lscpu -p=CORE,SOCKET | grep -v '^#' | sort -u | wc -l)))
threads=$(nproc --all)
simd=$({ grep -o -w -E 'avx2|avx512f|avx512vbmi' "$root/proc/cpuinfo" || true; } | sort -u)
memory_kb=$(awk '/^MemTotal:/ { print $2 }' "$root/proc/meminfo")
kernel=$(uname -r)
distro=$(sed -n 's/^PRETTY_NAME="\(.*\)"$/\1/p' "$root/etc/os-release")
virtualised=$(systemd-detect-virt || true)
cgroup=$(stat -fc %T "$root/sys/fs/cgroup" || true)
io_uring=$(cat "$root/proc/sys/kernel/io_uring_disabled" 2>/dev/null || echo 0)
drives=$(lsblk -dnro NAME,TYPE | awk '$2 == "disk" && $1 ~ /^nvme/ { print $1 }')

[ "$arch" = x86_64 ] || miss "the processor is $arch, not x86_64"
[ "$virtualised" = none ] || miss "it is a virtual machine ($virtualised)"
[ "$cores" -ge 8 ] || miss "$cores physical cores, under 8"
grep -qx avx2 <<<"$simd" || miss "the processor has no AVX2"
[ $((memory_kb * 1024)) -ge 64000000000 ] || miss "$((memory_kb * 1024 / 1000000000)) GB of RAM, under 64 GB"
major=${kernel%%.*}
minor=${kernel#*.}
minor=${minor%%[!0-9]*}
[ "$major" -gt 6 ] || { [ "$major" -eq 6 ] && [ "$minor" -ge 1 ]; } || miss "Linux $kernel, older than 6.1"
[ "$cgroup" = cgroup2fs ] || miss "/sys/fs/cgroup is $cgroup, not cgroup2fs"
[ "$io_uring" = 0 ] || miss "io_uring is disabled: /proc/sys/kernel/io_uring_disabled is $io_uring"
[ "$(grep -c . <<<"$drives")" -ge 2 ] || miss "$(grep -c . <<<"$drives" || true) NVMe drives, under 2"

# The drive that holds a folder, without its partition.
drive_of() {
    local source
    source=$(findmnt -no SOURCE -T "$1")
    lsblk -nsro NAME,TYPE "${source%%\[*}" | awk '$2 == "disk" { print "/dev/" $1; exit }'
}

system_drive=$(drive_of /)
lab_drive=$(drive_of "$mount_point")
lab_filesystem=$(findmnt -no FSTYPE -T "$mount_point")
lab_options=$(findmnt -no OPTIONS -T "$mount_point")
lab_bytes=$(lsblk -dnbo SIZE "$lab_drive")
case $lab_drive in
    /dev/nvme*) ;;
    *) miss "the lab drive $lab_drive is not an NVMe drive" ;;
esac
[ "$lab_drive" != "$system_drive" ] || miss "$mount_point is on the system drive, not on a drive of its own"
[ "$lab_bytes" -ge 1500000000000 ] || miss "the lab drive holds $((lab_bytes / 1000000000)) GB, under 1.5 TB"

smart=""
for drive in $drives; do
    if ! log=$(sudo -n nvme smart-log -o json "/dev/$drive" 2>/dev/null); then
        miss "the SMART data of /dev/$drive cannot be read"
        continue
    fi
    warning=$(jq -r '.critical_warning | if type == "object" then .value else . end' <<<"$log")
    errors=$(jq -r '.media_errors | tostring' <<<"$log")
    smart="$smart| /dev/$drive | $warning | $errors |
"
    [ "$warning" = 0 ] || miss "/dev/$drive has the SMART critical warning $warning"
    [ "$errors" = 0 ] || miss "/dev/$drive has $errors media errors"
done

# ---------------------------------------------------------------------------------------------
# What the lab drive does by itself. About 16 minutes, so only on a machine that passed so far.

report() {
    {
        echo "# The machine of this window"
        echo
        echo "| Found | |"
        echo "|---|---|"
        echo "| Processor | $arch, $cpu_model, $cores cores, $threads threads |"
        echo "| SIMD | $(tr '\n' ' ' <<<"$simd") |"
        echo "| RAM | $((memory_kb * 1024 / 1000000000)) GB |"
        echo "| System | $distro, Linux $kernel, virtual: $virtualised |"
        echo "| Lab drive | $lab_drive, $lab_filesystem, $lab_options |"
        echo "| System drive | $system_drive |"
        echo
        echo "## Drives"
        echo
        echo '```'
        lsblk -d -o NAME,MODEL,SIZE
        echo '```'
        if [ -n "$smart" ]; then
            echo
            echo "| Drive | SMART critical warning | Media errors |"
            echo "|---|---|---|"
            printf '%s' "$smart"
        fi
        echo
        echo "## fio"
        echo
        if [ -n "$fio_table" ]; then
            echo '```'
            printf '%s' "$fio_commands"
            echo '```'
            echo
            echo "| Measured | Microseconds |"
            echo "|---|---|"
            printf '%s' "$fio_table"
        else
            echo "Not run."
        fi
        echo
        echo "## Misses"
        echo
        printf '%s' "${misses:-None.
}"
    } >"$evidence/machine.md"
}

fio_commands=""
fio_table=""
if [ -n "$misses" ] && [ "$rehearsal" = false ]; then
    report
    die "this is not the machine of contracts A12: see the misses above and in $evidence/machine.md. Delete it and rent one that fits"
fi

if [ "$rehearsal" = true ]; then
    size=256M runtime=5 sync_size=64M sync_runtime=5
else
    size=200G runtime=300 sync_size=4G sync_runtime=60
fi
file=$mount_point/work/fio.dat
sync_file=$mount_point/work/sync.dat
trap 'rm -f "$file" "$sync_file"' EXIT

# measure <name> <fio arguments>: runs fio and keeps its JSON in the evidence.
measure() {
    local name=$1
    shift
    echo "check-machine: fio $name"
    fio_commands="$fio_commands\$ fio --name=$name $*
"
    fio --name="$name" "$@" --output-format=json --output="$evidence/fio-$name.json" ||
        die "fio $name failed: read what it says above"
}

# microseconds <name> <path to the percentiles> <percentile>
microseconds() {
    jq -r --arg p "$3" ".jobs[0].$2.percentile[\$p] / 1000 | round" "$evidence/fio-$1.json"
}

reads="--filename=$file --size=$size --bs=4k --ioengine=io_uring --direct=1 --runtime=$runtime --time_based --percentile_list=50:99:99.9"
# Written once, so that the reads hit blocks that hold data.
measure fill --filename="$file" --size="$size" --rw=write --bs=1M --iodepth=16 --ioengine=io_uring --direct=1
# shellcheck disable=SC2086 # Separate arguments, without spaces in any.
measure qd1 $reads --rw=randread --iodepth=1
# shellcheck disable=SC2086
measure mixed $reads --rw=randrw --rwmixread=70 --iodepth=16
measure sync --filename="$sync_file" --size="$sync_size" --rw=write --bs=4k --fdatasync=1 --ioengine=psync \
    --runtime="$sync_runtime" --time_based

p50=$(microseconds qd1 read.clat_ns 50.000000)
p99=$(microseconds qd1 read.clat_ns 99.000000)
p999=$(microseconds qd1 read.clat_ns 99.900000)
mixed_p99=$(microseconds mixed read.clat_ns 99.000000)
sync_p99=$(microseconds sync sync.lat_ns 99.000000)
fio_table="| Read, queue depth 1, p50 | $p50 |
| Read, queue depth 1, p99 | $p99 |
| Read, queue depth 1, p99.9 | $p999 |
| Read while also written, queue depth 16, p99 | $mixed_p99 |
| Sync after a 4 KB write, p99 | $sync_p99 |
"
[ "$p99" -le 400 ] || miss "the queue depth 1 p99 of the lab drive is $p99 microseconds, above 400"

# ---------------------------------------------------------------------------------------------
# this-machine.toml, filled from the template. turbo is the owner's choice and is kept.

turbo=""
[ ! -f "$toml" ] || turbo=$(sed -n 's/^turbo *= *"\([^"]*\)".*/\1/p' "$toml")
ram_bytes=$({ lsmem --summary=only -b 2>/dev/null || true; } | awk '/^Total online memory:/ { print $NF }')
[ -n "$ram_bytes" ] || ram_bytes=$((memory_kb * 1024))
simd_list=$(sed -n 's/.*/"&"/p' <<<"$simd" | grep -v '^""$' | paste -s -d , - | sed 's/,/, /g' || true)

# set_key <key> <TOML value>: replaces the line of that key in the new file.
set_key() {
    local value
    value=$(printf '%s' "$2" | sed 's/[&|\\]/\\&/g')
    sed "s|^$1 = .*|$1 = $value|" "$toml.new" >"$toml.tmp"
    mv "$toml.tmp" "$toml.new"
}

# A TOML string without the characters that would end it.
quoted() {
    printf '"%s"' "$(printf '%s' "$1" | sed 's/["\\]//g')"
}

cp "$repo/lab/machine/this-machine.example.toml" "$toml.new"
set_key label "$(quoted lab-1)"
set_key arch "$(quoted "$arch")"
set_key cpu_model "$(quoted "$cpu_model")"
set_key cores "$cores"
set_key threads "$threads"
set_key simd "[$simd_list]"
set_key ram_gb "$((ram_bytes / 1073741824))"
set_key virtualised "$(quoted "$virtualised")"
set_key distro "$(quoted "$distro")"
set_key kernel "$(quoted "$kernel")"
set_key system_drive "$(quoted "$system_drive")"
set_key lab_drive "$(quoted "$lab_drive")"
set_key lab_filesystem "$(quoted "$lab_filesystem")"
set_key lab_mount_options "$(quoted "$lab_options")"
set_key power_loss_protection "$(quoted unknown)"
set_key turbo "$(quoted "${turbo:-unset}")"
set_key work_dir "$(quoted "$mount_point/work")"
set_key datasets_dir "$(quoted "$mount_point/datasets")"
set_key randread_qd1_p50_us "$p50"
set_key randread_qd1_p99_us "$p99"
set_key randread_qd1_p999_us "$p999"
set_key mixed_read_p99_us "$mixed_p99"
set_key sync_p99_us "$sync_p99"
mv "$toml.new" "$toml"

report
if [ -n "$misses" ] && [ "$rehearsal" = false ]; then
    die "this machine misses what a lab machine needs: see the misses above and in $evidence/machine.md"
fi
[ "$rehearsal" = false ] || echo "check-machine: a rehearsal: the misses above are listed and do not fail"
echo "check-machine: done; the report is $evidence/machine.md"
