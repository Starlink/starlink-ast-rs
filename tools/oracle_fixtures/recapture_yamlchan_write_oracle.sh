#!/bin/sh
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later

# Recapture what the reference C library writes, through a YamlChan as ASDF,
# for each case of crates/starlink-ast/tests/yamlchan_write_oracle/cases.txt.
#
# Builds yaml_write_probe.c against the reference build (reference/starlink-ast,
# built with cmake into its build/ directory).
# First the Objects the probe builds that the cases read as Native files are
# dumped into the oracle's inputs/ directory.
# Then each case is run in its own process, which writes the case's files
# (<name>.asdf with <name>.readback.native or <name>.readback.error, or
# <name>.error, or nothing) into the oracle directory.
# A case whose row has a crash=<reason> field is not run: the script names it
# and the reason.
#
#   ./tools/oracle_fixtures/recapture_yamlchan_write_oracle.sh [--check] [--notes]
#
#   --check   write nothing; exit non-zero, naming each input and each case
#             whose files differ from what C gives now
#   --notes   print what the probe notes about each case: a change to the
#             Object's Native dump made by a write, a second write that differs
#             from the first, and text a failed write left in the sink
#
# With or without --check, the run fails when a case's outcome is not its
# expect= value, when the probe fails, and when a file of the oracle belongs
# to no case.
#
# AST_REFERENCE names a reference checkout other than reference/starlink-ast,
# AST_BUILD a build directory other than its build/, and PROBE_CFLAGS extra
# flags for the probe's compile and link (for a sanitizer build, for example
# PROBE_CFLAGS=-fsanitize=address,undefined).
# The files are compared byte for byte; they were captured on macOS aarch64.
set -eu
HERE=$(cd "$(dirname "$0")/../.." && pwd)
TOOLS=$HERE/tools/oracle_fixtures
REF=${AST_REFERENCE:-$HERE/reference/starlink-ast}
BUILD=${AST_BUILD:-$REF/build}
ORACLE=$HERE/crates/starlink-ast/tests/yamlchan_write_oracle
CASES=$ORACLE/cases.txt

check=0
notes=0
for arg in "$@"; do
   case "$arg" in
      --check) check=1 ;;
      --notes) notes=1 ;;
      *) echo "usage: $0 [--check] [--notes]" >&2; exit 2 ;;
   esac
done

# A conda environment's compiler settings break this link.
unset CC CFLAGS CPPFLAGS LDFLAGS CXX

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [ "$(uname -s)" = Darwin ]; then
   ERRLIB="-Wl,-force_load,$BUILD/libast_err.a"
   YAML=
else
   ERRLIB="-Wl,--whole-archive -last_err -Wl,--no-whole-archive"
   YAML=-lyaml
fi
# shellcheck disable=SC2086
cc -O0 -g ${PROBE_CFLAGS:-} -I"$REF/src" -I"$BUILD" -o "$work/probe" \
   "$TOOLS/yaml_write_probe.c" \
   -L"$BUILD" -last -last_pal -last_cminpack $ERRLIB \
   -last_grf_2.0 -last_grf_3.2 -last_grf_5.6 -last_grf3d $YAML -lm \
   -Wl,-rpath,"$BUILD"

# The rows of cases.txt, without comments and blank lines.
sed -e 's/#.*//' -e '/^[[:space:]]*$/d' "$CASES" > "$work/rows"

failed=0

# The Objects the cases read from inputs/.
sed -n 's/.*input=native:inputs\/\([^ ]*\)\.native.*/\1/p' "$work/rows" \
   | sort -u > "$work/inputs"
mkdir "$work/dumps"
# shellcheck disable=SC2046
if ! "$work/probe" --dump "$work/dumps" $(cat "$work/inputs"); then
   echo "the probe could not dump every input"
   failed=1
fi
if [ "$check" = 1 ]; then
   if ! diff -r -q "$work/dumps" "$ORACLE/inputs" > "$work/diff"; then
      sed 's/^/inputs: /' "$work/diff"
      failed=1
   fi
else
   rm -rf "$ORACLE/inputs"
   mv "$work/dumps" "$ORACLE/inputs"
fi

mkdir "$work/out"
while read -r name fields; do
   case " $fields " in
      *" crash="*)
         reason=$(echo " $fields " | sed 's/.* crash=\([^ ]*\) .*/\1/')
         echo "skipped $name: C crashes ($reason)"
         continue ;;
   esac
   if [ "$check" = 1 ]; then
      out=$work/out
   else
      out=$ORACLE
      rm -f "$out/$name.asdf" "$out/$name.error" "$out/$name.readback.native" \
            "$out/$name.readback.error"
   fi
   set +e
   "$work/probe" --case "$CASES" "$name" "$out" < /dev/null > "$work/log" 2> "$work/err"
   result=$?
   set -e
   if [ "$notes" = 1 ]; then
      grep '^NOTE ' "$work/log" || true
   fi
   if [ "$result" = 3 ]; then
      echo "$name: C gives $(sed -n 's/^OUTCOME [^ ]* //p' "$work/log"), cases.txt expects otherwise"
      failed=1
   elif [ "$result" != 0 ]; then
      echo "$name: the probe failed (exit status $result)"
      sed 's/^/   /' "$work/err"
      failed=1
   fi
   if [ "$check" = 1 ]; then
      for ext in asdf error readback.native readback.error; do
         if [ -e "$out/$name.$ext" ] || [ -e "$ORACLE/$name.$ext" ]; then
            if ! cmp -s "$out/$name.$ext" "$ORACLE/$name.$ext" 2> /dev/null; then
               echo "$name.$ext DIFFERS"
               failed=1
            fi
         fi
      done
      rm -f "$out/$name".*
   fi
done < "$work/rows"

# Every file of the oracle belongs to a case.
cut -d' ' -f1 "$work/rows" | sort > "$work/names"
for file in "$ORACLE"/*; do
   base=$(basename "$file")
   case "$base" in
      cases.txt|README.md|inputs) continue ;;
   esac
   name=$base
   for ext in .readback.native .readback.error .asdf .error; do
      name=${name%"$ext"}
   done
   if ! grep -qxF "$name" "$work/names"; then
      echo "$base belongs to no case"
      failed=1
   fi
done
for file in "$ORACLE"/inputs/*.native; do
   [ -e "$file" ] || continue
   if ! grep -qxF "$(basename "$file" .native)" "$work/inputs"; then
      echo "inputs/$(basename "$file") is read by no case"
      failed=1
   fi
done
exit "$failed"
