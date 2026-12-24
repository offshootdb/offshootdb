#!/bin/bash
# Empties the page cache, so that the next reads of a run come from the drive. setup.sh installs a
# root-owned copy in /usr/local/lib/lab/, which the lab user may start with sudo.
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: drop-caches.sh [--help]

Writes what is still in memory to disk, then drops the page cache, dentries and inodes.
It needs root. On a machine that setup.sh prepared, the lab user runs:

    sudo -n /usr/local/lib/lab/drop-caches.sh
EOF
}

if [ "$#" -gt 0 ]; then
    case $1 in
        -h | --help)
            usage
            exit 0
            ;;
        *)
            echo "drop-caches: it takes no arguments: see --help" >&2
            exit 2
            ;;
    esac
fi
if [ "$(id -u)" -ne 0 ]; then
    echo "drop-caches: not root: run sudo -n /usr/local/lib/lab/drop-caches.sh, which setup.sh installs" >&2
    exit 1
fi

sync
if ! echo 3 >/proc/sys/vm/drop_caches; then
    echo "drop-caches: the kernel refused the write, as inside a container: run it on the machine itself" >&2
    exit 1
fi
