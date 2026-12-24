#!/usr/bin/env bash
# The first step on a window's server, as root: SSH sign-in by key only, a firewall that lets
# only SSH in, and the lab drive on /lab. It is the only script of a window that formats a drive,
# and it formats only a whole drive that is empty by every measure.
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: sudo -n lab/window/prepare.sh --lab-drive <device>
       sudo -n lab/window/prepare.sh --rehearsal

--lab-drive <device>  The empty drive for the lab, as in /dev/nvme1n1. It gets ext4 with the
                      label lab and is mounted at /lab with noatime. A drive that is mounted,
                      holds the system, is under 1.5 TB, or shows a partition, a file system or
                      any signature is refused. When that drive already has the label lab from an
                      earlier start, it is mounted and never formatted.
--rehearsal           Only make /lab with its folders. No drive, SSH or firewall is touched.

It is run through sudo by the lab user, whose SSH key must be in authorized_keys first.
EOF
}

die() {
    echo "prepare: $*" >&2
    exit 1
}

# The tests point this at a pretend machine.
root=${LAB_ROOT:-}
mount_point=$root/lab

# Makes /lab/work and /lab/datasets, owned by the lab user.
make_folders() {
    mkdir -p "$mount_point/work" "$mount_point/datasets"
    chown "$user" "$mount_point" "$mount_point/work" "$mount_point/datasets"
}

# sign_in_by_key: passwords off, after checking that the lab user can still get in.
sign_in_by_key() {
    local home settings
    home=$(getent passwd "$user" | cut -d : -f 6)
    [ -n "$home" ] || die "no home folder is known for $user"
    [ -s "$root$home/.ssh/authorized_keys" ] ||
        die "$home/.ssh/authorized_keys is empty: add your key with ssh-copy-id first, or turning passwords off would lock you out"
    mkdir -p "$root/etc/ssh/sshd_config.d"
    # sshd keeps the first value it reads, so this file is read before the others.
    cat >"$root/etc/ssh/sshd_config.d/00-lab.conf" <<'EOF'
# Written by lab/window/prepare.sh: sign-in by key only.
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin prohibit-password
EOF
    sshd -t || die "sshd does not take its configuration: read what it says above"
    systemctl reload-or-restart ssh || die "could not reload sshd: systemctl status ssh says why"
    settings=$(sshd -T)
    grep -qx 'passwordauthentication no' <<<"$settings" ||
        die "sshd still takes passwords: another file below /etc/ssh sets that before 00-lab.conf"
    ssh_ports=$(awk '$1 == "port" { print $2 }' <<<"$settings")
    [ -n "$ssh_ports" ] || die "sshd names no port, so the firewall is left as it is"
}

only_ssh_in() {
    local port
    command -v ufw >/dev/null 2>&1 || apt-get install -y -q ufw
    ufw --force reset >/dev/null
    ufw default deny incoming >/dev/null
    ufw default allow outgoing >/dev/null
    for port in $ssh_ports; do
        ufw allow "$port/tcp" >/dev/null
    done
    ufw --force enable >/dev/null
}

# The name of the device itself, behind a link such as /dev/disk/by-id/...
device_name() {
    basename "$(readlink -f "$root$1")"
}

# Fails unless the drive is a whole, empty drive of 1.5 TB or more that does not hold the system.
refuse_unless_empty() {
    local type source target names size found code=0
    type=$(lsblk -dnbo TYPE "$drive") || die "lsblk cannot read $drive"
    [ "$type" = disk ] || die "$drive is a $type, not a whole drive: name the drive itself"
    for target in / /boot /boot/efi; do
        source=$(findmnt -no SOURCE "$target" || true)
        [ -n "$source" ] || continue
        # The device of that folder, and every device it lies on.
        names=$(lsblk -nsro NAME "${source%%\[*}") || die "lsblk cannot say what $source lies on"
        ! grep -qxF "$(device_name "$drive")" <<<"$names" || die "$drive holds the system, at $target: name the other drive"
    done
    found=$(lsblk -nro MOUNTPOINT "$drive") || die "lsblk cannot read $drive"
    [ -z "$(tr -d '[:space:]' <<<"$found")" ] || die "$drive is mounted: unmount it, or name the other drive"
    size=$(lsblk -dnbo SIZE "$drive") || die "lsblk cannot read $drive"
    [ "$size" -ge 1500000000000 ] || die "$drive holds $size bytes: the lab drive needs 1.5 TB"
    names=$(lsblk -nro NAME "$drive") || die "lsblk cannot read $drive"
    [ "$(grep -c . <<<"$names")" = 1 ] || die "$drive has partitions: it is not empty"
    found=$(blkid -p "$drive" 2>&1) || code=$?
    # blkid ends with 2 when it finds nothing at all.
    if [ "$code" != 2 ] || [ -n "$found" ]; then
        die "blkid finds something on $drive, or cannot read it: ${found:-exit $code}"
    fi
    found=$(wipefs --no-act "$drive") || die "wipefs cannot read $drive"
    [ -z "$found" ] || die "wipefs finds signatures on $drive: it is not empty"
}

mount_lab() {
    local source options
    mkdir -p "$mount_point"
    if ! grep -qE '^LABEL=lab[[:space:]]' "$root/etc/fstab"; then
        echo 'LABEL=lab /lab ext4 noatime,nofail 0 2' >>"$root/etc/fstab"
        systemctl daemon-reload
    fi
    source=$(findmnt -no SOURCE /lab || true)
    if [ -z "$source" ]; then
        mount /lab || die "could not mount /lab: dmesg says why"
        source=$(findmnt -no SOURCE /lab || true)
    fi
    [ "$(device_name "$source")" = "$(device_name "$drive")" ] ||
        die "/lab holds $source, not $drive: unmount it and give start again"
    options=$(findmnt -no OPTIONS /lab)
    case ,$options, in
        *,noatime,*) ;;
        *) die "/lab is mounted without noatime: take any other line for /lab out of /etc/fstab" ;;
    esac
    make_folders
}

drive=""
rehearsal=false
while [ "$#" -gt 0 ]; do
    case $1 in
        --lab-drive)
            [ "$#" -ge 2 ] || die "--lab-drive needs a device"
            drive=$2
            shift 2
            ;;
        --rehearsal)
            rehearsal=true
            shift
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            usage >&2
            exit 2
            ;;
    esac
done

if [ -n "$root" ]; then
    [ "$(id -u)" != 0 ] || die "LAB_ROOT is for the tests, and is refused as root"
else
    [ "$(id -u)" = 0 ] || die "it needs root: sudo -n lab/window/prepare.sh"
fi
user=${SUDO_USER:-}
if [ -z "$user" ] || [ "$user" = root ]; then
    die "run it through sudo from the lab user, not as root itself"
fi

if [ "$rehearsal" = true ]; then
    make_folders
    echo "prepare: a rehearsal, so no drive is formatted or mounted, and sshd and the firewall stay as they are"
    exit 0
fi

case $drive in
    /dev/*) ;;
    *)
        usage >&2
        die "name the lab drive: --lab-drive /dev/..."
        ;;
esac
[ -e "$root$drive" ] || die "there is no $drive: lsblk lists the drives"

ssh_ports=""
sign_in_by_key
only_ssh_in

labelled=$(blkid -L lab || true)
if [ -n "$labelled" ]; then
    [ "$(device_name "$labelled")" = "$(device_name "$drive")" ] ||
        die "$labelled has the label lab, not $drive: give --lab-drive $labelled if it is the lab drive of an earlier start, else look at it by hand"
    echo "prepare: $drive has the label lab from an earlier start: it is mounted, not formatted"
else
    refuse_unless_empty
    echo "prepare: formatting $drive, which is empty"
    mkfs.ext4 -q -m 0 -L lab "$drive" </dev/null
fi
mount_lab
echo "prepare: done: sign-in by key only, SSH the one open port, $drive on /lab"
