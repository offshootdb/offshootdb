#!/usr/bin/env bash
# Downloads every approved dataset of lab/datasets into <datasets_dir>/<name>/, from the addresses
# in its manifest and no other, and checks it with `bench dataset verify`. A stop costs only what
# was not yet on disk. Keep it within bash 3.2: the tests also run on macOS.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
toml=${LAB_TOML:-$repo/lab/machine/this-machine.toml}

usage() {
    cat <<'EOF'
Usage: lab/window/datasets.sh

Downloads the files of every manifest lab/datasets/<name>.toml into <datasets_dir>/<name>/,
where datasets_dir is in lab/machine/this-machine.toml. A file that is already there with the
manifest's length and SHA-256 is kept; a half-downloaded one goes on where it stopped. Then it
runs `bench dataset verify <name>` for each.
EOF
}

die() {
    echo "datasets: $*" >&2
    exit 1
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

[ -f "$toml" ] || die "$toml is missing: the step setup makes it"
folder=$(sed -n 's/^datasets_dir *= *"\([^"]*\)".*/\1/p' "$toml")
case $folder in
    /*) ;;
    *) die "$toml has no datasets_dir that starts with /" ;;
esac

# One line "<url> <file> <bytes> <sha256>" for each [[files]] of a manifest.
files_of() {
    awk '
        function value(line) {
            sub(/^[^=]*=[ \t]*/, "", line)
            gsub(/"/, "", line)
            sub(/[ \t]*$/, "", line)
            return line
        }
        function flush() {
            if (in_files) print url, file, bytes, sha
            url = file = bytes = sha = ""
        }
        /^\[/ { flush(); in_files = ($0 ~ /^\[\[files\]\]/); next }
        in_files && /^url[ \t]*=/ { url = value($0) }
        in_files && /^file[ \t]*=/ { file = value($0) }
        in_files && /^bytes[ \t]*=/ { bytes = value($0) }
        in_files && /^sha256[ \t]*=/ { sha = value($0) }
        END { flush() }
    ' "$1"
}

size_of() { echo $(($(wc -c <"$1"))); }

sha_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1"
    else
        shasum -a 256 "$1"
    fi | awk '{ print $1 }'
}

# download <url> <file> <bytes> <sha256> <folder>
download() {
    local url=$1 file=$2 bytes=$3 sha=$4 target=$5/$2 part=$5/$2.part
    case $file in
        '' | */* | *..*) die "a manifest names the file \"$file\", which is not a plain name" ;;
    esac
    case $url in
        https://*) ;;
        *) die "the address of $file does not start with https://" ;;
    esac
    case $bytes in
        '' | *[!0-9]*) die "$file has no length in its manifest" ;;
    esac
    if [ -f "$target" ] && [ "$(size_of "$target")" = "$bytes" ] && [ "$(sha_of "$target")" = "$sha" ]; then
        echo "datasets: $file is there"
        return
    fi
    rm -f "$target"
    # More than the file holds cannot be the start of it.
    if [ -f "$part" ] && [ "$(size_of "$part")" -gt "$bytes" ]; then
        rm -f "$part"
    fi
    if [ ! -f "$part" ] || [ "$(size_of "$part")" != "$bytes" ]; then
        echo "datasets: downloading $file, $bytes bytes"
        curl -fsSL --retry 5 --retry-delay 10 --speed-limit 1000 --speed-time 120 -C - -o "$part" "$url" ||
            die "could not download $file: give start again, and it goes on where it stopped"
    fi
    mv "$part" "$target"
}

names=""
for manifest in "$repo"/lab/datasets/*.toml; do
    [ -f "$manifest" ] || die "lab/datasets has no manifest"
    name=$(basename "$manifest" .toml)
    case $name in
        '' | *[!a-z0-9-]*) die "$manifest: a dataset's name uses only a-z, 0-9 and -" ;;
    esac
    mkdir -p "$folder/$name"
    list=$(files_of "$manifest")
    [ -n "$list" ] || die "$manifest names no file"
    while read -r url file bytes sha; do
        download "$url" "$file" "$bytes" "$sha" "$folder/$name"
    done <<<"$list"
    names="$names $name"
done

for name in $names; do
    (cd "$repo" && cargo run --release -q -p bench -- dataset verify "$name") ||
        die "$name is not as its manifest says: delete the file it names, then give start again"
done
