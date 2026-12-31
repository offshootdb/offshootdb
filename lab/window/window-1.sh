#!/usr/bin/env bash
# Window 1, for Gate 1 (contracts A12): the list of its steps, each with its command, the small
# command of a rehearsal and its result files, and what the longer commands do. kit.sh runs the
# owner's side and server.sh the server's. Start with --help.
#
# The commands run in the frozen commit's checkout, with LAB_EVIDENCE, LAB_WORK and the other
# LAB_ variables that server.sh sets. Keep this file within bash 3.2.
#
# Functions are called by name, from window_steps, server.sh and kit.sh. The $LAB_DRIVE in a
# step is expanded when the step runs.
# shellcheck disable=SC2329,SC2317,SC2016,SC2034
set -euo pipefail

# No step of this window compares against an older commit.
WINDOW_USES_WITH=no

# The flags of every build that measures. Where the microcode against Gather Data Sampling makes gather
# instructions slow, the compiler is told to use none, as Parquet is faster without them there.
w1_flags() {
    local file=${LAB_ROOT:-}/sys/devices/system/cpu/vulnerabilities/gather_data_sampling
    local flags="-C target-cpu=native"
    if grep -qs '^Mitigation' "$file"; then
        flags="$flags -C target-feature=+prefer-no-gather"
    fi
    echo "$flags"
}
NATIVE="RUSTFLAGS=\"$(w1_flags)\""

window_steps() {
    local lab="$NATIVE KEEP_WORK=1 cargo xtask lab"

    step prepare flags=first,machine \
        run='sudo -n lab/window/prepare.sh --lab-drive "$LAB_DRIVE"' \
        small='sudo -n lab/window/prepare.sh --rehearsal'
    step setup flags=machine,reboot run=w1_setup small=w1_setup
    step check-machine flags=machine results=evidence/machine.md \
        run=lab/window/check-machine.sh small='lab/window/check-machine.sh --rehearsal'
    step datasets flags=machine run=lab/window/datasets.sh small=lab/window/datasets.sh
    step build \
        run="$NATIVE cargo build --release -p bench --features rivals" \
        small="CARGO_BUILD_JOBS=2 $NATIVE cargo build --release -p bench --features rivals"
    step facts results=evidence/facts.json run=w1_facts small=w1_facts
    step refusal results=evidence/gate1-refusal.txt run=w1_refusal small=w1_refusal
    laptop fingerprints-owner run=w1_fingerprints_owner small=w1_fingerprints_owner
    step fingerprints results='evidence/fingerprints*.txt' run=w1_fingerprints small=w1_fingerprints
    step baseline flags=measuring,gate,run results='results/baseline/*.json' \
        run="$lab baseline" \
        small="$lab baseline --scale 100000 --rehearsal"
    step by-hand flags=gate after=baseline results=evidence/by-hand.md run=w1_by_hand small=w1_by_hand
    step gate1-questions flags=measuring,gate,run results='results/gate1-questions/*.json' \
        run="$lab gate1-questions" \
        small="$lab gate1-questions --scale 10 --rehearsal"
    hold rivals flags=gate after=baseline \
        about="the rivals' versions and settings in lab/rivals/ and the baseline results (M02-S7). gate1 runs after a yes"
    step gate1 flags=measuring,gate,run results='results/gate1/*.json' \
        run="$lab gate1" \
        small="$lab gate1 --scale 10 --rehearsal"
    step taxi-parquet flags=gate after=baseline results=evidence/by-hand.md run=w1_taxi small=w1_taxi
    step judge flags=gate after=gate1 results='evidence/report.md evidence/judge.txt' \
        run=w1_judge small=w1_judge
}

# bench with the rivals, built as the build step built it.
w1_bench() {
    RUSTFLAGS=$(w1_flags) cargo run --release -q -p bench --features rivals -- "$@"
}

# What setup.sh does not install: Rust, sqlite3 and DuckDB's command line.
w1_setup() {
    local toml=lab/machine/this-machine.toml tools=$LAB_BASE/tools channel arch sum
    # setup.sh reads the folders from it. check-machine fills in what the machine is.
    [ -f "$toml" ] || cp lab/machine/this-machine.example.toml "$toml"
    sudo -n lab/machine/setup.sh

    command -v cargo >/dev/null 2>&1 || sudo -n apt-get install -y -q rustup
    channel=$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)
    rustup toolchain install "$channel" --profile minimal
    command -v sqlite3 >/dev/null 2>&1 || sudo -n apt-get install -y -q sqlite3

    # DuckDB v2.0.1 is the version the rivals are built with (crate duckdb 1.20001.0).
    case $(uname -m) in
        x86_64) arch=amd64 sum=b676268be4d39e4e41a904442c9796c9914e645cc085c7505f048f2c992b5eca ;;
        aarch64 | arm64) arch=arm64 sum=84e37891fcc45c887e30220f51a4914995cd8174139e87f8efd311ac83c956a7 ;;
        *) lab_die "there is no DuckDB command line for $(uname -m): run the window on x86_64" ;;
    esac
    mkdir -p "$tools"
    if [ ! -x "$tools/duckdb" ] || ! "$tools/duckdb" --version | grep -q '^v2\.0\.1 '; then
        curl -fsSL --retry 5 --speed-limit 1000 --speed-time 120 -o "$tools/duckdb.tar.gz" \
            "https://github.com/duckdb/duckdb/releases/download/v2.0.1/duckdb-cli-linux-$arch.tar.gz"
        [ "$(lab_sha256 "$tools/duckdb.tar.gz")" = "$sum" ] ||
            lab_die "$tools/duckdb.tar.gz is not the file this script was written for: delete it and give start again"
        tar -xzf "$tools/duckdb.tar.gz" -C "$tools" duckdb
        rm "$tools/duckdb.tar.gz"
    fi
}

w1_facts() {
    lab/machine/facts.sh --fio
    cp lab/machine/facts.json "$LAB_EVIDENCE/facts.json"
}

# Fails unless bench at this commit has the run of that name.
w1_has_run() {
    local list
    list=$(w1_bench list)
    grep -Eq "^$1([[:space:]]|\$)" <<<"$list" ||
        lab_die "bench has no run $1 at this commit: M04-S1 to M04-S4 add it, so window 1 cannot pass here"
}

# gate1 built without RUSTFLAGS must refuse to run: without them our kernels do not use AVX2.
w1_refusal() {
    local out=$LAB_EVIDENCE/gate1-refusal.txt code=0 flag=""
    w1_has_run gate1
    if ! grep -qw avx2 "${LAB_ROOT:-}/proc/cpuinfo"; then
        [ "$LAB_MODE" = rehearsal ] || lab_die "this processor has no AVX2: it is no lab machine"
        echo "rehearsal: this processor has no AVX2, so there is nothing for gate1 to refuse" | tee "$out"
        return 0
    fi
    [ "$LAB_MODE" != rehearsal ] || flag=--rehearsal
    env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR="$LAB_BASE/target-plain" \
        cargo run --release -q -p bench --features rivals -- run gate1 --scale 10 ${flag:+"$flag"} \
        >"$out" 2>&1 || code=$?
    cat "$out"
    [ "$code" != 0 ] || lab_die "gate1 built without RUSTFLAGS ran instead of refusing: no gate1 of this commit can be trusted"
    grep -qF 'RUSTFLAGS="-C target-cpu=native"' "$out" ||
        lab_die "gate1 failed for another reason than the missing RUSTFLAGS: read $out"
}

# w1_fingerprints_into <file>: the fingerprints of the four examples of this checkout.
w1_fingerprints_into() {
    local dataset
    : >"$1"
    for dataset in chat toolcalls orders events; do
        echo "== $dataset" >>"$1"
        cargo run -q -p datagen --example show -- "$dataset" --seed 1 --rows 0 >>"$1"
    done
}

# On the owner's computer. kit.sh sends what lands in LAB_OUT to the server.
w1_fingerprints_owner() {
    w1_fingerprints_into "$LAB_OUT/fingerprints-owner.txt"
}

w1_fingerprints() {
    local theirs=$LAB_INBOX/fingerprints-owner.txt mine=$LAB_EVIDENCE/fingerprints.txt
    [ -s "$theirs" ] || lab_die "the owner's fingerprints have not arrived: give start on the owner's computer again"
    cp "$theirs" "$LAB_EVIDENCE/fingerprints-owner.txt"
    w1_fingerprints_into "$mine"
    diff "$theirs" "$mine" ||
        lab_die "the examples differ between the owner's computer (<) and this machine (>): a generator does not make the same rows on both, so look at that before any measuring"
}

# The result files of the last good run of a step, by the ledger, as paths in this checkout.
w1_latest_results() {
    jq -R -c 'fromjson? // empty' "$LAB_LEDGER" |
        jq -r -s --arg step "$1" --arg c "$LAB_COMMIT" '
            [.[] | select(.type == "step" and .step == $step and .commit == $c and .exit == 0)]
            | last | .results // {} | keys[] | select(startswith("results/")) | "lab/" + .'
}

# w1_count <rows expected> <command...>: writes the command and its answer, and compares.
w1_count() {
    local rows=$1 out=$LAB_EVIDENCE/by-hand.md count word line=""
    shift
    count=$("$@")
    # So that the command can be pasted into a shell. The queries hold no " $ ` or \.
    for word in "$@"; do
        case $word in
            *' '*) line="$line \"$word\"" ;;
            *) line="$line $word" ;;
        esac
    done
    printf '\n```\n$ %s\n%s\n```\n' "${line# }" "$count" >>"$out"
    [ "$count" = "$rows" ] ||
        lab_die "a rival holds $count rows where the result names $rows: read $out"
}

# The row counts and folder sizes that baseline reports, taken again by other programs.
w1_by_hand() {
    local out=$LAB_EVIDENCE/by-hand.md work=$LAB_WORK/baseline result rows dir
    result=$(w1_latest_results baseline | head -n 1)
    [ -n "$result" ] || lab_die "the ledger names no result of baseline: read $LAB_LEDGER"
    [ -d "$work" ] ||
        lab_die "$work is not there, so baseline kept no work folders: repeat it with again baseline"
    rows=$(jq -r .dataset.rows "$result")
    {
        echo "# By hand"
        echo
        echo "Each rival's rows, counted by its own command line or DuckDB's, and each work folder's"
        echo "bytes by du. The result, $result, names $rows rows."
        echo "PostgreSQL keeps its own logs and catalogs in its folder, so du shows more than its size."
    } >"$out"
    for dir in "$work"/sqlite-run*; do
        w1_count "$rows" sqlite3 -readonly "$dir/data.sqlite" 'SELECT count(*) FROM t;'
    done
    for dir in "$work"/duckdb-run*; do
        w1_count "$rows" duckdb -readonly -csv -noheader "$dir/data.duckdb" -c 'SELECT count(*) FROM t;'
    done
    for dir in "$work"/parquet-run*; do
        w1_count "$rows" duckdb -csv -noheader -c "SELECT count(*) FROM read_parquet('$dir/data.parquet');"
    done
    printf '\n```\n$ du -sb %s/*\n%s\n```\n' "$work" "$(du -sb "$work"/*)" >>"$out"
}

# The taxi data as one Parquet file written by DuckDB's own command line: a size that no code of
# ours had a part in. Run again, it replaces its own lines at the end of by-hand.md.
w1_taxi() {
    local manifest=lab/datasets/nyc-yellow-taxi.toml note=$LAB_EVIDENCE/by-hand.md
    local heading="## The taxi data as Parquet, by DuckDB" dir out list="" file size sql
    dir=$(sed -n 's/^datasets_dir *= *"\([^"]*\)".*/\1/p' lab/machine/this-machine.toml)/nyc-yellow-taxi
    while IFS= read -r file; do
        list="$list${list:+, }'$dir/$file'"
    done < <(sed -n 's/^file = "\([^"]*\)"$/\1/p' "$manifest")
    [ -n "$list" ] || lab_die "$manifest names no file"
    out=$LAB_WORK/taxi-by-hand.parquet
    sql="COPY (SELECT * FROM read_parquet([$list])) TO '$out' (FORMAT parquet, COMPRESSION zstd, COMPRESSION_LEVEL 3);"
    rm -f "$out"
    duckdb -c "$sql"
    size=$(($(wc -c <"$out")))
    [ -f "$note" ] || lab_die "$note is not there: the step by-hand makes it"
    sed "/^$heading\$/,\$d" "$note" >"$note.new"
    # shellcheck disable=SC2016 # The dollar sign is the prompt before the command.
    printf '%s\n\n```\n$ duckdb -c "%s"\n```\n\n%s bytes, zstd level 3.\n' "$heading" "$sql" "$size" >>"$note.new"
    mv "$note.new" "$note"
}

# The report and the verdict on the files of the last gate1. A verdict that fails is an answer,
# not a broken step. In a rehearsal it has to say that the result does not count.
w1_judge() {
    local files code=0 verdict=$LAB_EVIDENCE/judge.txt
    files=$(w1_latest_results gate1)
    [ -n "$files" ] || lab_die "the ledger names no result of gate1: read $LAB_LEDGER"
    # shellcheck disable=SC2086 # The names are our own and hold no space.
    w1_bench report $files >"$LAB_EVIDENCE/report.md"
    # shellcheck disable=SC2086
    w1_bench judge gate1 $files >"$verdict" || code=$?
    cat "$verdict"
    case $code in
        0 | 3) ;;
        *) lab_die "bench judge gate1 ended with exit $code: read $verdict" ;;
    esac
    if [ "$LAB_MODE" = rehearsal ] && { [ "$code" != 3 ] || ! grep -q '^ *blocked:' "$verdict"; }; then
        lab_die "the judge did not say that a rehearsal's result does not count: a rehearsal must never pass the gate"
    fi
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    # shellcheck source=lab/window/kit.sh
    . "$(cd "$(dirname "$0")" && pwd)/kit.sh"
    kit_main 1 "$@"
fi
