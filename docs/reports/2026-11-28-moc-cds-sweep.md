# Moc against the CDS HEALPix library: random sweep (2026-11-28)

Branch `u/timj/sync-c-moc`, head `3781c9fe` before the sweep's commit; `starlink-ast` 0.1.0; reference `cdshealpix` 0.10.2.
Linux x86_64, release build, 118 cores (the sweeps are single-threaded).

## Purpose

`crates/starlink-ast/tests/test_moccds.rs` checks the Moc class against `cdshealpix` on the 97 cases of the C test `testmoccds.c`, and passes.
This sweep probes for weaknesses those cases do not reach, with many random cases and cases placed on cell boundaries, at the poles and on the meridians at multiples of 90 degrees.
The sweeps are three ignored tests in the same file, so they can be rerun after any change to the Moc.
Each prints a summary and every disagreement, then fails if there was one; since the adjudication below, the sweeps of Regions fail only on a disagreement the C library's behavior does not explain.
The cases come from a splitmix64 generator with a fixed seed, so every run tests the same cases.

The expectations follow the rules of the existing tests.
A position is admissible in the cells `cdshealpix` gives for it and for eight positions displaced from it by a thousandth of a cell; a Moc of the admissible cells must contain it and a Moc of all the other cells must not.
The Moc of a Region made with MinOrder equal to MaxOrder must hold exactly the cells whose `cdshealpix` center is inside the Region: closer to a Circle's center than its radius, or on the inner side of the great circle through every edge of a convex Polygon.
Cells whose center is within 1E-6 degrees of a Circle's edge, or of the great circle through any of a Polygon's edges, are set aside and counted rather than compared.

## The sweeps as run

| Sweep | Cases | Items compared | Near-edge items set aside | Disagreements | Elapsed |
|---|---|---|---|---|---|
| `sweep_positions` | 993 308 | 1 739 772 positions | 0 | 0 | 22.0 s |
| `sweep_circles` | 2 200 | 222 560 508 cells | 0 | 87 | 7.7 s |
| `sweep_polygons` | 600 | 102 295 288 cells | 8 | 117 | 8.6 s |

The elapsed times are the tests' own, excluding the release build of the test program.
All the counts are those the task set; none had to be reduced.

### `sweep_positions`

Orders 0, 1, 2, 3, 5, 8, 13, 20 and 27.
At orders 0 to 5, every cell (13 308 cells); at orders 8, 13, 20 and 27, 20 000 cells each with a random index below `n_hash(order)`.
For each cell, nine positions: its center, its four vertices from `nested::vertices`, and the midpoints of its four edges (the normalized sum of the unit vectors of adjacent vertices).
Then 100 000 positions per order, uniform in longitude and in the sine of latitude.
Positions are given to the port in radians exactly as `cdshealpix` gives them, so a vertex at a pole is at latitude exactly pi/2.
Each position builds its two Mocs once; no position is set aside, since the admissible cells already allow for a position on a boundary.

### `sweep_circles`

2000 Circles with a center uniform on the sphere, and 200 with a center exactly at a pole (75), on the meridian at a random multiple of 90 degrees with a random latitude (56), or on the equator at such a longitude (69).
Radii are log-uniform between 0.01 and 179 degrees.
The order is drawn uniformly from 0 to 8 and then lowered to the highest order at which the cap's expected cell count, `(1 - cos r) / 2 * n_hash(order)`, is at most 100 000.
The reference tests the center of every cell at that order, `n_hash(order)` cells.

### `sweep_polygons`

500 random convex triangles and quadrilaterals, with vertices uniform within a cap of radius 1 to 60 degrees about a random center, ordered by azimuth about their mean so the smaller part is the inside.
100 more have one vertex exactly at a pole (51) or exactly on a meridian at a multiple of 90 degrees with latitude between -80 and 80 degrees (49), the other vertices being random within the cap about that vertex.
A candidate is kept only if it is convex by the existing side test and has an area below a hemisphere; 124 candidates were rejected.
The order is drawn uniformly from 3 to 8 and lowered, as for Circles, to the highest order at which the area's expected cell count is at most 100 000, but not below 3.
The reference tests the center of every cell at that order.

## What the sweeps found

`sweep_positions` found no disagreement: the port's cell lookup agrees with `cdshealpix` at every position, including every vertex and edge midpoint at orders 0 to 5 and at the poles.

`sweep_circles` and `sweep_polygons` found 204 cases in which the port's Moc of a Region differs from the cells whose center is inside it.
In 203 of them the port leaves out cells whose center is well inside; in one it includes a cell whose center is just outside.
They fall into four patterns, adjudicated in the next section.

1. **A Circle holding one or two cell centers gives an empty Moc.**
   Of the 153 Circles whose reference holds exactly one cell, 73 give an empty Moc; of the 67 holding two, 2 give an empty Moc and 1 (Circle 1513) holds only one of them.
   No Circle holding 3 to 5 cells fails, and none holding none.
   The missed centers are from 1.5E-4 to 8.9 degrees inside the edge, so this is not rounding.
   It happens at every order from 0 to 8, and for Circles centered on a meridian at a multiple of 90 degrees as well as random ones.
2. **A Circle of radius above about 163 degrees gives an empty Moc at orders 0 to 2.**
   Eleven Circles of radius 163.3 to 177.5 degrees at orders 0, 1 and 2 give an empty Moc where the reference holds 12, 47, 48 or 192 cells (all or nearly all of the sky), three of them centered exactly on a pole.
   Every Circle of radius up to 161.6 degrees at those orders, and every large Circle at orders 4 to 6, is right; one of 173.9 degrees at order 0 is also right.
3. **A Polygon's Moc misses a few cells well inside it.**
   116 of the 600 Polygons (96 random, 9 with a pole vertex, 11 with a meridian vertex) miss 1 to 16 cells, at every order from 3 to 8 and every size, from Polygons holding one cell (14 of 39 such Polygons are empty) to ones holding 28 000.
   The missed centers are from 6.7E-4 to 2.4 degrees from the nearest edge's great circle, so this is not rounding either.
   Every Polygon whose reference holds no cell agrees.
4. **One Polygon includes a cell just outside it.**
   Polygon 313 at order 8 includes cell 719947, whose center is 4.5E-6 degrees outside an edge, beyond the 1E-6 degrees set aside.
   For a Polygon 60 degrees across this is within the default uncertainty of a Region, which a boundary test may treat as on the edge, so it is a candidate reference artifact rather than a defect.

The pattern of patterns 1 and 3, cells missed whatever their distance from the edge and most often when a Region holds few cells, suggests a search that reaches the cells inside a Region from a coarse sample of it and can step over an isolated cell or a narrow part, rather than a wrong inside test; this is an observation, not a diagnosis.
No disagreement involves a position, and none has the port holding a cell well outside a Region.

## Adjudication

A C probe, `tools/oracle_fixtures/moc_sweep_probe.c`, builds the Moc of representative cases with the reference library at pin `4029b011`: each Region in ICRS, added with `astAddRegion` and AST__OR to a Moc whose MaxOrder and MinOrder are both the case's order, then `astGetMocString`.
The C library gives the same Mocs as the port on every case probed:

```
Circle 18 (ref 6/10856): MocLength=0  "6/"
Circle 24 (ref 2/94): MocLength=0  "2/"
Circle 125 (ref 1/12): MocLength=0  "1/"
Circle 35 (ref 5/1752-1753): MocLength=0  "5/"
Circle 99 (ref all 12 at order 0): MocLength=0  "0/"
Circle 1156 (ref 47 cells at order 1): MocLength=0  "1/"
Polygon 6 (ref 19 cells, port misses 4/1328): MocLength=18  "4/1290-1291 1312-1313 1316-1317 2126-2127 2138-2139 2142-2143 2149 2160-2162 2164-2165"
Polygon 9 (ref 269 cells, port misses 6/35179): MocLength=94  "4/1044 2227 2233 2235-2236 2238 5/… 6/… (35179 absent)"
Circle 1513 (ref 7/28582-28583, port misses 7/28582): MocLength=1  "7/28583"
Polygon 16 (ref 342 cells, port misses 5/6885): MocLength=101  "3/327 … (341 cells at order 5, 6885 absent)"
```

So the disagreements are the C library's own behavior, which the port mirrors, and the port is not changed.
Two mechanisms in `moc.c` produce them, both mirrored in `crates/starlink-ast/src/regions/moc.rs`:

- **Patterns 1 and 3: a cell whose center is inside but none of whose corners is.**
  With MinOrder equal to MaxOrder, `AddRegion` starts the search one order below MaxOrder.
  `PutCell` tests a cell there at nine points, its center, corners and edge midpoints, which are the corners of its four children.
  It drops the cell if none is inside, and otherwise divides it, taking a child to be outside without testing its center when none of the child's corners is inside.
  The last two probe cases are of the second kind: their parent has test points inside.
  The port mirrors it in `put_cell`.
- **Pattern 2: a Circle of radius above about 163 degrees.**
  `RegionBeyondBox` finds the Region extends beyond the box round its boundary, so `AddRegion` searches its complement, a small cap, and negates the result.
  At orders 0 to 2 the first mechanism drops every cell of the cap, and `NegateRanges` returns at once when there are no ranges to negate, so the Moc is empty instead of the whole sky.
  The port mirrors it in `negate_ranges`.

Pattern 4, Polygon 313's cell 719947, is 4.5E-6 degrees outside an edge of a Polygon about 60 degrees across, within the Region's default uncertainty of about 1E-6 of its size; it is an artifact of the sweep's fixed 1E-6 degree set-aside, not a defect of either library.

`sweep_circles` and `sweep_polygons` now classify each cell on which the port and the reference differ:

- A cell the port includes whose center is outside the Region by more than the larger of 1E-6 degrees and 1E-6 of the Region's extent (a Circle's radius, a Polygon's largest vertex separation) is an inclusion error, and fails the test; one nearer is counted as within the uncertainty.
- A cell the port misses is explained when none of its four corners, as `cdshealpix` gives them, is inside the Region, since the C search then drops it.
  An empty Moc of a Circle larger than a hemisphere at orders 0 to 2 is explained when the search of the complement drops in the same way every cell whose center is in the complement.
  Any other miss fails the test.
- Explained cases are counted, and each is printed on a line starting `EXPLAINED` with the heading of its quirks entry.

| Sweep | Inclusion errors | Unexplained misses | Explained by the corner test | Explained by the empty negation | Within the uncertainty |
|---|---|---|---|---|---|
| `sweep_circles` | 0 | 0 | 76 cases (78 cells) | 11 cases (815 cells) | 0 cells |
| `sweep_polygons` | 0 | 0 | 116 cases (207 cells) | 0 | 1 cell (Polygon 313) |

That accounts for 203 cases explained and pattern 4 set aside.
A first form of the rule, which explained a miss only when none of the parent's nine test points is inside, left Circle 1513 and 55 Polygons unexplained; reading `PutCell` showed the marking of the children from their corners, and the probe's last two cases confirm that C misses those cells too.

The quirks entries, open in `docs/issues/c-library-quirks.md`, are "A Moc made with MinOrder equal to MaxOrder drops a cell whose center is inside a Region but whose corners are not" and "A Moc of a Region covering nearly the whole sky is empty at low orders".
Each names a C fix; both are reported as [Starlink/ast issue 116](https://github.com/Starlink/ast/issues/116).

## Rerunning

```shell
cargo test -p starlink-ast --release --test regions test_moccds::sweep_positions -- --ignored --nocapture
cargo test -p starlink-ast --release --test regions test_moccds::sweep_circles -- --ignored --nocapture
cargo test -p starlink-ast --release --test regions test_moccds::sweep_polygons -- --ignored --nocapture
```

Each explained case is printed on a line starting `EXPLAINED`, with its quirks heading, the Region and the cells missed.
Each failure is printed on a line starting `DISAGREEMENT`, with the Region's geometry to 12 decimal places, the order, the port's string MOC (cut at 200 characters), and each differing cell, grouped as inclusion errors, unexplained misses, within the uncertainty and explained misses, with its center and distance from the edge (the first 50 per group).
The existing `test_moccds::` tests still pass in the dev profile; the sweeps are ignored there.

## The disagreements

Every disagreement as first run, before the adjudication; the sweeps now print these cases as explained.
A cell is given as its nested index, its center (longitude, latitude in degrees) and its center's distance in degrees from the nearest edge; "all N" means the port's Moc is empty and the reference holds N cells.

### circles

| Case | Order | Reference cells | Port cells | Only in the port | Only in the reference |
|---|---|---|---|---|---|
| Circle 18 (random) of radius 0.308376288760 deg at (192.719351385607, 41.060787805297) deg | 6 | 1 | 0 | - | 10856 (192.6562, 41.0145; 0.24) |
| Circle 24 (random) of radius 5.970648192061 deg at (83.331919418443, 18.685525660899) deg | 2 | 1 | 0 | - | 94 (78.7500, 19.4712; 1.6) |
| Circle 33 (random) of radius 0.119064493981 deg at (47.546656893916, 9.035169703346) deg | 7 | 1 | 0 | - | 398 (47.4609, 8.9893; 0.023) |
| Circle 35 (random) of radius 0.957619110582 deg at (110.038808383910, 53.644582635140) deg | 5 | 2 | 0 | - | 1752 (109.8000, 52.8019; 0.1), 1753 (110.6250, 54.3409; 0.18) |
| Circle 99 (random) of radius 177.227744403661 deg at (323.815418800703, -25.780533514812) deg | 0 | 12 | 0 | - | all 12 |
| Circle 125 (random) of radius 10.780356753419 deg at (315.433348842595, 15.662538498444) deg | 1 | 1 | 0 | - | 12 (315.0000, 19.4712; 6.9) |
| Circle 170 (random) of radius 0.358140525128 deg at (323.589884009865, -1.531558336863) deg | 6 | 1 | 0 | - | 19088 (323.4375, -1.7908; 0.057) |
| Circle 171 (random) of radius 0.056112278348 deg at (328.487801055629, -21.416183301103) deg | 8 | 1 | 0 | - | 775690 (328.5352, -21.3819; 0.00029) |
| Circle 209 (random) of radius 1.144688843911 deg at (60.161668212217, -19.384906719711) deg | 4 | 1 | 0 | - | 2262 (59.0625, -19.4712; 0.1) |
| Circle 229 (random) of radius 3.199760002252 deg at (110.636748149133, -29.650509021276) deg | 2 | 1 | 0 | - | 155 (112.5000, -30.0000; 1.5) |
| Circle 265 (random) of radius 168.111009292821 deg at (171.366532364715, -23.576854162533) deg | 0 | 12 | 0 | - | all 12 |
| Circle 287 (random) of radius 2.254840579977 deg at (302.800559218011, -19.567510746200) deg | 2 | 1 | 0 | - | 190 (303.7500, -19.4712; 1.4) |
| Circle 300 (random) of radius 5.062330068122 deg at (238.459237770642, -43.799962547111) deg | 2 | 1 | 0 | - | 166 (236.2500, -41.8103; 2.5) |
| Circle 304 (random) of radius 0.342895688942 deg at (352.932204882358, -81.169222291940) deg | 5 | 1 | 0 | - | 11281 (352.5000, -81.2198; 0.26) |
| Circle 306 (random) of radius 3.008656160653 deg at (190.686044697243, 34.891548779110) deg | 3 | 1 | 0 | - | 168 (191.2500, 35.6853; 2.1) |
| Circle 343 (random) of radius 8.757791914509 deg at (323.656142010512, -73.746725044941) deg | 1 | 1 | 0 | - | 44 (315.0000, -66.4435; 0.9) |
| Circle 352 (random) of radius 0.189224112496 deg at (10.761419735738, -14.371403136213) deg | 7 | 1 | 0 | - | 67477 (10.8984, -14.4775; 0.019) |
| Circle 414 (random) of radius 13.440966991299 deg at (358.133177907535, 23.635677202268) deg | 1 | 1 | 0 | - | 19 (0.0000, 19.4712; 8.9) |
| Circle 437 (random) of radius 0.144915577924 deg at (317.842409907425, 9.648418610193) deg | 4 | 1 | 0 | - | 774 (317.8125, 9.5941; 0.083) |
| Circle 478 (random) of radius 0.403275198087 deg at (64.275519098410, 62.550750012245) deg | 6 | 1 | 0 | - | 3379 (64.4595, 62.6967; 0.23) |
| Circle 490 (random) of radius 0.095229717199 deg at (52.073512787159, -20.379829780176) deg | 7 | 1 | 0 | - | 144992 (52.0312, -20.4236; 0.036) |
| Circle 547 (random) of radius 3.837285075237 deg at (184.475311407485, -44.783110480490) deg | 3 | 2 | 0 | - | 680 (186.4286, -48.1412; 0.22), 682 (185.6250, -41.8103; 0.75) |
| Circle 549 (random) of radius 10.432280954291 deg at (150.091386046818, 71.951659772669) deg | 1 | 1 | 0 | - | 7 (135.0000, 66.4435; 2.8) |
| Circle 553 (random) of radius 1.430528147904 deg at (188.148162421171, -55.155085915731) deg | 3 | 1 | 0 | - | 674 (187.5000, -54.3409; 0.53) |
| Circle 556 (random) of radius 8.526977218972 deg at (307.872014556952, -66.847766719896) deg | 1 | 1 | 0 | - | 44 (315.0000, -66.4435; 5.7) |
| Circle 561 (random) of radius 1.046131247019 deg at (206.300549309710, -25.159205977327) deg | 4 | 1 | 0 | - | 2749 (205.3125, -24.6243; 0.0024) |
| Circle 610 (random) of radius 0.089108410001 deg at (314.661724182456, 4.619576833640) deg | 8 | 1 | 0 | - | 197204 (314.6484, 4.6305; 0.072) |
| Circle 639 (random) of radius 0.442376361523 deg at (339.142152493354, 14.010291279030) deg | 6 | 1 | 0 | - | 19416 (338.9062, 13.8619; 0.17) |
| Circle 640 (random) of radius 0.986067261250 deg at (273.256473570948, -52.104014039150) deg | 4 | 1 | 0 | - | 2976 (273.4615, -51.2558; 0.13) |
| Circle 651 (random) of radius 0.293950131930 deg at (196.601767076802, 52.892500730943) deg | 5 | 1 | 0 | - | 2767 (196.2000, 52.8019; 0.035) |
| Circle 668 (random) of radius 0.193402814762 deg at (141.301775587861, 17.355162418260) deg | 7 | 1 | 0 | - | 17947 (141.3281, 17.2700; 0.1) |
| Circle 670 (random) of radius 0.888261862029 deg at (291.696962241881, -54.569230561436) deg | 3 | 1 | 0 | - | 737 (292.5000, -54.3409; 0.37) |
| Circle 700 (random) of radius 0.882487054377 deg at (12.638769125600, -78.402036552963) deg | 4 | 1 | 0 | - | 2058 (11.2500, -78.2841; 0.58) |
| Circle 701 (random) of radius 6.301659520769 deg at (69.505123644171, 65.995037351952) deg | 2 | 1 | 0 | - | 13 (67.5000, 66.4435; 5.4) |
| Circle 706 (random) of radius 1.442590408090 deg at (350.697644639006, 80.125144128000) deg | 4 | 1 | 0 | - | 1015 (345.0000, 81.2198; 0.012) |
| Circle 711 (random) of radius 2.145813632038 deg at (179.806552009224, -26.080544737304) deg | 3 | 1 | 0 | - | 387 (180.0000, -24.6243; 0.68) |
| Circle 714 (random) of radius 2.992889435573 deg at (280.837486265050, -38.230408250564) deg | 3 | 1 | 0 | - | 747 (281.2500, -35.6853; 0.43) |
| Circle 750 (random) of radius 5.409837425515 deg at (359.444715361765, -25.755920232091) deg | 2 | 1 | 0 | - | 64 (0.0000, -30.0000; 1.1) |
| Circle 769 (random) of radius 0.091864845303 deg at (306.269477748602, -27.896362143744) deg | 7 | 1 | 0 | - | 193214 (306.2109, -27.9532; 0.015) |
| Circle 778 (random) of radius 0.258585432332 deg at (87.677310225029, 73.677843867197) deg | 6 | 1 | 0 | - | 3549 (87.9545, 73.8655; 0.056) |
| Circle 840 (random) of radius 6.973050607742 deg at (293.550845454727, -27.008909256441) deg | 2 | 1 | 0 | - | 187 (292.5000, -30.0000; 3.8) |
| Circle 895 (random) of radius 1.417164737137 deg at (112.506590944577, 35.848270834012) deg | 3 | 1 | 0 | - | 99 (112.5000, 35.6853; 1.3) |
| Circle 965 (random) of radius 4.427883926688 deg at (39.832789499670, -55.800420085297) deg | 2 | 1 | 0 | - | 131 (45.0000, -54.3409; 1.1) |
| Circle 970 (random) of radius 0.922808429892 deg at (86.336592384617, -9.503392469115) deg | 4 | 1 | 0 | - | 1337 (87.1875, -9.5941; 0.079) |
| Circle 993 (random) of radius 0.290738815401 deg at (232.663277844062, 18.129890553267) deg | 6 | 1 | 0 | - | 8594 (232.7344, 18.2100; 0.19) |
| Circle 998 (random) of radius 0.957976145543 deg at (90.549951107031, -9.466602148908) deg | 2 | 1 | 0 | - | 83 (90.0000, -9.5941; 0.4) |
| Circle 1021 (random) of radius 0.102293184610 deg at (234.193183819352, 22.074291597435) deg | 6 | 1 | 0 | - | 8650 (234.1406, 22.0243; 0.033) |
| Circle 1082 (random) of radius 11.034739916615 deg at (209.447465114135, -33.086576139365) deg | 1 | 1 | 0 | - | 42 (202.5000, -41.8103; 0.72) |
| Circle 1138 (random) of radius 0.095656542095 deg at (344.884969939675, 38.017478809240) deg | 8 | 1 | 0 | - | 219207 (344.8828, 38.1110; 0.0021) |
| Circle 1147 (random) of radius 5.529985547034 deg at (344.859865975020, 44.091757713953) deg | 2 | 1 | 0 | - | 53 (348.7500, 41.8103; 1.9) |
| Circle 1156 (random) of radius 169.478097962997 deg at (26.347743851150, 42.840239141986) deg | 1 | 47 | 0 | - | all 47 |
| Circle 1197 (random) of radius 5.837845121491 deg at (192.481070245900, -39.106926685644) deg | 2 | 1 | 0 | - | 170 (191.2500, -41.8103; 3) |
| Circle 1239 (random) of radius 1.679115132435 deg at (261.479546591619, 74.522048696843) deg | 4 | 1 | 0 | - | 735 (261.0000, 75.3407; 0.85) |
| Circle 1280 (random) of radius 5.131460179024 deg at (235.775840057108, 17.160820451012) deg | 2 | 1 | 0 | - | 33 (236.2500, 19.4712; 2.8) |
| Circle 1290 (random) of radius 0.062953295994 deg at (341.563919584951, 59.680817725528) deg | 8 | 1 | 0 | - | 228342 (341.6159, 59.6778; 0.037) |
| Circle 1314 (random) of radius 3.651989811477 deg at (348.718180153850, -35.561280731369) deg | 3 | 1 | 0 | - | 727 (348.7500, -35.6853; 3.5) |
| Circle 1347 (random) of radius 171.435235692625 deg at (1.878221829426, 29.646216828036) deg | 1 | 48 | 0 | - | all 48 |
| Circle 1353 (random) of radius 14.150409466451 deg at (231.691668578590, 64.262632396810) deg | 1 | 1 | 0 | - | 11 (225.0000, 66.4435; 11) |
| Circle 1371 (random) of radius 0.494109483690 deg at (197.717745581850, 38.454381073719) deg | 6 | 1 | 0 | - | 10822 (197.5781, 38.6822; 0.24) |
| Circle 1439 (random) of radius 0.359839728174 deg at (18.382169252657, 16.947471470517) deg | 5 | 1 | 0 | - | 4945 (18.2812, 16.9578; 0.26) |
| Circle 1513 (random) of radius 0.305329585319 deg at (92.923226281739, 60.646537346093) deg | 7 | 2 | 1 | - | 28582 (92.8125, 60.4344; 0.086) |
| Circle 1529 (random) of radius 1.900096872613 deg at (163.732074714560, 54.476824047361) deg | 2 | 1 | 0 | - | 23 (165.0000, 54.3409; 1.1) |
| Circle 1580 (random) of radius 2.426686582829 deg at (113.865966598528, -5.714192483699) deg | 3 | 1 | 0 | - | 339 (112.5000, -4.7802; 0.78) |
| Circle 1623 (random) of radius 0.061953389334 deg at (56.244682259363, -30.212516331510) deg | 8 | 1 | 0 | - | 552959 (56.2500, -30.1724; 0.022) |
| Circle 1629 (random) of radius 0.700725460602 deg at (118.363808857208, 11.646677107878) deg | 4 | 1 | 0 | - | 1399 (118.1250, 12.0247; 0.26) |
| Circle 1664 (random) of radius 3.984957448659 deg at (293.751036279537, -9.120497219820) deg | 2 | 1 | 0 | - | 116 (292.5000, -9.5941; 2.7) |
| Circle 1666 (random) of radius 8.659764591984 deg at (47.437174593330, 57.878995074694) deg | 1 | 1 | 0 | - | 3 (45.0000, 66.4435; 0.022) |
| Circle 1696 (random) of radius 163.505226568636 deg at (288.887285733231, -82.353650867626) deg | 1 | 48 | 0 | - | all 48 |
| Circle 1712 (random) of radius 3.131871861986 deg at (87.765597545540, -28.898250108196) deg | 2 | 1 | 0 | - | 80 (90.0000, -30.0000; 0.9) |
| Circle 1726 (random) of radius 175.594535134738 deg at (246.540489653194, -8.258503826409) deg | 1 | 48 | 0 | - | all 48 |
| Circle 1744 (random) of radius 2.225402041439 deg at (288.709701851277, 53.604798242316) deg | 4 | 1 | 0 | - | 950 (288.7500, 54.3409; 1.5) |
| Circle 1770 (random) of radius 0.784278737313 deg at (167.500194069870, -54.582739110562) deg | 4 | 1 | 0 | - | 2374 (168.7500, -54.3409; 0.019) |
| Circle 1781 (random) of radius 2.947477893239 deg at (25.490328714126, -8.261719736644) deg | 3 | 1 | 0 | - | 273 (28.1250, -9.5941; 0.024) |
| Circle 1786 (random) of radius 0.248586107201 deg at (353.060864826193, 13.612651397264) deg | 7 | 1 | 0 | - | 79952 (352.9688, 13.5548; 0.14) |
| Circle 1848 (random) of radius 0.111364320811 deg at (355.255698141657, 23.037175569639) deg | 8 | 1 | 0 | - | 321489 (355.2539, 22.9934; 0.068) |
| Circle 1873 (random) of radius 1.733581629145 deg at (104.171224035096, 5.343124837146) deg | 4 | 1 | 0 | - | 1389 (104.0625, 4.7802; 1.2) |
| Circle 1897 (random) of radius 0.660028829882 deg at (146.005373544593, 1.876304157551) deg | 4 | 1 | 0 | - | 1708 (146.2500, 2.3880; 0.093) |
| Circle 1943 (random) of radius 176.244456772200 deg at (187.564277484179, -61.807814130474) deg | 2 | 192 | 0 | - | all 192 |
| Circle 1988 (random) of radius 1.789108728051 deg at (246.606956868013, 8.321378852831) deg | 2 | 1 | 0 | - | 123 (247.5000, 9.5941; 0.24) |
| Circle 2010 (pole) of radius 173.662355699638 deg at (270.000000000000, -90.000000000000) deg | 2 | 192 | 0 | - | all 192 |
| Circle 2012 (pole) of radius 170.741041068817 deg at (270.000000000000, 90.000000000000) deg | 0 | 12 | 0 | - | all 12 |
| Circle 2028 (meridian) of radius 0.321117956097 deg at (0.000000000000, -30.424314907267) deg | 6 | 1 | 0 | - | 16447 (0.0000, -30.6916; 0.054) |
| Circle 2043 (meridian) of radius 0.015403990032 deg at (270.000000000000, 1.500397848681) deg | 7 | 1 | 0 | - | 126988 (270.0000, 1.4922; 0.0073) |
| Circle 2120 (pole) of radius 177.489060249988 deg at (90.000000000000, -90.000000000000) deg | 2 | 192 | 0 | - | all 192 |
| Circle 2130 (meridian) of radius 163.261501866606 deg at (0.000000000000, -23.517856091897) deg | 0 | 12 | 0 | - | all 12 |
| Circle 2140 (meridian) of radius 0.016735704718 deg at (180.000000000000, 7.164166164499) deg | 4 | 1 | 0 | - | 1731 (180.0000, 7.1808; 0.00015) |
| Circle 2151 (meridian) of radius 0.266791143960 deg at (270.000000000000, 3.674534232892) deg | 5 | 1 | 0 | - | 7939 (270.0000, 3.5833; 0.18) |

### polygons

| Case | Order | Reference cells | Port cells | Only in the port | Only in the reference |
|---|---|---|---|---|---|
| Polygon 6 (random) with vertices (81.130375579587, -21.744536377465) (91.052274302442, -14.901680211699) (66.542064182840, -49.404740332017) (61.370959921045, -36.806319478113) deg | 4 | 19 | 18 | - | 1328 (90.0000, -16.9578; 0.046) |
| Polygon 7 (random) with vertices (295.283257641327, 33.312940645226) (276.051355309632, -18.500638186516) (264.488471811726, -24.532367433828) (268.502152918660, -4.330177205045) deg | 7 | 2096 | 2095 | - | 58133 (294.9609, 32.7972; 0.054) |
| Polygon 9 (random) with vertices (14.365360249650, -7.922937790268) (35.354606517536, -41.159315402027) (12.130838566840, -30.825303817202) deg | 6 | 269 | 268 | - | 35179 (35.1562, -41.0145; 0.039) |
| Polygon 11 (random) with vertices (197.623304442334, -18.652093354275) (266.875845038375, -38.436613844231) (246.722266385095, -42.890938172473) deg | 6 | 207 | 205 | - | 24913 (200.3906, -20.7424; 0.14), 24915 (199.6875, -20.1055; 0.12) |
| Polygon 14 (random) with vertices (290.934348672859, 85.743761222288) (88.426827985529, 60.207915178590) (60.546946384890, 34.542173197110) deg | 6 | 545 | 544 | - | 16376 (297.0000, 86.3446; 0.15) |
| Polygon 15 (random) with vertices (138.712407557297, 4.409406825255) (148.475599115301, -4.419670964488) (144.784040347145, -2.699787045908) deg | 7 | 36 | 31 | - | 16464 (139.2188, 3.8824; 0.041), 108653 (148.0078, -4.1815; 0.019), 108655 (147.6562, -3.8824; 0.14), 109304 (139.9219, 3.2844; 0.027), 109306 (139.5703, 3.5833; 0.04) |
| Polygon 16 (random) with vertices (95.913712861935, -3.290807615732) (157.837752954868, 9.948940884479) (130.543632793875, -12.016531754481) (62.686950224087, -23.220119803674) deg | 5 | 342 | 341 | - | 6885 (156.0938, 9.5941; 0.081) |
| Polygon 17 (random) with vertices (194.500082175620, -22.385344051076) (180.985432492057, -41.290661828117) (178.766522793812, -38.267960083765) deg | 5 | 7 | 6 | - | 6214 (192.6562, -24.6243; 0.0037) |
| Polygon 20 (random) with vertices (195.620359199482, 79.305507709981) (235.529140686246, 74.159635800580) (228.571697613933, 74.196930616263) (218.212366951362, 74.846219413882) deg | 4 | 1 | 0 | - | 755 (225.0000, 75.3407; 0.83) |
| Polygon 28 (random) with vertices (152.192531758571, 6.581405696650) (145.983564471265, 1.428587321736) (144.923226907124, 1.180873451324) deg | 8 | 44 | 37 | - | 437607 (150.1172, 4.9299; 0.044), 437618 (150.2930, 5.0797; 0.048), 437619 (150.4688, 5.2295; 0.051), 437622 (150.6445, 5.3794; 0.052), 437623 (150.8203, 5.5293; 0.036), 440354 (150.9961, 5.6792; 0.019), 440355 (151.1719, 5.8292; 0.0026) |
| Polygon 30 (random) with vertices (0.912362751982, 62.644200653370) (24.197481979862, 68.749548936582) (6.035195735065, 53.462954090079) (359.591020737321, 43.766303068549) deg | 4 | 7 | 5 | - | 186 (3.7500, 54.3409; 1.6), 233 (16.8750, 66.4435; 0.91) |
| Polygon 32 (random) with vertices (299.654486018414, 51.442424106662) (292.908963670119, 29.773818636919) (273.945639654337, 5.893200344894) deg | 3 | 3 | 2 | - | 497 (275.6250, 9.5941; 0.25) |
| Polygon 37 (random) with vertices (105.735364510602, -8.653047258225) (140.149912196119, -3.769371298767) (82.205702609329, -56.608641921857) deg | 4 | 71 | 70 | - | 2117 (86.2500, -54.3409; 0.92) |
| Polygon 48 (random) with vertices (14.889987575448, 25.636249385019) (352.634977576891, -0.982472069218) (323.251266712406, 0.277367995502) deg | 6 | 541 | 540 | - | 19932 (14.0625, 25.2826; 0.094) |
| Polygon 55 (random) with vertices (285.333009984899, 2.629273708178) (291.920725775740, 0.749853187201) (286.596262685316, -2.967267766527) (285.264764454832, -1.654427620324) deg | 3 | 1 | 0 | - | 473 (286.8750, 0.0000; 1.6) |
| Polygon 57 (random) with vertices (313.886689430674, -78.963605363456) (307.413611237979, -80.414091156357) (247.827823274328, -80.966389062344) (217.961416625196, -69.582056785296) deg | 5 | 8 | 7 | - | 10291 (225.0000, -73.8655; 0.32) |
| Polygon 61 (random) with vertices (313.387467302429, -44.325970220261) (22.432407440066, -53.763686839106) (337.837641306603, -60.882342605944) deg | 7 | 758 | 757 | - | 139671 (21.8041, -53.9568; 0.051) |
| Polygon 65 (random) with vertices (30.396269903467, 14.231856524516) (34.960467714854, 11.405802197459) (33.250337810825, 11.303453254318) (31.187924100175, 11.965447561898) deg | 5 | 2 | 1 | - | 136 (30.9375, 13.2480; 0.18) |
| Polygon 66 (random) with vertices (207.604256616740, 58.235930488976) (229.250328115554, 61.312436983134) (241.170488548506, 59.134628045323) (202.667382695029, 52.055423454098) deg | 4 | 5 | 4 | - | 693 (206.2500, 54.3409; 0.8) |
| Polygon 69 (random) with vertices (118.781583191652, 56.983450986030) (118.273538445631, 56.454802036844) (74.837874044597, 26.298273130776) deg | 6 | 7 | 0 | - | all 7 |
| Polygon 82 (random) with vertices (241.100911819210, -9.118273644198) (238.046197445380, -6.609798378011) (254.879149150693, -12.509323057425) deg | 8 | 217 | 216 | - | 499807 (238.3594, -6.7298; 0.0016) |
| Polygon 83 (random) with vertices (40.298637897137, 25.400727679464) (49.987391043221, 1.579149604462) (21.238417887022, 11.194172700865) deg | 8 | 5595 | 5594 | - | 371503 (49.9219, 1.6415; 0.036) |
| Polygon 87 (random) with vertices (217.047631734553, 40.490571160755) (196.169021169588, 11.715833368350) (180.019060626816, -1.626152444539) deg | 7 | 714 | 712 | - | 102390 (180.3516, -1.1937; 0.029), 102391 (180.7031, -0.8953; 0.12) |
| Polygon 93 (random) with vertices (82.758804298100, -7.289033357762) (87.205246528250, -15.168946300900) (93.573420278408, -34.350776639585) deg | 6 | 26 | 24 | - | 20509 (93.5156, -34.2289; 0.0029), 21432 (82.9688, -7.7827; 0.038) |
| Polygon 98 (random) with vertices (135.910457638000, 13.934349847531) (143.681324285809, 2.024090504948) (99.618009307886, -34.933083161017) (112.501461371392, -16.968049875778) deg | 3 | 10 | 9 | - | 622 (106.8750, -30.0000; 0.62) |
| Polygon 103 (random) with vertices (135.274758016662, 58.046319103345) (167.981374820758, 28.368574008690) (149.185457166012, 15.308449373797) deg | 6 | 505 | 504 | - | 7366 (136.0227, 57.3995; 0.16) |
| Polygon 104 (random) with vertices (118.255524420512, 19.933340729057) (119.040735735940, 21.500862793426) (127.335477953752, 26.534448803642) (118.102916650909, 10.471735317813) deg | 5 | 12 | 10 | - | 1207 (126.5625, 25.9445; 0.13), 5596 (118.1250, 10.8069; 0.017) |
| Polygon 107 (random) with vertices (343.496391321906, 4.331542813556) (345.336697289348, 5.310976862912) (344.506420859936, 2.686025177724) (342.132326970500, 2.037289292942) deg | 7 | 20 | 19 | - | 75687 (345.2344, 5.0797; 0.027) |
| Polygon 108 (random) with vertices (290.732430556442, 10.978333769781) (282.504581394412, 0.234846980495) (279.929805619626, -0.483746542909) deg | 7 | 53 | 51 | - | 122480 (289.6875, 9.8969; 0.0047), 122481 (290.0391, 10.1999; 0.046) |
| Polygon 119 (random) with vertices (324.687255322665, -77.392891139696) (324.139608588227, -73.531320535326) (136.463323877495, -66.305291362796) deg | 7 | 17 | 14 | - | 131077 (78.7500, -88.5380; 0.056), 148429 (135.8333, -70.1650; 0.0096), 181062 (324.2045, -73.8655; 0.0077) |
| Polygon 124 (random) with vertices (81.367548411153, 36.736369472156) (134.450255636668, 24.872578674039) (66.730647322455, 3.055369353301) deg | 3 | 18 | 17 | - | 364 (67.5000, 4.7802; 0.13) |
| Polygon 132 (random) with vertices (166.996175009937, 17.799942743921) (184.644576014475, 13.339818583212) (162.705602992627, -18.190065190282) deg | 4 | 24 | 23 | - | 1579 (163.1250, -16.9578; 0.25) |
| Polygon 135 (random) with vertices (70.291481533836, -47.548169167755) (81.328817447764, -44.133690163930) (216.122001697514, -42.272329962279) deg | 7 | 2092 | 2091 | - | 173451 (215.6400, -43.0086; 0.045) |
| Polygon 142 (random) with vertices (316.754179274592, -50.411477929565) (291.001673163125, -71.826059054128) (300.710872941295, -67.064295062882) deg | 7 | 12 | 2 | - | 182393 (293.3654, -70.9067; 0.0063), 182571 (297.6316, -69.0510; 0.026), 182672 (300.2459, -67.5624; 0.081), 182679 (302.5385, -66.0701; 0.07), 182733 (305.3571, -64.1987; 0.037), 182750 (307.0946, -62.6967; 0.059), 183457 (308.6538, -61.1898; 0.052), 183474 (310.0610, -59.6778; 0.014), 183535 (313.0220, -56.2555; 0.02), 183892 (314.0526, -54.7246; 0.0062) |
| Polygon 145 (random) with vertices (346.675063364713, 7.765837905656) (343.831523124626, 25.356731892791) (52.674673164504, -22.870182255248) deg | 4 | 49 | 48 | - | 2264 (50.6250, -22.0243; 0.23) |
| Polygon 147 (random) with vertices (248.903055233982, -38.254570710769) (232.736216878490, -60.987068436020) (203.118844564726, -55.703203111131) deg | 4 | 15 | 14 | - | 2661 (244.6875, -41.8103; 0.33) |
| Polygon 157 (random) with vertices (75.073270929645, 23.423799532060) (57.526889166798, 11.245222615775) (39.866269120912, -2.472792956822) (29.982903082568, 0.334331706770) deg | 3 | 4 | 2 | - | 1 (50.6250, 9.5941; 2.4), 4 (56.2500, 14.4775; 0.72) |
| Polygon 158 (random) with vertices (55.782082336150, 9.644995164612) (64.007205642255, 20.220350062841) (84.096837975085, -1.307829977969) deg | 6 | 235 | 234 | - | 22884 (82.9688, -0.5968; 0.24) |
| Polygon 160 (random) with vertices (172.323729122234, -0.794853530633) (241.105079476752, -7.321889629952) (225.710187765066, -10.172990047552) deg | 7 | 634 | 633 | - | 107920 (172.9688, -0.8953; 0.015) |
| Polygon 168 (random) with vertices (270.363487745783, -82.217593361885) (119.938438826649, -47.363974722859) (164.143760268679, -71.337697936152) deg | 6 | 314 | 312 | - | 39204 (120.2727, -48.9228; 0.082), 41025 (265.5000, -82.6854; 0.047) |
| Polygon 170 (random) with vertices (351.293651417923, 14.904678695505) (18.799575153731, 30.402646086206) (10.225162283722, 8.585913363062) (5.999538955910, -3.477074864444) deg | 5 | 106 | 105 | - | 550 (18.2812, 30.0000; 0.17) |
| Polygon 177 (random) with vertices (176.389894818074, -27.181180271276) (181.541260664564, -43.235042593451) (109.866300165274, -30.339816150401) deg | 6 | 620 | 619 | - | 39828 (111.0938, -30.6916; 0.076) |
| Polygon 187 (random) with vertices (243.753693909635, 48.454944135184) (233.641782834463, 35.519421769389) (225.414902715210, 24.307414950443) deg | 7 | 67 | 65 | - | 36049 (226.7578, 26.6101; 0.056), 39760 (242.2174, 46.9650; 0.052) |
| Polygon 199 (random) with vertices (28.967959193102, 18.896116092606) (49.340025130787, 0.159756435498) (37.735976153723, -25.621142216442) deg | 8 | 7255 | 7254 | - | 10634 (29.0039, 18.8394; 0.021) |
| Polygon 200 (random) with vertices (163.333807871761, -19.251061274072) (166.182727443602, -20.506445711897) (163.759972150568, -20.436122103056) deg | 7 | 9 | 8 | - | 100970 (163.4766, -19.4712; 0.057) |
| Polygon 201 (random) with vertices (347.014309398612, -56.525879902105) (312.232038916597, -68.941238408782) (301.539389016216, -68.073827205175) deg | 4 | 1 | 0 | - | 2842 (320.6250, -66.4435; 0.44) |
| Polygon 206 (random) with vertices (28.112404821710, -51.624169092404) (60.442295081932, -50.083640132764) (52.285441182907, -56.073814868440) deg | 8 | 901 | 900 | - | 561314 (28.1796, -51.6430; 0.0021) |
| Polygon 210 (random) with vertices (117.510269762127, 2.609256448010) (109.972481471842, -19.044838422111) (97.935430022284, -23.755715238515) deg | 4 | 7 | 6 | - | 1299 (101.2500, -22.0243; 0.51) |
| Polygon 223 (random) with vertices (229.916333317228, 35.712537631092) (228.378828231810, 33.040538350932) (226.242390521054, 31.589968113601) deg | 7 | 9 | 6 | - | 36624 (226.4062, 31.7384; 0.027), 36625 (226.7578, 32.0900; 0.064), 36677 (228.8672, 34.2289; 0.14) |
| Polygon 233 (random) with vertices (159.527614306599, 27.465162306499) (204.712348314097, 37.968392554431) (223.488957953774, 14.686619358418) deg | 8 | 9344 | 9343 | - | 134770 (223.4180, 14.7859; 0.0056) |
| Polygon 250 (random) with vertices (198.733187518946, 50.863627011313) (181.217642564396, 40.020026593418) (172.675996098214, 33.240695921514) (157.324891781695, 31.179721658283) deg | 6 | 163 | 162 | - | 5313 (158.2031, 31.3882; 0.036) |
| Polygon 259 (random) with vertices (246.031610971331, 50.126283168719) (258.576438706527, 27.957589926980) (251.981077623263, 20.564748375043) (246.782992533249, 19.692487244160) deg | 7 | 853 | 852 | - | 40453 (246.2500, 49.7024; 0.074) |
| Polygon 260 (random) with vertices (89.990286789928, 0.430137626454) (111.174968126719, -22.418763454521) (83.303312973498, -11.739193990226) deg | 3 | 5 | 4 | - | 325 (106.8750, -19.4712; 0.83) |
| Polygon 263 (random) with vertices (107.612647574447, 72.419868201409) (71.815636735369, 53.651835399415) (31.120199050448, 33.776615331566) deg | 5 | 97 | 96 | - | 585 (32.3438, 35.6853; 0.23) |
| Polygon 270 (random) with vertices (208.203289782461, 14.571354889875) (203.803408413493, 12.385814021400) (199.550373877935, 12.698709143223) deg | 7 | 26 | 25 | - | 106325 (207.7734, 14.4775; 0.0085) |
| Polygon 274 (random) with vertices (207.545724611262, -21.077700472214) (262.853275314396, -63.373119095792) (238.855362438156, -66.017167927137) deg | 6 | 281 | 280 | - | 44675 (208.1250, -22.6696; 0.069) |
| Polygon 278 (random) with vertices (191.787932659228, 8.825440425730) (196.845950503212, 4.525990527541) (192.884976520120, 3.409501697717) deg | 4 | 1 | 0 | - | 1645 (194.0625, 4.7802; 1) |
| Polygon 279 (random) with vertices (32.642223713044, 46.587396733677) (3.668086759094, -15.255894742115) (7.264561957932, 2.793175157906) deg | 3 | 3 | 1 | - | 269 (5.6250, -9.5941; 0.24), 309 (16.8750, 19.4712; 0.15) |
| Polygon 280 (random) with vertices (129.614831468421, 47.388558276898) (142.028826317994, 13.138529538728) (137.052193084636, 15.165879510725) deg | 4 | 6 | 5 | - | 405 (132.1875, 41.8103; 0.19) |
| Polygon 282 (random) with vertices (219.587428827321, -26.699856421705) (317.918547025326, -51.646683889299) (214.283939685515, -61.536750016230) deg | 3 | 19 | 18 | - | 718 (307.5000, -54.3409; 0.48) |
| Polygon 287 (random) with vertices (28.786363871833, -47.822755235339) (59.133331559180, -41.526667250559) (345.833855353357, -72.424635582712) deg | 5 | 96 | 95 | - | 11334 (348.7500, -72.3876; 0.0096) |
| Polygon 294 (random) with vertices (301.587195671470, 32.153166608941) (300.115098097009, 33.150196121136) (309.879232790354, 28.197409169482) deg | 6 | 2 | 0 | - | 13227 (305.1562, 30.6916; 0.049), 14600 (302.3438, 32.0900; 0.033) |
| Polygon 302 (random) with vertices (314.321182397425, 56.438277426555) (337.850516348251, 61.374506875246) (4.627376745895, 48.431950237181) (24.139772328019, 19.083744827612) deg | 6 | 347 | 346 | - | 2049 (23.2031, 20.7424; 0.13) |
| Polygon 303 (random) with vertices (296.305664337084, -43.350770870942) (296.542534615160, -41.705724663408) (300.152953728642, -43.763341016071) (297.863061596544, -45.919261832824) deg | 8 | 104 | 103 | - | 760421 (296.5430, -41.8103; 0.011) |
| Polygon 313 (random) with vertices (196.035889779781, 38.913055614395) (242.344287678661, 0.962786727113) (196.616041587833, -20.380987093049) deg | 8 | 28078 | 28079 | 719947 (226.0547, -7.6321; 4.5e-06) | - |
| Polygon 315 (random) with vertices (116.291736948314, 43.223050640904) (125.236650093546, 44.376375700952) (149.140719426510, -20.638698826174) deg | 3 | 6 | 5 | - | 631 (146.2500, -14.4775; 0.025) |
| Polygon 317 (random) with vertices (343.004173729451, 8.035127720539) (344.083448696061, 5.020118942603) (342.790228837552, 5.471488209775) deg | 4 | 1 | 0 | - | 1204 (343.1250, 7.1808; 0.17) |
| Polygon 319 (random) with vertices (109.956347026784, -0.215437512216) (114.050835703815, 1.035582353166) (107.121910761646, -9.993266650986) deg | 8 | 349 | 348 | - | 346536 (107.2266, -9.7454; 0.03) |
| Polygon 320 (random) with vertices (159.918096076652, 5.390348477936) (147.083213489407, -27.242639042549) (141.368020241096, -22.508188507422) deg | 8 | 2276 | 2275 | - | 438685 (159.7852, 5.0797; 0.017) |
| Polygon 321 (random) with vertices (264.014285207585, 56.170105493599) (296.055639865093, 38.843814197356) (264.544855163891, 25.291884817896) deg | 4 | 28 | 27 | - | 629 (266.2500, 54.3409; 1.1) |
| Polygon 336 (random) with vertices (122.816492531772, 37.955478978859) (159.172995221117, 61.576888627542) (115.322815958139, 19.004268528763) (108.994363153198, 8.447753805827) deg | 7 | 454 | 452 | - | 29798 (155.8125, 60.4344; 0.021), 29799 (156.6456, 60.8123; 0.035) |
| Polygon 338 (random) with vertices (90.057129251573, 58.389691183521) (72.139959636452, 29.148276795981) (74.075561873204, 35.231095227537) deg | 6 | 7 | 2 | - | 1125 (72.4219, 30.0000; 0.022), 1139 (73.1250, 32.0900; 0.067), 1149 (73.8281, 34.2289; 0.072), 1326 (75.2344, 37.1689; 0.11), 1425 (76.6406, 40.2282; 0.13) |
| Polygon 339 (random) with vertices (165.567188677619, 48.971781842760) (164.597196106543, 13.337226185352) (161.033034137636, 15.930560126366) (158.510670206893, 23.577028533263) deg | 6 | 139 | 138 | - | 5908 (165.0000, 47.3576; 0.043) |
| Polygon 344 (random) with vertices (0.309543830902, 59.746987173119) (2.332090561490, 27.979446650228) (344.197716489945, 36.386717693966) deg | 8 | 4358 | 4356 | - | 48111 (0.2727, 59.4884; 0.034), 48122 (0.2744, 59.6778; 0.021) |
| Polygon 355 (random) with vertices (329.753767339093, 34.188718679549) (339.087685341563, 33.046253980207) (310.580205440760, 23.815900892318) deg | 8 | 805 | 804 | - | 209543 (311.1328, 24.1329; 0.041) |
| Polygon 367 (random) with vertices (355.811653089289, 64.046064244022) (354.658666282124, 65.486801249584) (61.455636251674, 70.017756757463) deg | 5 | 6 | 5 | - | 964 (51.9231, 70.9067; 0.057) |
| Polygon 369 (random) with vertices (325.609094874914, -42.630580259396) (333.860269209601, -43.493429722320) (318.767926491026, -62.807170415766) deg | 5 | 18 | 17 | - | 11460 (319.7368, -61.9438; 0.06) |
| Polygon 372 (random) with vertices (102.143874571882, 46.271215976973) (141.150492548914, 9.379828810465) (112.353035506725, 22.245067190992) deg | 3 | 7 | 5 | - | 67 (135.0000, 14.4775; 1.7), 105 (106.8750, 41.8103; 1.5) |
| Polygon 375 (random) with vertices (116.549161107648, 57.795221852513) (143.443058806683, 66.186996454871) (168.683578360808, 67.788191548101) deg | 7 | 4 | 0 | - | all 4 |
| Polygon 384 (random) with vertices (195.730101654078, 39.763164530145) (223.020373347428, 55.543508234867) (190.759673560726, -4.400111705780) deg | 4 | 24 | 23 | - | 713 (221.2500, 54.3409; 0.14) |
| Polygon 393 (random) with vertices (215.677870565930, 66.119445311916) (197.102373408955, 47.828423397178) (188.480219070735, 41.415498651019) deg | 4 | 3 | 1 | - | 691 (197.3077, 51.2558; 1.1), 694 (198.7500, 54.3409; 0.47) |
| Polygon 414 (random) with vertices (142.124218796571, -25.359622833635) (128.338990631210, -47.233633770890) (125.796246063223, -43.116955076070) deg | 3 | 2 | 0 | - | 613 (129.3750, -41.8103; 1.1), 624 (135.0000, -35.6853; 0.81) |
| Polygon 418 (random) with vertices (264.812767465705, -7.794737643007) (272.375081446687, -7.888189820125) (261.523664808810, -11.388802807954) deg | 3 | 1 | 0 | - | 462 (264.3750, -9.5941; 0.87) |
| Polygon 429 (random) with vertices (252.710376440009, -9.725358149117) (286.153225780956, -0.307504025546) (251.924839889869, -24.105028404317) deg | 6 | 297 | 296 | - | 30308 (285.4688, -0.5968; 0.079) |
| Polygon 439 (random) with vertices (54.412207960587, -60.927792655485) (57.412114004466, -59.179980597692) (260.779379612688, -72.985360133213) (337.989488367984, -81.844383479536) deg | 3 | 2 | 1 | - | 515 (45.0000, -72.3876; 0.67) |
| Polygon 440 (random) with vertices (102.629064785146, 38.141745591720) (102.969562353869, 47.897043247987) (118.999700990645, 27.184101224797) deg | 8 | 1403 | 1402 | - | 99436 (118.8281, 27.4476; 0.017) |
| Polygon 441 (random) with vertices (19.720492068086, 46.272545419612) (23.842828605744, 46.914796664134) (44.669746420106, 26.474960671239) deg | 3 | 1 | 0 | - | 38 (28.1250, 41.8103; 0.38) |
| Polygon 442 (random) with vertices (321.997443973797, 26.408405097907) (350.172000446849, 34.282450176058) (307.614788081272, 10.159030359763) deg | 8 | 2113 | 2112 | - | 217301 (349.9805, 34.2289; 0.0084) |
| Polygon 449 (random) with vertices (345.083003750929, -9.678508125311) (345.748769888176, -9.452748989404) (349.318805023232, -11.563995844769) (347.851791109684, -11.506153107848) deg | 4 | 1 | 0 | - | 1157 (345.9375, -9.5941; 0.024) |
| Polygon 457 (random) with vertices (259.740376659784, 36.608292498433) (282.143600606347, 21.820210307310) (210.213599041402, 23.764174778844) deg | 7 | 1639 | 1638 | - | 128794 (281.6016, 22.0243; 0.048) |
| Polygon 468 (random) with vertices (1.033531338618, -0.557147488116) (22.701996840544, -9.230046868428) (77.654489989055, -31.011761565402) deg | 4 | 11 | 10 | - | 2166 (70.3125, -30.0000; 0.079) |
| Polygon 469 (random) with vertices (117.158854726997, -26.013070597594) (133.547392938215, -36.487627280927) (131.842221496904, -40.162441674951) (126.725977841300, -38.449165591073) deg | 7 | 235 | 233 | - | 159218 (117.7734, -26.6101; 0.093), 159224 (117.4219, -26.2768; 0.045) |
| Polygon 475 (random) with vertices (331.668104814965, -51.819954480358) (356.398019196668, -61.847732098429) (28.173073295503, -66.331037701064) deg | 8 | 263 | 260 | - | 740082 (332.5990, -52.4160; 0.00067), 740088 (332.2906, -52.2229; 0.0017), 740090 (331.9853, -52.0297; 0.003) |
| Polygon 483 (random) with vertices (89.953062638667, 18.270421747276) (77.509704848227, -5.998895743850) (58.576164589466, -28.700671976549) deg | 6 | 87 | 83 | - | 34746 (59.7656, -27.2796; 0.0028), 34747 (60.4688, -26.6101; 0.12), 34750 (61.1719, -25.9445; 0.084), 34751 (61.8750, -25.2826; 0.032) |
| Polygon 490 (random) with vertices (101.321302498308, -19.752608036743) (163.720993917779, -55.946424149229) (198.703528506703, -58.801121303369) deg | 6 | 155 | 153 | - | 20756 (105.4688, -25.2826; 0.2), 20758 (104.7656, -24.6243; 0.075) |
| Polygon 497 (random) with vertices (340.996144067637, -7.787946659424) (356.606931985552, -24.760692918118) (345.341434343883, -20.126509927136) deg | 5 | 17 | 16 | - | 4633 (341.7188, -9.5941; 0.11) |
| Polygon 498 (random) with vertices (344.355179066616, -25.863749133342) (347.345976522380, -21.124528952353) (3.894358075360, -37.533921710900) deg | 8 | 1055 | 1054 | - | 262419 (3.5156, -37.3564; 0.0054) |
| Polygon 504 (pole vertex) with vertices (277.859906087226, -73.857635353527) (180.000000000000, -90.000000000000) (183.926065825538, -46.037282692027) deg | 8 | 7162 | 7160 | - | 697062 (184.0733, -46.5718; 0.1), 697068 (184.0558, -46.3751; 0.045) |
| Polygon 506 (meridian vertex) with vertices (166.439164116767, -9.119216052754) (168.410597245811, -7.814782806992) (180.000000000000, -23.508938765471) deg | 8 | 434 | 431 | - | 397093 (179.8242, -23.3180; 0.013), 397095 (179.6484, -23.1556; 0.015), 397101 (179.4727, -22.9934; 0.012) |
| Polygon 515 (pole vertex) with vertices (322.225235806052, -67.619542188277) (1.020430610099, -48.511749717026) (90.000000000000, -90.000000000000) (195.261360499220, -63.695178162338) deg | 8 | 10288 | 10287 | - | 565902 (1.0135, -48.5323; 0.0046) |
| Polygon 517 (pole vertex) with vertices (86.463040717509, -80.742449020167) (0.000000000000, -90.000000000000) (268.625263456348, -83.826214235544) deg | 8 | 18 | 2 | - | 524289 (67.5000, -89.6345; 0.017), 524292 (75.0000, -89.4518; 0.024), 524293 (78.7500, -89.2690; 0.032), 524304 (81.0000, -89.0863; 0.04), 524305 (82.5000, -88.9035; 0.048), 524308 (83.5714, -88.7208; 0.057), 524309 (84.3750, -88.5380; 0.053), 524352 (85.0000, -88.3553; 0.042), 524353 (85.5000, -88.1725; 0.031), 524356 (85.9091, -87.9897; 0.019), 524357 (86.2500, -87.8070; 0.0082), 525315 (86.1429, -83.6007; 0.0079), 525318 (86.2500, -83.4177; 0.016), 525319 (86.3514, -83.2346; 0.013), 525330 (86.4474, -83.0516; 0.0019), 656384 (268.6364, -83.9667; 0.0012) |
| Polygon 521 (meridian vertex) with vertices (265.691759305641, 48.414055617124) (280.857490493007, 38.481231473731) (275.260891388174, 35.946589162006) (270.000000000000, 40.841100019546) deg | 6 | 54 | 53 | - | 9689 (265.9821, 48.1412; 0.069) |
| Polygon 523 (pole vertex) with vertices (99.788323512326, 53.046275334131) (270.000000000000, 90.000000000000) (178.471103497253, 73.637101305993) deg | 5 | 91 | 90 | - | 1911 (175.9091, 73.8655; 0.11) |
| Polygon 525 (meridian vertex) with vertices (53.603100983224, 51.055810748520) (152.661211612401, 72.049717259463) (90.000000000000, 58.865733678915) deg | 8 | 4608 | 4607 | - | 50255 (53.6124, 51.0620; 0.0017) |
| Polygon 533 (meridian vertex) with vertices (12.671028493798, -38.381479891861) (0.000000000000, -66.747463168093) (328.267751165105, -76.032726901672) deg | 5 | 15 | 12 | - | 8845 (10.5000, -44.9939; 0.17), 11335 (349.6154, -70.9067; 0.4), 11336 (339.5455, -73.8655; 0.27) |
| Polygon 534 (pole vertex) with vertices (92.030403964552, 51.073077041048) (0.000000000000, 90.000000000000) (228.102760492562, 42.449106965497) deg | 4 | 61 | 60 | - | 442 (93.7500, 54.3409; 0.85) |
| Polygon 535 (pole vertex) with vertices (286.443895413851, -68.592974900746) (58.551114148695, -72.646564278730) (0.000000000000, -90.000000000000) deg | 7 | 691 | 688 | - | 131924 (58.4043, -72.7573; 0.013), 182502 (286.8750, -69.4225; 0.15), 182508 (286.5789, -69.0510; 0.048) |
| Polygon 539 (meridian vertex) with vertices (180.000000000000, -24.257516658715) (182.827168027084, -20.656688613071) (177.395431168571, -29.594821452206) deg | 7 | 15 | 14 | - | 99287 (182.1094, -21.7028; 0.064) |
| Polygon 544 (meridian vertex) with vertices (0.000000000000, -44.358384155789) (359.846551598020, -38.905384242052) (2.763638582383, -36.699447119231) (13.571751595672, -58.221519468191) deg | 3 | 1 | 0 | - | 552 (6.4286, -48.1412; 0.56) |
| Polygon 551 (meridian vertex) with vertices (92.324325152545, -76.504983481961) (90.000000000000, -72.428581940446) (90.135448908580, -67.133574509761) (101.495563731697, -71.951593805223) deg | 5 | 5 | 4 | - | 9378 (93.2143, -69.4225; 0.41) |
| Polygon 552 (pole vertex) with vertices (90.000000000000, 90.000000000000) (95.198582825910, 48.030173918805) (90.214152412655, 41.465234379211) deg | 6 | 105 | 96 | - | 6827 (90.7143, 42.6098; 0.18), 8106 (92.8125, 78.2841; 0.48), 8107 (93.0000, 79.0187; 0.42), 8110 (93.2143, 79.7528; 0.35), 8111 (93.4615, 80.4865; 0.29), 8122 (93.7500, 81.2198; 0.22), 8123 (94.0909, 81.9528; 0.16), 8126 (94.5000, 82.6854; 0.089), 8127 (95.0000, 83.4177; 0.023) |
| Polygon 556 (meridian vertex) with vertices (0.000000000000, 15.036041021374) (358.020603197877, 18.536049219191) (38.809099849524, 9.554117424751) deg | 8 | 1295 | 1294 | - | 320797 (358.0664, 18.5244; 0.0062) |
| Polygon 566 (meridian vertex) with vertices (274.036717715578, -42.462094556646) (276.375102462996, -43.968396610796) (279.422642739359, -63.931507958435) (270.000000000000, -54.593986139623) deg | 6 | 66 | 65 | - | 47111 (278.5135, -62.6967; 0.28) |
| Polygon 579 (meridian vertex) with vertices (90.000000000000, 33.094652620891) (91.537683840127, 30.535310072213) (71.225932439331, 21.631426207591) deg | 8 | 562 | 561 | - | 387994 (71.8945, 22.0243; 0.028) |
| Polygon 586 (pole vertex) with vertices (270.000000000000, 90.000000000000) (198.012136216926, 86.120876602158) (190.748973254707, 60.821081517679) deg | 4 | 1 | 0 | - | 762 (191.2500, 78.2841; 0.1) |
| Polygon 587 (pole vertex) with vertices (0.000000000000, -90.000000000000) (25.044181005148, -79.066130305407) (193.361383567456, -68.836635797532) deg | 7 | 114 | 111 | - | 165950 (192.7174, -73.1269; 0.12), 166047 (193.2353, -71.2772; 0.04), 166069 (192.9808, -70.9067; 0.026) |
| Polygon 597 (meridian vertex) with vertices (180.000000000000, -10.713618122225) (185.818600757795, -34.004085038922) (163.792109501107, -60.047695012370) deg | 7 | 1094 | 1093 | - | 151725 (164.0854, -59.6778; 0.0077) |
