/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* moc_sweep_probe -- the C library's Moc of ten Circles and Polygons on
 * which the Moc sweeps in crates/starlink-ast/tests/test_moccds.rs find the
 * port's Moc differs from the cells whose cdshealpix center is inside the
 * Region. Each Region is in ICRS, added with AST__OR to a Moc whose
 * MaxOrder and MinOrder are both the case's order, and the probe prints
 * the Moc's MocLength and string MOC. The C library gives the same Mocs as
 * the port on all ten cases: four small Circles and two Circles of radius
 * above 163 degrees are empty, and a Circle and three Polygons miss the
 * cells the port misses.
 *
 * It is the probe behind two entries in docs/issues/c-library-quirks.md:
 * "A Moc made with MinOrder equal to MaxOrder drops a cell whose center is
 * inside a Region but whose corners are not" and "A Moc of a Region
 * covering nearly the whole sky is empty at low orders". It
 * generates no oracle file. Build it with the Makefile, or by hand from the
 * repository root with B=reference/starlink-ast/build:
 *
 *   cc tools/oracle_fixtures/moc_sweep_probe.c -I$B -Ireference/starlink-ast/src \
 *      -L$B -last -last_pal -last_cminpack -last_err \
 *      -Wl,--whole-archive -last_grf_log -Wl,--no-whole-archive -last_grf3d \
 *      -lyaml -lm -Wl,-rpath,$PWD/$B -Wl,--disable-new-dtags
 */
#include <stdio.h>
#include <string.h>
#include "ast.h"
static int status = 0;
static const double D2R = 0.017453292519943295;
static void show(const char *what, AstMoc *moc) {
   static char buf[65536]; size_t size = 0;
   astGetMocString(moc, 0, sizeof(buf) - 1, buf, &size);
   if (!astOK) { astClearStatus; printf("%s: ERROR\n", what); return; }
   buf[size] = 0;
   printf("%s: MocLength=%d  \"%s\"\n", what, astGetI(moc, "MocLength"), buf);
}
static void circle(const char *name, int order, double lon, double lat, double r) {
   double c[2] = { lon*D2R, lat*D2R }; double rr = r*D2R;
   astBegin;
   AstCircle *reg = astCircle(astSkyFrame("System=ICRS"), 1, c, &rr, NULL, " ");
   AstMoc *moc = astMoc("MaxOrder=%d,MinOrder=%d", order, order);
   astAddRegion(moc, AST__OR, reg);
   show(name, moc);
   astEnd;
}
static void polygon(const char *name, int order, int n, const double *lonlat_deg) {
   double pts[20]; int i;
   for (i = 0; i < n; i++) { pts[i] = lonlat_deg[2*i]*D2R; pts[n+i] = lonlat_deg[2*i+1]*D2R; }
   astBegin;
   AstPolygon *reg = astPolygon(astSkyFrame("System=ICRS"), n, n, pts, NULL, " ");
   AstMoc *moc = astMoc("MaxOrder=%d,MinOrder=%d", order, order);
   astAddRegion(moc, AST__OR, reg);
   show(name, moc);
   astEnd;
}
int main(void) {
   astWatch(&status);
   /* Pattern 1: a Circle holding one or two cell centers. */
   circle("Circle 18 (ref 6/10856)", 6, 192.719351385607, 41.060787805297, 0.308376288760);
   circle("Circle 24 (ref 2/94)", 2, 83.331919418443, 18.685525660899, 5.970648192061);
   circle("Circle 125 (ref 1/12)", 1, 315.433348842595, 15.662538498444, 10.780356753419);
   circle("Circle 35 (ref 5/1752-1753)", 5, 110.038808383910, 53.644582635140, 0.957619110582);
   /* Pattern 2: a Circle of radius above 163 degrees at a low order. */
   circle("Circle 99 (ref all 12 at order 0)", 0, 323.815418800703, -25.780533514812, 177.227744403661);
   circle("Circle 1156 (ref 47 cells at order 1)", 1, 26.347743851150, 42.840239141986, 169.478097962997);
   /* Pattern 3: a Polygon missing a cell well inside it. */
   double p6[8] = {81.130375579587,-21.744536377465, 91.052274302442,-14.901680211699, 66.542064182840,-49.404740332017, 61.370959921045,-36.806319478113};
   polygon("Polygon 6 (ref 19 cells, port misses 4/1328)", 4, 4, p6);
   double p9[6] = {14.365360249650,-7.922937790268, 35.354606517536,-41.159315402027, 12.130838566840,-30.825303817202};
   polygon("Polygon 9 (ref 269 cells, port misses 6/35179)", 6, 3, p9);
   /* A cell missed although its parent has test points inside, because
      none of the cell's own corners is. */
   circle("Circle 1513 (ref 7/28582-28583, port misses 7/28582)", 7, 92.923226281739, 60.646537346093, 0.305329585319);
   double p16[8] = {95.913712861935,-3.290807615732, 157.837752954868,9.948940884479, 130.543632793875,-12.016531754481, 62.686950224087,-23.220119803674};
   polygon("Polygon 16 (ref 342 cells, port misses 5/6885)", 5, 4, p16);
   return status != 0;
}
