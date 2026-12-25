#!/bin/sh
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later

# Check every native wcsconv reference against the pinned C oracle.
#
# Card-only drift means a reference predates a library change and must be
# regenerated; it exits non-zero. Numeric drift means the reference was
# captured on another platform and is reported but tolerated. Structural drift
# should never happen and exits non-zero.
#
# The oracle is built in build-dir, and kept there for the next run. It is built
# again when the submodule has another commit checked out or changed sources.
#
#   ./tools/oracle_fixtures/check_corpus_fresh.sh [build-dir]
set -e
# A conda environment's compiler settings break these links: its LDFLAGS put
# its own libast_pal and libast_cminpack ahead of the ones built here.
unset CC CFLAGS CPPFLAGS LDFLAGS CXX
HERE=$(cd "$(dirname "$0")/../.." && pwd)
DEST=${1:-${TMPDIR:-/tmp}/ast-corpus-oracle}
SRC=$HERE/reference/starlink-ast
[ -d "$SRC/src" ] || { echo "reference submodule not initialised"; exit 1; }

version=$(cd "$SRC" && git rev-parse HEAD && git diff HEAD | git hash-object --stdin)
if [ ! -x "$DEST/wcsconverter" ] || [ "$(cat "$DEST/.version" 2>/dev/null)" != "$version" ]; then
   rm -rf "$DEST"; mkdir -p "$DEST"
   ( cd "$SRC" && git ls-files ) > "$DEST/.files"
   ( cd "$SRC" && tar cf - -T "$DEST/.files" ) | ( cd "$DEST" && tar xf - )
   cmake -S "$DEST" -B "$DEST/build" > "$DEST/cmake.log" 2>&1
#  Build the project's own wcsconverter target rather than hand-linking it.
#  libast does not resolve the Grf entry points on its own -- the project supplies
#  them from its grf stub libraries -- so a hand-rolled `cc ... -last` link fails,
#  and would need updating again whenever that link line changes.
   cmake --build "$DEST/build" --target wcsconverter -j8 > "$DEST/build.log" 2>&1
   cp "$DEST/build/ast_tester/wcsconverter" "$DEST/wcsconverter"
   printf '%s\n' "$version" > "$DEST/.version"
fi

exec python3 "$HERE/tools/oracle_fixtures/check_corpus_fresh.py" \
   "$HERE/crates/starlink-ast/tests/fixtures" "$DEST/wcsconverter" "$DEST/work"
