#!/bin/sh
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later

# Recapture what the reference C library gives for each document of
# crates/starlink-ast/tests/fixtures/yaml_reader_branches/.
#
# Builds yaml_read_probe.c against the reference build (reference/starlink-ast,
# built with cmake into its build/ directory), reads each <name>.asdf with it,
# and writes <name>.native for an Object read or <name>.error for a failed
# read, removing the other of the two.
#
#   ./tools/oracle_fixtures/recapture_yaml_reader_branches.sh [--check]
#
#   --check   write nothing; exit non-zero, naming each document whose
#             expectation differs from what C gives
#
# AST_REFERENCE names a reference checkout other than reference/starlink-ast.
# The dumps are compared byte for byte on macOS aarch64, where they were
# captured.
set -eu
HERE=$(cd "$(dirname "$0")/../.." && pwd)
TOOLS=$HERE/tools/oracle_fixtures
REF=${AST_REFERENCE:-$HERE/reference/starlink-ast}
DIR=$HERE/crates/starlink-ast/tests/fixtures/yaml_reader_branches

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
for doc in "$DIR"/*.asdf; do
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
         echo "$name DIFFERS"
         differ=1
      fi
   else
      mv "$work/out" "$want"
      rm -f "$other"
   fi
done
exit "$differ"
