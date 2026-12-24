#!/usr/bin/env bash
# Prepares a rented Ubuntu or Debian server for measured runs. It runs as root and is safe to run
# twice. It never formats, partitions or mounts a drive. README.md says how to undo it.
# The tests run its dry run on macOS too, so keep it within bash 3.2.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
toml=${LAB_TOML:-$here/this-machine.toml}
# The tests point this at a pretend machine. It only goes with --dry-run.
root=${LAB_ROOT:-}
dry=0
tmp_dir=""
tmp_file=""

# Root's own programs, in a folder that no user can write to.
lib=/usr/local/lib/lab
sudoers=/etc/sudoers.d/lab-drop-caches
# The signing key of the PostgreSQL project's apt repository, ACCC4CF8.
pg_key_url=https://www.postgresql.org/media/keys/ACCC4CF8.asc
pg_fingerprint=B97B0AFCAA1A47F044F244A07FCC7D46ACCC4CF8
pg_key=/etc/apt/keyrings/lab-pgdg.asc
pg_list=/etc/apt/sources.list.d/lab-pgdg.list

usage() {
    cat <<'EOF'
Usage: sudo lab/machine/setup.sh [--dry-run] [--help]

Prepares this Ubuntu or Debian server for measured runs, for the user who calls sudo:
installs the build tools and PostgreSQL 18, turns swap and the automatic apt timers off,
creates work_dir and datasets_dir, sets the performance governor and the "none" I/O
scheduler at every boot, lets the user drop the page cache, and keeps the user's manager
running. It never formats, partitions or mounts a drive: mount the lab drive first.

It reads work_dir, datasets_dir and turbo from lab/machine/this-machine.toml, or from the
file that LAB_TOML names (sudo LAB_TOML=... lab/machine/setup.sh).

  --dry-run   Print every action and every file it would write, and change nothing.
EOF
}

die() {
    echo "setup: $*" >&2
    exit 1
}

say() {
    echo "setup: $*"
}

cleanup() {
    [ -z "$tmp_file" ] || rm -f "$tmp_file"
    [ -z "$tmp_dir" ] || rm -rf "$tmp_dir"
}

# Prints a command, and runs it unless this is a dry run.
run() {
    echo "+ $*"
    [ "$dry" = 1 ] || "$@"
}

# put_file <path> <mode> [check...]: writes standard input to a file of root's, whole or not at
# all. With a check, the new file's path is added to it, and it must pass before the file counts.
put_file() {
    local path=$1 mode=$2
    shift 2
    if [ "$dry" = 1 ]; then
        echo "+ write $path (mode $mode)"
        sed 's/^/    | /'
        [ "$#" = 0 ] || echo "+ $* $path"
        return
    fi
    tmp_file=$(mktemp "$path.lab-XXXXXX")
    cat >"$tmp_file"
    chmod "$mode" "$tmp_file"
    if [ "$#" != 0 ]; then
        if ! "$@" "$tmp_file"; then
            rm -f "$tmp_file"
            die "$path did not pass \"$*\", so it was not written: see the message above"
        fi
    fi
    mv -f "$tmp_file" "$path"
    tmp_file=""
    echo "+ wrote $path"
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

os_field() {
    sed -n "s/^$1=//p" "$root/etc/os-release" | head -n 1 | tr -d "\"'"
}

# The full path of a folder that this-machine.toml names, refused when this script should not
# hand it to the lab user.
folder() {
    local key=$1 path
    path=$(toml_get "" "$key")
    [ -n "$path" ] || die "$key is empty in $toml: name a folder on the lab drive"
    case $path in
        /*) ;;
        *) path=$repo/$path ;;
    esac
    case $path/ in
        */../* | */./*) die "$key in $toml must not hold . or .. : write the folder's full path" ;;
    esac
    [ ! -L "$path" ] || die "$path is a symbolic link: give $key in $toml the real folder"
    if [ -e "$path" ]; then
        [ -d "$path" ] || die "$path exists and is not a folder: move it, or name another $key in $toml"
        # A folder with something in it is never taken from its owner.
        if [ -n "$(ls -A "$path")" ] && [ -z "$(find "$path" -maxdepth 0 -user "$user" 2>/dev/null)" ]; then
            die "$path is not empty and does not belong to $user: hand it over yourself (sudo chown $user $path), or name another $key in $toml"
        fi
    fi
    printf '%s' "$path"
}

# What lab-tune.service runs at every boot, and once when this script installs it. It is written
# into /usr/local/lib/lab/tune.sh as it stands here.
lab_tune() {
    local turbo=$1 root=${LAB_ROOT:-} file
    for file in "$root"/sys/devices/system/cpu/cpu[0-9]*/cpufreq/scaling_governor; do
        [ -e "$file" ] || continue
        echo performance >"$file"
    done
    for file in "$root"/sys/block/nvme*/queue/scheduler; do
        [ -e "$file" ] || continue
        echo none >"$file"
    done
    case $turbo in
        on | off) ;;
        *) return 0 ;;
    esac
    if [ -e "$root/sys/devices/system/cpu/intel_pstate/no_turbo" ]; then
        if [ "$turbo" = on ]; then echo 0; else echo 1; fi >"$root/sys/devices/system/cpu/intel_pstate/no_turbo"
    elif [ -e "$root/sys/devices/system/cpu/cpufreq/boost" ]; then
        if [ "$turbo" = on ]; then echo 1; else echo 0; fi >"$root/sys/devices/system/cpu/cpufreq/boost"
    else
        echo "lab-tune: turbo is \"$turbo\" and this kernel has no switch for it: write \"unset\" in this-machine.toml and run setup.sh again" >&2
        return 1
    fi
}

tune_script() {
    echo '#!/bin/bash'
    echo '# Written by lab/machine/setup.sh: run that again to change this file.'
    echo 'set -euo pipefail'
    declare -f lab_tune
    echo 'lab_tune "$@"'
}

unit_file() {
    cat <<EOF
[Unit]
Description=Lab tuning: performance governor, no I/O scheduler on NVMe drives, turbo as chosen

[Service]
Type=oneshot
ExecStart=$lib/tune.sh $turbo
RemainAfterExit=yes

[Install]
WantedBy=multi-user.target
EOF
}

apt_get() {
    # Another apt may hold the lock for a while on a new server.
    run apt-get -o DPkg::Lock::Timeout=600 "$@"
}

add_postgres_repository() {
    local known codename=$1 found
    known=$(grep -ls '^[^#]*apt\.postgresql\.org' "$root/etc/apt/sources.list" "$root"/etc/apt/sources.list.d/* |
        grep -v "${pg_list##*/}\$" | head -n 1 || true)
    if [ -n "$known" ]; then
        # A second entry for the same repository with another key would stop apt altogether.
        say "keeping the PostgreSQL project's repository that $known already names"
        return
    fi
    run install -d -m 0755 /etc/apt/keyrings
    if [ "$dry" = 1 ]; then
        echo "+ download $pg_key_url, check that its fingerprint is $pg_fingerprint, install it as $pg_key"
    else
        tmp_dir=$(mktemp -d)
        curl --fail --silent --show-error --location -o "$tmp_dir/key.asc" "$pg_key_url" ||
            die "the signing key could not be downloaded from $pg_key_url: check the network and run this again"
        found=$(GNUPGHOME=$tmp_dir gpg --batch --quiet --show-keys --with-colons "$tmp_dir/key.asc" |
            awk -F: '$1 == "fpr" { print $10; exit }')
        [ "$found" = "$pg_fingerprint" ] ||
            die "the key at $pg_key_url has the fingerprint $found, not $pg_fingerprint: stop, and find out why before trusting it"
        run install -m 0644 "$tmp_dir/key.asc" "$pg_key"
    fi
    echo "deb [signed-by=$pg_key] https://apt.postgresql.org/pub/repos/apt $codename-pgdg main" |
        put_file "$pg_list" 0644
}

while [ "$#" -gt 0 ]; do
    case $1 in
        --dry-run) dry=1 ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            echo "setup: unknown argument $1: see --help" >&2
            exit 2
            ;;
    esac
    shift
done

# Every refusal comes before the first change.
[ -r "$root/etc/os-release" ] || die "there is no /etc/os-release: this script sets up Ubuntu or Debian only"
distro=$(os_field ID)
case $distro in
    ubuntu | debian) ;;
    *) die "this is \"$distro\", not Ubuntu or Debian: install one of those on the server (contracts A12)" ;;
esac
codename=$(os_field VERSION_CODENAME)
case $codename in
    '' | *[!a-z]*) die "/etc/os-release gives no usable VERSION_CODENAME, so the PostgreSQL repository cannot be named" ;;
esac
if [ "$dry" = 0 ]; then
    [ "$(id -u)" -eq 0 ] || die "not root: run sudo lab/machine/setup.sh"
    [ -z "$root" ] || die "LAB_ROOT is for the tests and only goes with --dry-run: unset it"
fi

user=${SUDO_USER:-}
if [ -z "$user" ] && [ "$(id -u)" -ne 0 ]; then
    user=$(id -un)
fi
if [ -z "$user" ] || [ "$user" = root ]; then
    die "there is no lab user: run this with sudo from the account that will run the benchmarks, not from a root shell"
fi
case $user in
    *[!a-z0-9_.-]* | [!a-z_]*) die "the user name $user holds characters that this script does not put in a sudoers file" ;;
esac
if [ "$dry" = 0 ]; then
    id "$user" >/dev/null 2>&1 || die "there is no user $user: run this with sudo from an account that exists"
    group=$(id -gn "$user")
else
    group=$(id -gn "$user" 2>/dev/null || echo "$user")
fi

[ -r "$toml" ] || die "$toml is missing: copy lab/machine/this-machine.example.toml to it and fill it in"
work_dir=$(folder work_dir)
datasets_dir=$(folder datasets_dir)
turbo=$(toml_get "" turbo)
case $turbo in
    on | off | unset) ;;
    '') turbo="unset" ;;
    *) die "turbo is \"$turbo\" in $toml: write \"on\", \"off\" or \"unset\"" ;;
esac
[ -r "$here/drop-caches.sh" ] || die "$here/drop-caches.sh is missing: run this from a whole checkout"

trap cleanup EXIT
export DEBIAN_FRONTEND=noninteractive
[ "$dry" = 0 ] || say "dry run: nothing is changed"

# The timers go first, so that none starts an upgrade in the middle of this.
run systemctl disable --now apt-daily.timer apt-daily-upgrade.timer

apt_get update
release=$(uname -r)
if [ "$distro" = ubuntu ]; then
    tools="linux-tools-common linux-tools-$release"
    if [ "$dry" = 0 ] && ! apt-cache show "linux-tools-$release" >/dev/null 2>&1; then
        say "there is no linux-tools-$release, so cpupower comes from linux-tools-generic"
        tools="linux-tools-common linux-tools-generic"
    fi
else
    tools=linux-cpupower
fi
# shellcheck disable=SC2086 # The names in $tools are separate words.
apt_get install -y build-essential clang libclang-dev cmake pkg-config git jq fio nvme-cli \
    shellcheck curl ca-certificates gnupg $tools

add_postgres_repository "$codename"
apt_get update
apt_get install -y postgresql-18
# The benchmark starts its own server.
run systemctl disable --now postgresql.service
run systemctl stop 'postgresql@*.service'

run swapoff -a
if [ -r "$root/etc/fstab" ] &&
    awk '!/^[[:space:]]*#/ && $3 == "swap" { found = 1 } END { exit !found }' "$root/etc/fstab"; then
    # The first copy is the one worth keeping.
    [ -e "$root/etc/fstab.lab-backup" ] || run cp -p /etc/fstab /etc/fstab.lab-backup
    fstab=$(awk '!/^[[:space:]]*#/ && $3 == "swap" { print "# off for the lab (setup.sh): " $0; next } { print }' "$root/etc/fstab")
    printf '%s\n' "$fstab" | put_file /etc/fstab 0644
fi

run install -d -o "$user" -g "$group" "$work_dir"
run install -d -o "$user" -g "$group" "$datasets_dir"

# The sudoers rule names a root-owned copy. A rule that named the script in the repository would
# let any branch that changes the script become root.
run install -d -o root -g root -m 0755 "$lib"
run install -o root -g root -m 0755 "$here/drop-caches.sh" "$lib/drop-caches.sh"
echo "$user ALL=(root) NOPASSWD: $lib/drop-caches.sh \"\"" | put_file "$sudoers" 0440 visudo -c -f
run visudo -c

tune_script | put_file "$lib/tune.sh" 0755
unit_file | put_file /etc/systemd/system/lab-tune.service 0644
run systemctl daemon-reload
run systemctl enable lab-tune.service
run systemctl restart lab-tune.service

# For run-in-64m.sh, which needs the user's manager and no root.
run loginctl enable-linger "$user"

if [ "$dry" = 1 ]; then
    say "dry run: nothing was changed"
else
    say "done. Reboot, then run lab/machine/facts.sh --fio (lab/machine/README.md)"
fi
