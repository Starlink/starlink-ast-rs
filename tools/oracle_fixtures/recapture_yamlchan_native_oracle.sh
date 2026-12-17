#!/bin/sh
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later

# Recapture what the reference C library writes and reads through a YamlChan
# in the NATIVE encoding, for each case of
# crates/starlink-ast/tests/yamlchan_native_oracle/cases.txt.
#
# Builds yaml_native_probe.c against the reference build (reference/starlink-ast,
# built with cmake into its build/ directory).
# First the input of each write case is made in the oracle's inputs/
# directory: a copy of the Native fixture its comment names with "from:", or
# else the Object the probe builds under the case's name, dumped by a default
# Channel.
# Then each case is run in its own process: a write case gives <name>.yaml
# and <name>.readback.native, a write-read-error case <name>.yaml and
# <name>.readback.error, and a document case reads docs/<name>.yaml and
# gives docs/<name>.encoding with one of docs/<name>.readback.native,
# docs/<name>.error and docs/<name>.none, and docs/<name>.warnings when the
# read leaves warnings.
# A doc-reads case reads its document three times through one YamlChan and
# gives, for the n-th read, the files of a document case named
# docs/<name>.read<n>.*, and docs/<name>.encoding once, after the last read.
#
#   ./tools/oracle_fixtures/recapture_yamlchan_native_oracle.sh [--check]
#
#   --check   write nothing; exit non-zero, naming each input and each file
#             that differs from what C gives now
#
# With or without --check, the run fails when the probe fails, when C does
# not write a case's Object or does not read back what it wrote, when a
# document case has no document, and when a file of the oracle belongs to no
# case.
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
TESTS=$HERE/crates/starlink-ast/tests
ORACLE=$TESTS/yamlchan_native_oracle
CASES=$ORACLE/cases.txt

check=0
for arg in "$@"; do
   case "$arg" in
      --check) check=1 ;;
      *) echo "usage: $0 [--check]" >&2; exit 2 ;;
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
   "$TOOLS/yaml_native_probe.c" \
   -L"$BUILD" -last -last_pal -last_cminpack $ERRLIB \
   -last_grf_2.0 -last_grf_3.2 -last_grf_5.6 -last_grf3d $YAML -lm \
   -Wl,-rpath,"$BUILD"

# The rows of cases.txt, without comment lines and blank lines.
grep -v -e '^#' -e '^[[:space:]]*$' "$CASES" > "$work/rows"

failed=0

# The inputs of the write cases: copies of the fixtures named by "from:", and
# the Objects the probe builds.
mkdir "$work/inputs"
: > "$work/built"
while read -r name kind _ comment; do
   case "$kind" in
      write|write-read-error) ;;
      *) continue ;;
   esac
   case "$comment" in
      from:*)
         from=${comment#from:}
         from=${from%% *}
         if ! cp "$TESTS/$from" "$work/inputs/$name.native"; then
            failed=1
         fi
         ;;
      *) echo "$name" >> "$work/built" ;;
   esac
done < "$work/rows"
# shellcheck disable=SC2046
if ! "$work/probe" --dump "$work/inputs" $(cat "$work/built"); then
   echo "the probe could not dump every input"
   failed=1
fi
if [ "$check" = 1 ]; then
   inputs=$work/inputs
   if ! diff -r -q "$work/inputs" "$ORACLE/inputs" > "$work/diff"; then
      sed 's/^/inputs: /' "$work/diff"
      failed=1
   fi
else
   rm -rf "$ORACLE/inputs"
   cp -R "$work/inputs" "$ORACLE/inputs"
   inputs=$ORACLE/inputs
fi

mkdir "$work/out" "$work/out/docs"
while read -r name kind _; do
   case "$kind" in
      write) exts="yaml readback.native"; sub= ;;
      write-read-error) exts="yaml readback.error"; sub= ;;
      doc|doc-native|doc-asdf|doc-reads)
         case "$kind" in
            doc-reads)
               exts="encoding"
               for n in 1 2 3; do
                  exts="$exts read$n.readback.native read$n.error read$n.none read$n.warnings"
               done
               ;;
            *) exts="readback.native error none encoding warnings" ;;
         esac
         sub=docs/
         if [ ! -e "$ORACLE/docs/$name.yaml" ]; then
            echo "$name: docs/$name.yaml does not exist"
            failed=1
            continue
         fi
         ;;
      *) echo "$name: unknown kind $kind"; failed=1; continue ;;
   esac
   if [ "$check" = 1 ]; then
      out=$work/out/$sub
   else
      out=$ORACLE/$sub
      for ext in $exts; do
         rm -f "$out$name.$ext"
      done
   fi
   set +e
   "$work/probe" --case "$CASES" "$name" "$inputs" "$out" < /dev/null \
      > "$work/log" 2> "$work/err"
   result=$?
   set -e
   if [ "$result" = 3 ]; then
      echo "$name: C does not write and read back the Object faithfully"
      sed 's/^/   /' "$work/err"
      failed=1
   elif [ "$result" != 0 ]; then
      echo "$name: the probe failed (exit status $result)"
      sed 's/^/   /' "$work/err"
      failed=1
   fi
   if [ "$check" = 1 ]; then
      for ext in $exts; do
         if [ -e "$out$name.$ext" ] || [ -e "$ORACLE/$sub$name.$ext" ]; then
            if ! cmp -s "$out$name.$ext" "$ORACLE/$sub$name.$ext" 2> /dev/null; then
               echo "$sub$name.$ext DIFFERS"
               failed=1
            fi
         fi
      done
      rm -f "$out$name".*
   fi
done < "$work/rows"

# Every file of the oracle belongs to a case of its kind.
awk '$2 ~ /^write/ { print $1 }' "$work/rows" | sort > "$work/writes"
awk '$2 ~ /^doc/ { print $1 }' "$work/rows" | sort > "$work/docs"
for file in "$ORACLE"/*; do
   base=$(basename "$file")
   case "$base" in
      cases.txt|README.md|inputs|docs) continue ;;
   esac
   name=$base
   for ext in .readback.native .readback.error .yaml; do
      name=${name%"$ext"}
   done
   if ! grep -qxF "$name" "$work/writes"; then
      echo "$base belongs to no write case"
      failed=1
   fi
done
for file in "$ORACLE"/docs/*; do
   [ -e "$file" ] || continue
   base=$(basename "$file")
   name=$base
   for ext in .readback.native .error .none .encoding .warnings .yaml; do
      name=${name%"$ext"}
   done
   case "$name" in
      *.read[123]) name=${name%.read[123]} ;;
   esac
   if ! grep -qxF "$name" "$work/docs"; then
      echo "docs/$base belongs to no document case"
      failed=1
   fi
done
for file in "$ORACLE"/inputs/*.native; do
   [ -e "$file" ] || continue
   if ! grep -qxF "$(basename "$file" .native)" "$work/writes"; then
      echo "inputs/$(basename "$file") is read by no case"
      failed=1
   fi
done
exit "$failed"
