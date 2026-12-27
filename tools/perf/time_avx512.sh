#!/bin/sh
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later

# Time the loops built for AVX-512 against those built for AVX2, on an x86-64
# machine that has AVX-512.
#
#   tools/perf/time_avx512.sh [set]
#
# The set defaults to `native`, which holds every Mapping that has such loops,
# and others that have none and so should not change. First the tests that the
# builds of each loop agree are run. Then ast-bench is built as usual and with
# `--cfg ast_no_avx512`, and the two are timed in three alternating rounds.
# Prints, for each transform and point count, the time per point with AVX-512
# and how many times faster that is than with AVX2.
# Output: target/perf/avx512/, with the timings of each round.
set -eu
SET=${1:-native}
cd "$(dirname "$0")/../.."
OUT=target/perf/avx512
[ "$(uname -m)" = x86_64 ] || { echo "this is not an x86-64 machine"; exit 1; }
mkdir -p "$OUT"
# A target set in the environment, as conda sets one, moves cargo's output.
unset CARGO_BUILD_TARGET
FLAGS=${RUSTFLAGS-${CARGO_BUILD_RUSTFLAGS-}}

echo "testing that the builds agree"
cargo test --release -p starlink-ast --lib -- builds_ --nocapture > "$OUT/tests.txt" 2>&1 ||
   { cat "$OUT/tests.txt"; exit 1; }
if grep -q "AVX-512 build was not tested" "$OUT/tests.txt"; then
   echo "this CPU cannot run the loops built for AVX-512"; exit 1
fi
grep "^test result" "$OUT/tests.txt"

echo "building ast-bench with and without the loops"
RUSTFLAGS="$FLAGS" cargo build -q --release -p ast-bench --target-dir "$OUT/with"
RUSTFLAGS="$FLAGS --cfg ast_no_avx512" \
   cargo build -q --release -p ast-bench --target-dir "$OUT/without"

for round in 1 2 3; do
   for build in without with; do
      echo "timing round $round, $build AVX-512"
      "$OUT/$build/release/ast-bench" run --set "$SET" --engine rust \
         --npoints 1,10,100,100000 --format tsv > "$OUT/$build-$round.tsv"
   done
done

# Columns: case, direction, points, engine, median, minimum, samples.
awk -F '\t' '
   FNR == 1 { build = FILENAME ~ /without-[0-9]*\.tsv$/ ? "avx2" : "avx512"; next }
   $4 == "rust" {
      row = $1 " " $2
      if( !( row in seen ) ) { seen[ row ] = 1; rows[ ++nrow ] = row }
      key = build " " row " " $3
      if( !( key in best ) || $6 + 0 < best[ key ] ) best[ key ] = $6 + 0
   }
   END {
      n = split( "1 10 100 100000", counts, " " )
      printf "\nns per point with AVX-512, and the gain over AVX2\n%-52s", ""
      for( j = 1; j <= n; j++ ) printf "%18s", "N=" counts[ j ]
      print ""
      for( i = 1; i <= nrow; i++ ) {
         printf "%-52s", rows[ i ]
         for( j = 1; j <= n; j++ ) {
            wide = best[ "avx512 " rows[ i ] " " counts[ j ] ]
            narrow = best[ "avx2 " rows[ i ] " " counts[ j ] ]
            if( wide > 0 ) printf "%10.2f %6.2fx", wide, narrow / wide
            else printf "%18s", "-"
         }
         print ""
      }
   }' "$OUT"/without-?.tsv "$OUT"/with-?.tsv | tee "$OUT/summary.txt"
