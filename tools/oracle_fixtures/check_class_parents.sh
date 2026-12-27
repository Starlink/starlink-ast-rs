#!/bin/bash
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later

# Fail if the class table of starlink_ast::classes differs from the class tree
# of the pinned C source, or lacks a class the C source defines.
#
# A class's C parent is the type of the first member of its structure,
# `typedef struct Ast<Class> {` in src/<class>.h (src/object.h.in for Object,
# whose first member is no class). The table follows it but for one
# difference: a Frame is not a Mapping in the port, so Frame's parent is
# Object, and FrameSet and Region, which are Mappings, name Mapping as a
# second parent after their C parent.
#
# The source is read from the commit the superproject pins, as
# check_c_headers_fresh.sh reads it.
set -euo pipefail
cd "$(dirname "$0")/../.."
pin=$(git rev-parse :reference/starlink-ast)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if ! git -C reference/starlink-ast archive "$pin" src CMakeLists.txt | tar -x -C "$work"; then
    echo "pinned commit $pin is not in reference/starlink-ast: run git submodule update --init reference/starlink-ast" >&2
    exit 1
fi
src="$work/src"

# The C parent of class $1, or nothing for a root; fails when the class has
# no structure in its header.
c_parent() {
    local class=$1 lower header
    lower=$(printf '%s' "$class" | tr '[:upper:]' '[:lower:]')
    header="$src/$lower.h"
    [ -f "$header" ] || header="$src/$lower.h.in"
    if [ ! -f "$header" ]; then
        echo "no header for $class" >&2
        return 1
    fi
    awk -v class="$class" '
        $0 ~ "^typedef struct Ast" class " \\{" { inside = 1; next }
        inside && /^[[:space:]]*Ast[A-Za-z0-9]+[[:space:]]+[a-z_0-9]+;/ {
            sub(/^[[:space:]]*Ast/, ""); sub(/[[:space:]].*/, ""); print; found = 1; exit
        }
        inside && /^[[:space:]]*[a-z]/ { found = 1; exit }
        END { if (!found) exit 1 }
    ' "$header" || { echo "no structure for $class in $header" >&2; return 1; }
}

table=$(cargo run -q -p starlink-ast --example class_parents)
if [ -z "$table" ]; then
    echo "the class_parents example printed no classes" >&2
    exit 1
fi

failures=0
while read -r class parents; do
    parent=$(c_parent "$class") || { failures=$((failures + 1)); continue; }
    case $class in
        Frame) expected=Object ;;
        FrameSet | Region) expected="$parent Mapping" ;;
        *) expected=$parent ;;
    esac
    if [ "$parents" != "$expected" ]; then
        echo "$class: table has parents '$parents', C gives '$expected'" >&2
        failures=$((failures + 1))
    fi
done <<< "$table"

# Every class the C library builds: an astMAKE_ISA in a source file the CMake
# build compiles (templateclass.c, the template for a new class, is not).
compiled=$(grep -oE '^[[:space:]]+src/[a-z0-9_]+\.c' "$work/CMakeLists.txt" | tr -d ' \t')
if [ -z "$compiled" ]; then
    echo "no source files found in CMakeLists.txt" >&2
    exit 1
fi
for file in $compiled; do
    for class in $(sed -nE 's/^astMAKE_ISA\(([A-Za-z0-9]+),.*/\1/p' "$work/$file"); do
        if ! grep -qE "^$class( |$)" <<< "$table"; then
            echo "$class: built from $file but not in the table" >&2
            failures=$((failures + 1))
        fi
    done
done

if [ "$failures" -ne 0 ]; then
    echo "$failures class(es) differ from the C source at $pin" >&2
    exit 1
fi
echo "$(wc -l <<< "$table" | tr -d ' ') classes match the C source at $pin"
