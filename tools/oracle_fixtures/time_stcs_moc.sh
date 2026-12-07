#!/usr/bin/env bash
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later
#
# Time Moc construction over the STC-S corpus in three engines.
#
#   time_stcs_moc.sh <pr-worktree> <out.tsv> [exhaustive-max]
#
# Builds stcs_moc_probe against <pr-worktree> (engine c-pr) and against the
# reference submodule (c-pin), and the stcs_moc_time example (rust), runs each
# from crates/starlink-ast/tests/fixtures and writes <out.tsv>: header lines
# naming the commits, machine, load, compiler and C build, then the rows
#
#   engine  document  order  setting  seconds  moclength  xor
#
# in the order c-pr, c-pin, rust.  A <pr-worktree> of - omits the c-pr
# engine, leaving c-pin and rust.  The exhaustive maximum (at least 8)
# defaults to 12.  Each C tree must already be built with cmake into its
# build/ directory.  One line per engine is printed as it finishes.

set -u

# A conda environment's compiler settings break the probe links.
unset CC CFLAGS CPPFLAGS LDFLAGS CXX

if [ $# -lt 2 ] || [ $# -gt 3 ]; then
    echo "usage: time_stcs_moc.sh <pr-worktree or -> <out.tsv> [exhaustive-max]" >&2
    exit 2
fi
if [ "$1" = - ]; then
    pr=
    engines="c-pin rust"
else
    pr=$(cd "$1" && pwd) || { echo "no such worktree: $1" >&2; exit 2; }
    engines="c-pr c-pin rust"
fi
out=$2
max=${3:-12}
case $max in
    '' | *[!0-9]*) echo "exhaustive-max must be an integer of at least 8" >&2; exit 2 ;;
esac
if [ "$max" -lt 8 ]; then
    echo "exhaustive-max must be an integer of at least 8" >&2
    exit 2
fi

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
pin="$repo/reference/starlink-ast"
fixtures="$repo/crates/starlink-ast/tests/fixtures"
scratch=$(mktemp -d) || exit 2
trap 'rm -rf "$scratch"' EXIT

# Build the probe against <checkout> as <dest>, and require every libast*
# the dynamic linker resolves to lie in the checkout's build directory.
build_probe() {
    local ref=$1 dest=$2
    make -s -B -C "$here" REF="$ref" stcs_moc_probe || return 1
    cp "$here/stcs_moc_probe" "$dest" || return 1
    local bad
    bad=$(ldd "$dest" | grep 'libast' | grep -v -F " => $ref/build/")
    if [ -n "$bad" ] || ! ldd "$dest" | grep -q 'libast'; then
        echo "stale libast for $ref:" >&2
        ldd "$dest" | grep 'libast' >&2
        return 1
    fi
}

if [ -n "$pr" ]; then
    build_probe "$pr" "$scratch/probe-pr" || exit 1
fi
build_probe "$pin" "$scratch/probe-pin" || exit 1
rm -f "$here/stcs_moc_probe"

exe=$(cd "$repo" && cargo build --release -p starlink-ast --example stcs_moc_time \
    --message-format json 2>"$scratch/cargo.log" |
    sed -n 's/.*"executable":"\([^"]*stcs_moc_time\)".*/\1/p' | tail -n 1)
if [ -z "$exe" ] || [ ! -x "$exe" ]; then
    echo "cannot build the stcs_moc_time example:" >&2
    tail -n 20 "$scratch/cargo.log" >&2
    exit 1
fi

load() { awk '{print $1, $2, $3}' /proc/loadavg 2>/dev/null || uptime; }
cpu=$(sed -n 's/^model name[[:space:]]*: //p' /proc/cpuinfo 2>/dev/null | head -n 1)
before=$(load)

rows="$scratch/rows.tsv"
: >"$rows"
run_engine() {
    local engine=$1
    shift
    if ! (cd "$fixtures" && "$@") 2>"$scratch/$engine.err" >"$scratch/$engine.out"; then
        echo "$engine failed:" >&2
        sed 's/^/    /' "$scratch/$engine.err" >&2
        exit 1
    fi
    if [ "$engine" = rust ]; then
        sed "s/^/$engine\t/" "$scratch/$engine.out" >>"$rows"
    else
        sed "s/^/$engine\t/" "$scratch/$engine.err" >>"$rows"
    fi
    echo "$engine: $(wc -l <"$rows" | tr -d ' ') rows so far"
}
if [ -n "$pr" ]; then
    run_engine c-pr "$scratch/probe-pr" --exhaustive-max "$max"
fi
run_engine c-pin "$scratch/probe-pin" --exhaustive-max "$max"
run_engine rust "$exe" "$fixtures" "$max"
after=$(load)

# A document a probe's child crashed on has a NO_MOC entry with a negative
# status on the probe's standard output, and no rows after the crash.
for engine in $engines; do
    [ "$engine" = rust ] && continue
    grep -E '^[[:space:]]*\("[^"]*", -[0-9]+,' "$scratch/$engine.out" |
        sed "s/^/$engine crashed: /" >&2
done

# The (document, order, setting) rows each engine produced; engines that
# differ are named in a header line.
missing=
for engine in $engines; do
    awk -F'\t' -v e="$engine" '$1 == e { print $2 "/" $3 "/" $4 }' "$rows" |
        sort >"$scratch/$engine.keys"
done
for engine in $engines; do
    cat "$scratch/$engine.keys"
done | sort -u >"$scratch/all.keys"
for engine in $engines; do
    for key in $(comm -23 "$scratch/all.keys" "$scratch/$engine.keys"); do
        missing="$missing${missing:+,}$engine:$key"
    done
done
if [ -n "$missing" ]; then
    echo "engines differ in rows: missing=$missing" >&2
fi

{
    echo "# date=$(date -u +%Y-%m-%dT%H:%M:%SZ) commit=$(git -C "$repo" rev-parse --short HEAD) pr=$(if [ -n "$pr" ]; then git -C "$pr" rev-parse --short HEAD; else echo -; fi) pin=$(git -C "$pin" rev-parse --short HEAD)"
    echo "# machine=$(uname -m); $(uname -sr); $cpu"
    echo "# load=$before before; $after after"
    echo "# rustc=$(rustc -V) profile=release"
    if [ -n "$pr" ]; then
        echo "# c=cmake Release of the two submodule checkouts"
    else
        echo "# c=cmake Release of the reference submodule"
    fi
    [ -n "$missing" ] && echo "# missing=$missing"
    printf 'engine\tdocument\torder\tsetting\tseconds\tmoclength\txor\n'
    cat "$rows"
} >"$out.tmp" && mv "$out.tmp" "$out"
