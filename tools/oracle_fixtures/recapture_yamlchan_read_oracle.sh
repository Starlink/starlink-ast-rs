#!/bin/sh
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later

# Recapture what the reference C library gives for each document of
# crates/starlink-ast/tests/yamlchan_read_oracle/ (its step_shape/ and
# reader_branches/ directories).
#
# Builds yaml_read_probe.c against the reference build (reference/starlink-ast,
# built with cmake into its build/ directory), reads each <name>.asdf with it,
# and writes <name>.native for an Object read or <name>.error for a failed
# read, removing the other of the two.
#
#   ./tools/oracle_fixtures/recapture_yamlchan_read_oracle.sh [--check]
#
#   --check   write nothing; exit non-zero, naming each document whose
#             expectation differs from what C gives, or that has both;
#             with or without it, an expectation with no document is named
#             and fails the run
#
# AST_REFERENCE names a reference checkout other than reference/starlink-ast.
# The dumps are compared byte for byte on macOS aarch64, where they were
# captured.
set -eu
HERE=$(cd "$(dirname "$0")/../.." && pwd)
TOOLS=$HERE/tools/oracle_fixtures
REF=${AST_REFERENCE:-$HERE/reference/starlink-ast}
ORACLE=$HERE/crates/starlink-ast/tests/yamlchan_read_oracle

check=0
case "${1:-}" in
   "") ;;
   --check) check=1 ;;
   *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

# A conda environment's compiler settings break this link.
unset CC CFLAGS CPPFLAGS LDFLAGS CXX

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [ "$(uname -s)" = Darwin ]; then
   ERRLIB="-Wl,-force_load,$REF/build/libast_err.a"
   YAML=
else
   ERRLIB="-Wl,--whole-archive -last_err -Wl,--no-whole-archive"
   YAML=-lyaml
fi
# shellcheck disable=SC2086
cc -O0 -g -I"$REF/src" -I"$REF/build" -o "$work/probe" "$TOOLS/yaml_read_probe.c" \
   -L"$REF/build" -last -last_pal -last_cminpack $ERRLIB \
   -last_grf_2.0 -last_grf_3.2 -last_grf_5.6 -last_grf3d $YAML -lm \
   -Wl,-rpath,"$REF/build"

differ=0
for doc in "$ORACLE"/step_shape/*.asdf "$ORACLE"/reader_branches/*.asdf; do
   DIR=$(dirname "$doc")
   name=$(basename "$doc" .asdf)
   if "$work/probe" "$doc" > "$work/out"; then
      want=$DIR/$name.native
      other=$DIR/$name.error
   else
      want=$DIR/$name.error
      other=$DIR/$name.native
   fi
   if [ "$check" = 1 ]; then
      if [ -e "$other" ] || ! cmp -s "$work/out" "$want"; then
         echo "$(basename "$DIR")/$name DIFFERS"
         differ=1
      fi
   else
      mv "$work/out" "$want"
      rm -f "$other"
   fi
done
for want in "$ORACLE"/step_shape/*.native "$ORACLE"/step_shape/*.error \
            "$ORACLE"/reader_branches/*.native "$ORACLE"/reader_branches/*.error; do
   [ -e "$want" ] || continue
   if [ ! -e "${want%.*}.asdf" ]; then
      echo "$want has no document"
      differ=1
   fi
done
exit "$differ"
