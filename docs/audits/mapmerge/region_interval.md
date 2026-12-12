# `Simplify` / `MapMerge` audit — Interval

C source: reference/starlink-ast/src/interval.c
Rust: crates/starlink-ast/src/regions/interval.rs
Audited: 2026-09-03 against pin 3e60abaa
Citations: verified against pin ab71e918
Extension points: classified

Uncited C steps:
- interval.c:658 (fn GetDefUnc) — `Local Variables:` is the local-variable declaration block, not a step
- interval.c:1163 (fn MapMerge) — `Local Variables:` is the local-variable declaration block, not a step
- interval.c:1304 (fn MergeInterval) — `Local Variables:` is the local-variable declaration block, not a step
- interval.c:3225 (fn Simplify) — `Local Variables:` is the local-variable declaration block, not a step

Four C bodies. `GetDefUnc` (`interval.c:670-740 (fn GetDefUnc)`) is the default
uncertainty: the equivalent Box's own default where the Interval is a Box, and
otherwise a Box spanning 1.0E-6 of each bounded axis interval. `MapMerge`
(`interval.c:1171-1260 (fn MapMerge)`) is the Region shape shared by every Region
class: self-simplify first, and only failing that merge with a neighbor, in
parallel only. `MergeInterval` (`interval.c:1347-1699 (fn MergeInterval)`) is the
merge it delegates a neighboring Region to — four arms, one per admissible
neighbor class. `Simplify` (`interval.c:3264-3605 (fn Simplify)`) simplifies the
equivalent Box where there is one, and otherwise re-defines the Interval within
its current Frame by way of a fully-bounded Box.

`Interval::get_def_unc` (`interval.rs:1484-1527 (fn get_def_unc)`) is `GetDefUnc`.
`Interval::map_merge` (`interval.rs:2072-2075 (fn map_merge)`) delegates to
`simplify::region_map_merge` (`mappings/simplify.rs:1805-1872 (fn region_map_merge)`),
which every Region shares. `Interval::region_merge`
(`interval.rs:1614-1801 (fn region_merge)`) is `MergeInterval`, and
`Interval::simplified` (`interval.rs:1973-2035 (fn simplified)`) is `Simplify`, with
its unbounded branch in `simplify_remapped`
(`interval.rs:699-953 (fn simplify_remapped)`).

`MergeInterval` shares its whole tail with `MergeBox` and `MergePointList`, so the
rows from each arm's constructor onwards cite `merge_util.rs`, where that tail
lives once.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | `GetDefUnc`: initialize the returned pointer | interval.c:670-672 (fn GetDefUnc) | -- | ceremony | n/a: the Rust returns `AstResult<DynRegion>`, so there is no sentinel to initialize |
| 2 | Check the global error status and bail out | interval.c:673-675 (fn GetDefUnc) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Get a pointer to the Interval structure | interval.c:676-678 (fn GetDefUnc) | -- | ceremony | n/a: the Rust method already has `&self` |
| 4 | If this Interval is equivalent to a Box, return that Box's default uncertainty | interval.c:679-684 (fn GetDefUnc) | interval.rs:1484-1487 (fn get_def_unc) | architecture | ported |
| 5 | Otherwise use a box covering 1.0E-6 of each axis interval, centered on the origin | interval.c:685-688 (fn GetDefUnc) | interval.rs:1489-1493 (fn get_def_unc) | architecture | ported |
| 6 | Get a pointer to the base Frame | interval.c:689-691 (fn GetDefUnc) | interval.rs:1494 (fn get_def_unc) | architecture | ported |
| 7 | Get the number of base Frame axes | interval.c:692-694 (fn GetDefUnc) | interval.rs:1493 (fn get_def_unc) | architecture | ported |
| 8 | Allocate arrays to hold the bounds of the uncertainty Box | interval.c:695-699 (fn GetDefUnc) | interval.rs:1496-1497 (fn get_def_unc) | ceremony | ported |
| 9 | Ensure the cached bounds are up to date | interval.c:700-702 (fn GetDefUnc) | interval.rs:1484 (fn get_def_unc) | architecture | ported |
| 10 | Do each axis in turn | interval.c:703-705 (fn GetDefUnc) | interval.rs:1500 (fn get_def_unc) | architecture | ported |
| 11 | Where the axis has both limits, use 1.0E-6 of their difference about their mean, falling back to a fraction of the center when that difference is zero | interval.c:706-718 (fn GetDefUnc) | interval.rs:1503-1510 (fn get_def_unc) | architecture | ported |
| 12 | Otherwise use zero for both bounds | interval.c:719-725 (fn GetDefUnc) | interval.rs:1511-1517 (fn get_def_unc) | architecture | ported |
| 13 | Create the Box | interval.c:726-729 (fn GetDefUnc) | interval.rs:1520-1522 (fn get_def_unc) | architecture | ported |
| 14 | Free the bounds arrays and the base Frame | interval.c:730-735 (fn GetDefUnc) | -- | ceremony | n/a: owned values are dropped |
| 15 | Return NULL if an error occurred | interval.c:736-738 (fn GetDefUnc) | -- | ceremony | n/a: an error is a `Result::Err`, not a value to be annulled alongside one |
| 16 | Return the required pointer | interval.c:739-740 (fn GetDefUnc) | interval.rs:1520 (fn get_def_unc) | architecture | ported |
| 17 | `MapMerge`: initialize the result and the merged-pair index | interval.c:1171-1174 (fn MapMerge) | -- | ceremony | n/a: the Rust signature returns `Option<usize>`, so "no change" is `None` rather than a sentinel index |
| 18 | Check the global error status and bail out | interval.c:1175-1177 (fn MapMerge) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 19 | Get a pointer to the Interval | interval.c:1178-1180 (fn MapMerge) | -- | ceremony | n/a: the Rust function already has `this: &dyn Region` |
| 20 | Banner: first see whether the Interval reduces on its own, without reference to its neighbors | interval.c:1181-1184 (fn MapMerge) | -- | ceremony | n/a: a section banner, not a step |
| 21 | Simplify the Interval, assuming a changed pointer means something happened | interval.c:1185-1188 (fn MapMerge) | mappings/simplify.rs:1819-1820 (fn region_map_merge) | architecture | ported |
| 22 | Annul the Interval pointer in the list, replace it with the new Region, and mark it forward | interval.c:1189-1195 (fn MapMerge) | mappings/simplify.rs:1821 (fn region_map_merge) | architecture | ported |
| 23 | Return the index of the first modified element | interval.c:1196-1199 (fn MapMerge) | mappings/simplify.rs:1822 (fn region_map_merge) | architecture | ported |
| 24 | Failing that, merge with the Regions on either side — which is possible in parallel only | interval.c:1200-1204 (fn MapMerge) | mappings/simplify.rs:1832 (fn region_map_merge) | architecture | ported |
| 25 | Annul the unwanted simplified pointer | interval.c:1205-1206 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped |
| 26 | Attempt to merge the Interval with its lower neighbor, if that neighbor is a Region | interval.c:1207-1215 (fn MapMerge) | mappings/simplify.rs:1835-1849 (fn region_map_merge) | architecture | ported |
| 27 | Failing that, attempt the upper neighbor the same way | interval.c:1216-1226 (fn MapMerge) | mappings/simplify.rs:1853-1868 (fn region_map_merge) | architecture | ported |
| 28 | Act only if one of the two produced a merged Region | interval.c:1227-1229 (fn MapMerge) | mappings/simplify.rs:1843 (fn region_map_merge),1846 (fn region_map_merge) | architecture | ported |
| 29 | Annul the first of the two Mappings, replace it with the merged Region, and clear its invert flag | interval.c:1230-1235 (fn MapMerge) | mappings/simplify.rs:702 (fn replace_pair_with) | architecture | ported |
| 30 | Annul the second and shuffle the rest of the list down to fill the gap | interval.c:1236-1243 (fn MapMerge) | mappings/simplify.rs:702 (fn replace_pair_with) | architecture | ported |
| 31 | Clear the vacated element at the end | interval.c:1244-1247 (fn MapMerge) | -- | ceremony | n/a: the list is a `Vec`, so the removed entry leaves no slot to blank |
| 32 | Decrement the Mapping count and return the index of the first modified element | interval.c:1248-1253 (fn MapMerge) | mappings/simplify.rs:1845 (fn region_map_merge),1848 (fn region_map_merge) | architecture | ported |
| 33 | In series, annul the simplified pointer and do nothing | interval.c:1254-1257 (fn MapMerge) | -- | ceremony | n/a: owned values are dropped, and the series case falls through to `None` |
| 34 | Return the result | interval.c:1258-1260 (fn MapMerge) | mappings/simplify.rs:1871 (fn region_map_merge) | architecture | ported |
| 35 | `MergeInterval`: initialize the returned pointer and the bounds arrays | interval.c:1347-1351 (fn MergeInterval) | -- | ceremony | n/a: the Rust returns `Option<DynMapping>`, so "no merge" is `None` |
| 36 | Check the local error status and bail out | interval.c:1352-1354 (fn MergeInterval) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 37 | Both Regions must agree on Closed, and either both or neither must have a defined uncertainty | interval.c:1355-1361 (fn MergeInterval) | interval.rs:1619-1623 (fn region_merge) | architecture | ported |
| 38 | Get the Negated attributes of the two Regions | interval.c:1362-1365 (fn MergeInterval) | interval.rs:1625 (fn region_merge) | architecture | ported |
| 39 | Get the number of axes in the two supplied Regions | interval.c:1366-1369 (fn MergeInterval) | interval.rs:1626-1627 (fn region_merge) | architecture | ported |
| 40 | Get the number of axes the combination will have | interval.c:1370-1373 (fn MergeInterval) | interval.rs:1634 (fn region_merge) | architecture | ported |
| 41 | Get the base Frames from the two Region FrameSets | interval.c:1374-1378 (fn MergeInterval) | interval.rs:1719-1720 (fn region_merge) | architecture | ported |
| 42 | Combine them into a single CmpFrame, in the requested order, for use in creating any new Region | interval.c:1379-1384 (fn MergeInterval) | interval.rs:1715-1719 (fn region_merge) | architecture | ported |
| 43 | Annul the two base Frame pointers | interval.c:1385-1387 (fn MergeInterval) | -- | ceremony | n/a: owned values are dropped |
| 44 | Indicate we do not yet have a merged Region | interval.c:1388-1390 (fn MergeInterval) | -- | ceremony | n/a: the Rust builds an `Option<MergedRegion>`, so "no merge yet" is the `None` any arm can return |
| 45 | First attempt to merge with another Interval, which needs both Intervals un-negated | interval.c:1391-1394 (fn MergeInterval) | interval.rs:1645-1650 (fn region_merge) | architecture | ported |
| 46 | Allocate memory to store the bounds of the returned Interval | interval.c:1395-1398 (fn MergeInterval) | -- | ceremony | n/a: a `Vec` grows as the bounds are appended |
| 47 | Copy the limits from the two supplied Intervals into those arrays, in the requested order | interval.c:1399-1408 (fn MergeInterval) | interval.rs:1651-1652 (fn region_merge),1324-1335 (fn set_closed) | architecture | ported |
| 48 | Create the new Interval, initially with no uncertainty | interval.c:1409-1412 (fn MergeInterval) | merge_util.rs:163-167 (fn finish_region_merge) | architecture | ported |
| 49 | Free the bounds arrays | interval.c:1413-1416 (fn MergeInterval) | -- | ceremony | n/a: owned values are dropped |
| 50 | Now attempt to merge with a Box, giving an Interval, which needs both Regions un-negated | interval.c:1417-1420 (fn MergeInterval) | interval.rs:1655-1659 (fn region_merge) | architecture | ported |
| 51 | Allocate memory to store the bounds of the returned Interval | interval.c:1421-1424 (fn MergeInterval) | -- | ceremony | n/a: a `Vec` grows as the bounds are appended |
| 52 | Get the bounds from the Interval into its part of those arrays | interval.c:1425-1431 (fn MergeInterval) | interval.rs:1661-1662 (fn region_merge) | architecture | ported |
| 53 | Copy the center and corner from the supplied Box into the other part | interval.c:1432-1442 (fn MergeInterval) | interval.rs:1660 (fn region_merge) | architecture | ported |
| 54 | Convert those center and corner positions into upper and lower bounds, swapping any pair the conversion inverts | interval.c:1443-1454 (fn MergeInterval) | box_region.rs:980 (fn reg_base_box) | architecture | ported |
| 55 | Create the new Interval, initially with no uncertainty | interval.c:1455-1458 (fn MergeInterval) | merge_util.rs:163-167 (fn finish_region_merge) | architecture | ported |
| 56 | Free the bounds arrays | interval.c:1459-1462 (fn MergeInterval) | -- | ceremony | n/a: owned values are dropped |
| 57 | Now attempt to merge with a NullRegion, giving an Interval; the NullRegion must be negated and the Interval must not | interval.c:1463-1466 (fn MergeInterval) | interval.rs:1665-1669 (fn region_merge) | architecture | ported |
| 58 | Allocate memory to store the bounds of the returned Interval | interval.c:1467-1470 (fn MergeInterval) | -- | ceremony | n/a: a `Vec` grows as the bounds are appended |
| 59 | Copy the Interval's limits in and store bad values on the NullRegion's axes, marking them unbounded | interval.c:1471-1486 (fn MergeInterval) | interval.rs:1671-1673 (fn region_merge) | architecture | ported |
| 60 | Create the new Interval, initially with no uncertainty | interval.c:1487-1490 (fn MergeInterval) | merge_util.rs:163-167 (fn finish_region_merge) | architecture | ported |
| 61 | Free the bounds arrays | interval.c:1491-1494 (fn MergeInterval) | -- | ceremony | n/a: owned values are dropped |
| 62 | Now attempt to merge with a PointList, giving a PointList, which needs both Regions un-negated | interval.c:1495-1498 (fn MergeInterval) | interval.rs:1676-1681 (fn region_merge) | architecture | ported |
| 63 | Get the Interval's own base bounding box into the two bounds arrays | interval.c:1499-1504 (fn MergeInterval) | interval.rs:1693 (fn region_merge) | architecture | ported |
| 64 | Get the size of the Interval's base-Frame uncertainty into its own two arrays | interval.c:1505-1510 (fn MergeInterval) | interval.rs:1694-1695 (fn region_merge) | architecture | ported |
| 65 | Refuse the merge unless the Interval's half-width is under a quarter of the uncertainty width on every axis, replacing the lower bounds with the axis centers as it goes | interval.c:1511-1528 (fn MergeInterval) | interval.rs:1697-1703 (fn region_merge) | architecture | ported |
| 66 | Go on to create a new PointList only if the Interval is a point | interval.c:1529-1531 (fn MergeInterval) | interval.rs:1700 (fn region_merge) | architecture | ported |
| 67 | Get a PointSet holding the supplied PointList's axis values, its point count and pointers to its arrays | interval.c:1532-1538 (fn MergeInterval) | interval.rs:1705-1708 (fn region_merge) | architecture | ported |
| 68 | Create a new PointSet with room for the same points but the extra axes, and get pointers to its arrays | interval.c:1539-1543 (fn MergeInterval) | interval.rs:1638 (fn region_merge) | architecture | ported |
| 69 | Copy the PointList axis values into the new PointSet, in the requested order | interval.c:1544-1553 (fn MergeInterval) | interval.rs:1637-1647 (fn region_merge),1660 (fn region_merge) | architecture | ported |
| 70 | Add the axis values the Interval defines to every point | interval.c:1554-1559 (fn MergeInterval) | interval.rs:1702 (fn region_merge),1660 (fn region_merge) | architecture | ported |
| 71 | Create the new PointList, initially with no uncertainty | interval.c:1560-1564 (fn MergeInterval) | merge_util.rs:173-177 (fn finish_region_merge) | architecture | ported |
| 72 | Free the two PointSets | interval.c:1565-1569 (fn MergeInterval) | -- | ceremony | n/a: owned values are dropped |
| 73 | Free the bounds arrays and the uncertainty | interval.c:1570-1577 (fn MergeInterval) | -- | ceremony | n/a: owned values are dropped |
| 74 | If a new Region was created above, propagate the supplied Region's remaining attributes to it | interval.c:1578-1582 (fn MergeInterval) | merge_util.rs:151-160 (fn finish_region_merge) | architecture | ported |
| 75 | Ensure the Negated attribute the constructors set is not the one the overlay left | interval.c:1583-1587 (fn MergeInterval) | merge_util.rs:158 (fn finish_region_merge) | architecture | ported |
| 76 | Assign the new Region an uncertainty only when both supplied Regions have one | interval.c:1588-1591 (fn MergeInterval) | merge_util.rs:301-303 (fn combine_uncertainties) | architecture | ported |
| 77 | Get the base-Frame uncertainties from the two supplied Regions | interval.c:1592-1595 (fn MergeInterval) | interval.rs:1759-1762 (fn region_merge) | architecture | ported |
| 78 | Combine them into a single Prism, in the correct order | interval.c:1596-1602 (fn MergeInterval) | merge_util.rs:304 (fn combine_uncertainties),306 (fn combine_uncertainties) | architecture | ported |
| 79 | Attempt to simplify the Prism | interval.c:1603-1605 (fn MergeInterval) | merge_util.rs:304 (fn combine_uncertainties) | architecture | ported |
| 80 | Use the simplified Prism as the uncertainty for the returned Region | interval.c:1606-1608 (fn MergeInterval) | merge_util.rs:180-182 (fn finish_region_merge) | architecture | ported |
| 81 | Free the uncertainty resources | interval.c:1609-1615 (fn MergeInterval) | -- | ceremony | n/a: owned values are dropped |
| 82 | Get the current Frames from the two Region FrameSets and combine them into one CmpFrame | interval.c:1616-1626 (fn MergeInterval) | interval.rs:1722-1728 (fn region_merge) | architecture | ported |
| 83 | Get the two base-to-current Mappings and combine them into one parallel CmpMap connecting the two combined Frames | interval.c:1627-1640 (fn MergeInterval) | interval.rs:1737-1758 (fn region_merge) | architecture | ported |
| 84 | Map the new Region into the new current Frame | interval.c:1641-1643 (fn MergeInterval) | merge_util.rs:181 (fn finish_region_merge) | architecture | ported |
| 85 | The result's FillFactor is the product of the two supplied FillFactors, set only when either was set | interval.c:1644-1650 (fn MergeInterval) | merge_util.rs:72-74 (fn apply_merge_scaling_to) | architecture | ported |
| 86 | Scale the result's MeshSize only when either supplied MeshSize was set | interval.c:1651-1658 (fn MergeInterval) | merge_util.rs:76 (fn apply_merge_scaling_to) | architecture | ported |
| 87 | Get the two MeshSize values, then clear them so the defaults are returned | interval.c:1659-1666 (fn MergeInterval) | merge_util.rs:77-78 (fn apply_merge_scaling_to) | architecture | ported |
| 88 | Form each Region's ratio of used to default MeshSize | interval.c:1667-1671 (fn MergeInterval) | merge_util.rs:79-80 (fn apply_merge_scaling_to) | architecture | ported |
| 89 | Set the result's MeshSize to its own default scaled by the product of the two ratios | interval.c:1672-1675 (fn MergeInterval) | merge_util.rs:81-82 (fn apply_merge_scaling_to) | architecture | ported |
| 90 | Re-instate the original MeshSize values on the supplied Regions | interval.c:1676-1681 (fn MergeInterval) | -- | ceremony | n/a: nothing was cleared on the supplied Regions, so there is nothing to restore |
| 91 | Free the Frame, Mapping and intermediate-Region resources | interval.c:1682-1690 (fn MergeInterval) | -- | ceremony | n/a: owned values are dropped |
| 92 | Free the combined base Frame | interval.c:1691-1694 (fn MergeInterval) | -- | ceremony | n/a: owned values are dropped |
| 93 | Annul the returned pointer if an error occurred | interval.c:1695-1697 (fn MergeInterval) | -- | ceremony | n/a: an error is a `Result::Err`, and owned values are dropped |
| 94 | Return the result | interval.c:1698-1699 (fn MergeInterval) | merge_util.rs:187 (fn finish_region_merge) | architecture | ported |
| 95 | `Simplify`: initialize the returned pointer | interval.c:3264-3266 (fn Simplify) | -- | ceremony | n/a: the Rust returns `AstResult<(DynMapping, bool)>`, so there is no sentinel to initialize |
| 96 | Check the global error status and bail out | interval.c:3267-3269 (fn Simplify) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 97 | Get a pointer to the supplied Region structure | interval.c:3270-3272 (fn Simplify) | -- | ceremony | n/a: the Rust method already has `&self` |
| 98 | Get a pointer to the supplied Interval structure | interval.c:3273-3275 (fn Simplify) | -- | ceremony | n/a: the Rust method already has `&self` |
| 99 | If this Interval is equivalent to a Box, simplify that Box and return the result | interval.c:3276-3281 (fn Simplify) | interval.rs:1975-1974 (fn simplified) | architecture | ported |
| 100 | Otherwise use the implementation appropriate for unbounded intervals | interval.c:3282-3285 (fn Simplify) | interval.rs:1973 (fn simplified) | architecture | ported |
| 101 | Invoke the parent Region Simplify, which simplifies the encapsulated FrameSet and uncertainty | interval.c:3286-3290 (fn Simplify) | interval.rs:1979 (fn simplified) | architecture | ported |
| 102 | Note whether any simplification took place, from whether the returned pointer changed | interval.c:3291-3295 (fn Simplify) | interval.rs:1993 (fn simplified) | architecture | ported |
| 103 | Attempt the re-definition only when the base-to-current Mapping is not a UnitMap | interval.c:3296-3300 (fn Simplify) | interval.rs:1995-2000 (fn simplified) | architecture | ported |
| 104 | Copy the base-Frame bounds, giving a complete box by replacing any missing limit with an arbitrary non-bad value | interval.c:3301-3315 (fn Simplify) | interval.rs:708-734 (fn simplify_remapped) | architecture | ported |
| 105 | Ensure a good upper bound on each axis, from the lower bound's sign where there is one | interval.c:3316-3331 (fn Simplify) | interval.rs:714-724 (fn simplify_remapped) | architecture | ported |
| 106 | Ensure a good lower bound on each axis the same way | interval.c:3332-3346 (fn Simplify) | interval.rs:725-733 (fn simplify_remapped) | architecture | ported |
| 107 | Transform the box corners into the current Frame and back, then widen the box to enclose both the original and the returned positions | interval.c:3347-3377 (fn Simplify) | interval.rs:740-764 (fn simplify_remapped) | architecture | ported |
| 108 | Limit the box to the Interval's own limits, handling an excluded axis by collapsing to whichever side is wider | interval.c:3378-3405 (fn Simplify) | interval.rs:769-802 (fn simplify_remapped) | architecture | ported |
| 109 | Ensure the two bounds on each axis are not equal | interval.c:3406-3414 (fn Simplify) | interval.rs:804-809 (fn simplify_remapped) | architecture | ported |
| 110 | Create a Box on the base Frame from the box found above, carrying the Interval's base-Frame uncertainty where it has one | interval.c:3415-3420 (fn Simplify) | interval.rs:815-832 (fn simplify_remapped) | architecture | ported |
| 111 | Modify that Box so it has the same current Frame as this Interval | interval.c:3421-3424 (fn Simplify) | interval.rs:833-834 (fn simplify_remapped) | architecture | ported |
| 112 | Try simplifying the Box | interval.c:3425-3427 (fn Simplify) | interval.rs:834 (fn simplify_remapped) | architecture | ported |
| 113 | Proceed only if the Box was simplified | interval.c:3428-3430 (fn Simplify) | interval.rs:842-844 (fn simplify_remapped) | architecture | ported |
| 114 | Return the simplified Box where it is a NullRegion | interval.c:3431-3436 (fn Simplify) | interval.rs:845-847 (fn simplify_remapped) | architecture | ported |
| 115 | Otherwise act where it is a Box or an Interval | interval.c:3437-3439 (fn Simplify) | interval.rs:848-853 (fn simplify_remapped) | architecture | ported |
| 116 | Get the bounds of the simplified Region, from its defining points for an Interval and from its base bounding box for a Box | interval.c:3440-3456 (fn Simplify) | interval.rs:849-855 (fn simplify_remapped) | architecture | ported |
| 117 | Create a PointSet holding one point per axis of the simplified Box, plus an extra | interval.c:3457-3462 (fn Simplify) | interval.rs:869 (fn simplify_remapped) | architecture | ported |
| 118 | Put its lower bounds in the first point and displace each remaining point along one axis by that axis's box length | interval.c:3463-3475 (fn Simplify) | interval.rs:870-875 (fn simplify_remapped) | architecture | ported |
| 119 | Transform that PointSet into this Interval's base Frame with the inverse Mapping | interval.c:3476-3481 (fn Simplify) | interval.rs:876 (fn simplify_remapped) | architecture | ported |
| 120 | For each current Frame axis, find the base Frame axis with the largest increment between the two corresponding base positions | interval.c:3482-3506 (fn Simplify) | interval.rs:879-896 (fn simplify_remapped) | architecture | ported |
| 121 | A zero largest increment means the axis is absent from the base Frame, so give it equal limits at the center | interval.c:3507-3522 (fn Simplify) | interval.rs:898-906 (fn simplify_remapped) | architecture | ported |
| 122 | Otherwise transfer the base Frame axis's missing limits to the current Frame axis | interval.c:3523-3529 (fn Simplify) | interval.rs:907-915 (fn simplify_remapped) | architecture | ported |
| 123 | Where the original limits were equal, make the new limits equal too | interval.c:3530-3535 (fn Simplify) | interval.rs:916-917 (fn simplify_remapped) | architecture | ported |
| 124 | Where the original interval was an inclusion, keep the new one an inclusion by swapping the limits if required | interval.c:3536-3544 (fn Simplify) | interval.rs:918-922 (fn simplify_remapped) | architecture | ported |
| 125 | Where it was an exclusion, keep the new one an exclusion the same way | interval.c:3545-3556 (fn Simplify) | interval.rs:923-926 (fn simplify_remapped) | architecture | ported |
| 126 | Create the simplified Interval from those current Frame limits, carrying the current-Frame uncertainty, and use it in place of the original | interval.c:3557-3565 (fn Simplify) | interval.rs:930-951 (fn simplify_remapped) | architecture | ported |
| 127 | Free the two PointSets and the simplified bounds arrays | interval.c:3566-3573 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 128 | Free the Frames, the two Boxes, the simplified Region and the bounds arrays | interval.c:3574-3583 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 129 | Free the base-to-current Mapping | interval.c:3584-3586 (fn Simplify) | -- | ceremony | n/a: owned values are dropped |
| 130 | If anything simplified, overlay the supplied Region's attributes onto the result and return it; otherwise return a clone of the supplied pointer | interval.c:3587-3600 (fn Simplify) | interval.rs:2013-2030 (fn simplified) | architecture | ported |
| 131 | Annul the returned pointer if an error occurred | interval.c:3601-3603 (fn Simplify) | -- | ceremony | n/a: an error is a `Result::Err`, and owned values are dropped |
| 132 | Return the result | interval.c:3604-3605 (fn Simplify) | interval.rs:2027 (fn simplified),1621 (fn region_merge) | architecture | ported |

## Rows 11 and 12 — the guard the base class gets wrong

Interval tests `lb != -f64::MAX && ub != f64::MAX`
(`interval.rs:1503 (fn get_def_unc)`), which is the correct rendering of C's
`±DBL_MAX` test in both directions. The base-class `default_bounding_box_unc` uses
`is_bad` instead and so misses the upper case — see PLAN.md §10.12. This class is
the reference for what that guard should look like.

## Row 99 — the Box path comes first, and it hands the Box to the simplifier

C dispatches on Box-equivalence before doing any remap work, and the port keeps
that order (`interval.rs:1975-1974 (fn simplified)`). The condition is C's: every
resolved limit finite, every axis sharing axis 1's included/excluded orientation,
and axis 1 including rather than excluding its interval. A Negated Interval still
yields a Box — C negates the Box (`interval.c:543 (fn Cache)`) rather than
declining — and the Interval's `Closed` value transfers with an explicit
`astSetClosed` (`interval.c:546 (fn Cache)`).

What the branch returns is `astSimplify( box )`, not the Box. That matters
because `Cache` builds the Box in the **base** Frame and, when the base→current
Mapping is not a UnitMap, maps it into the current Frame with `astMapRegion`
(`interval.c:529-533 (fn Cache)`) — which extends the Box's FrameSet rather than
moving its points. The Mapping therefore reaches `Box::Simplify`, which is what
re-expresses the bounds in the current Frame's units. A reclassification that
labeled the base-Frame numbers with the current Frame and returned would drop
that Mapping; PLAN.md §10.25 records what such a divergence costs.

C applies no `astRegOverlay` on this branch, so nothing from the Interval is
carried onto the result beyond what `Cache` put on the Box.

## Rows 9 and 99 and the `reg_pins_mask` delegation — one `Cache`

`Cache` populates two things: the resolved limit arrays and, conditionally, the
equivalent Box. Three C bodies read them — `Simplify`
(`interval.c:3278 (fn Simplify)`), `GetDefUnc` (`interval.c:680 (fn GetDefUnc)`,
`interval.c:702 (fn GetDefUnc)`) and `RegPins` (`interval.c:2762 (fn RegPins)`) —
so `Interval::cache` returns the pair of arrays alongside the optional Box and all
three call sites take it from there. `interval.rs:597-684 (fn cache)` is the only
copy of the classification, reached from `interval.rs:1207 (fn reg_pins_mask)`,
`interval.rs:1484 (fn get_def_unc)` and `interval.rs:1975 (fn simplified)`.

## Rows 104 to 109 — arbitrary limits, then reined back in

The re-definition has to transform a *bounded* box, so C fills each missing limit
with an arbitrary value, transforms, and then limits the result back to the
Interval's real limits. Skipping the second half would widen the Interval; the
port does both (`interval.rs:706-810 (fn simplify_remapped)`).

## Row 110 — the Box carries the Interval's base-Frame uncertainty

C reads `astGetUncFrm( new, AST__BASE )` and hands it to `astBox`
(`interval.c:3417 (fn Simplify)`), so the Box whose simplification decides the
whole branch is built with the Interval's uncertainty rather than with none. That
matters twice: `Box::Simplify` consults the uncertainty when deciding what the Box
reduces to, and `astRegOverlay` never installs an uncertainty of its own — its
only uncertainty action is to *clear* one (`region.c:10252 (fn RegOverlay)`) — so a
Box built without it stays without it. The port passes the same Region
(`interval.rs:826-832 (fn simplify_remapped)`), read through `get_unc_frm`
(`regions/mod.rs:1464 (fn get_unc_frm)`), which is `astGetUncFrm`.

## Rows 113 and 114 — "was it simplified?"

C compares pointers: `sreg != box2` (`interval.c:3429 (fn Simplify)`) is true
whenever `astSimplify` returned anything other than a clone of what it was given.
`simplify_reporting_change` reports the same thing, and the port uses it
(`interval.rs:835 (fn simplify_remapped)`,711); a Box that did not simplify is C's
`else` at `interval.c:3582 (fn Simplify)`.

A NullRegion that results is the answer in its own right
(`interval.rs:845-847 (fn simplify_remapped)`): C clones it over `new` and sets
`simpler` (`interval.c:3431-3435 (fn Simplify)`). It is already expressed in the
current Frame, so there are no limits to recover and no axis correspondence to
work out.

## Rows 63 to 66 — the PointList arm measures the Interval

Attaching one constant per Interval axis to every point is equivalent only when
the Interval is a point, so C reads its base bounding box
(`interval.c:1503 (fn MergeInterval)`), reads its base-Frame uncertainty into two
arrays of their own (`interval.c:1509 (fn MergeInterval)`), and refuses the merge
on any axis whose half-width exceeds a quarter of the uncertainty width
(`interval.c:1520-1521 (fn MergeInterval)`) — the test `MergeBox` applies to a
Box's half-width. The axis values the merged PointList receives are the centers
of the Interval's own axes (`interval.c:1525 (fn MergeInterval)`).

`interval.rs:1693-1703 (fn region_merge)` is that test and those values. Only an
unbounded Interval reaches the branch with non-zero width, because a bounded one
simplifies to a Box first and `MergeBox` merges a Box that is a point, so the arm
can only ever refuse; a missing limit is stored as `±f64::MAX` and fails any
width test. `neg_interval_unbounded_pointlist` pins the refusal.

C read the uncertainty over the arrays holding the Interval's own bounds until
`9916e19e`, so the width test subtracted a bound from itself and the constants
were the center of the uncertainty Region; `docs/issues/c-library-quirks.md`
carries the history.

## Rows 74 and 75 — the constructor sets Negated, then the overlay is undone

Every arm's constructor builds an un-negated Region, and `astRegOverlay` would
copy the supplied Interval's `Negated` onto it, so C clears it again
(`interval.c:1586 (fn MergeInterval)`). The port never sets it in the first place:
`finish_region_merge` takes `negated: false` from the caller
(`interval.rs:1783 (fn region_merge)`) and applies it with the rest of the overlay
(`merge_util.rs:158 (fn finish_region_merge)`). The arms that require a negated
neighbor — the NullRegion arm at `interval.c:1465 (fn MergeInterval)` — encode
that negation in the bounds they build, not in the result's flag.
