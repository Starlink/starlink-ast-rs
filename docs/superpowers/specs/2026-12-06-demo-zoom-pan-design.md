# Design: zoom and pan in the demo's sky view

Date: 2026-12-06.
Branch: `u/timj/demo-zoom-pan`, off main.
Status: approved 2026-12-06 (a short design; the change is small).

## Intent

The STC-S view of `ast-plot-demo` draws a Region's MOC cells at orders up to 12, where a cell is a few pixels across on a window-sized plot.
Checking the smallest cells by eye, for the port's boundary-descent work and against the CDS bracket, needs the picture enlarged about a point of interest and moved under the pointer.
The wheel zooms, dragging pans, as in the 3-D view.

## Goals

- Wheel zoom about the pointer, drag pan and a double-click reset in the 2-D views, the STC-S sky and the plain Plot grids alike, with the 3-D view's step (1.1-fold per 50 points of scroll) and a zoom range of 1 to 50 times.
- The view survives changes of order, layers and attributes, so a spot can be zoomed into and the order raised to see the smaller cells appear there, and resets when the case changes.
- Dragging and zooming cost no rebuild of the plot or the Mocs: the shapes drawn for the panel are mapped point by point.
- The status line names the zoom factor.

## Non-goals

- Re-laying out the grid, its ticks or its labels for the visible window; when zoomed in the labels drift off-screen with the grid's edges, and the status line's factor says where the view is.
- Touch or keyboard gestures.

## Approaches

1. **Point-wise map of the painted shapes** (chosen). The plot and layers are drawn as today for the panel, and every shape's positions are scaled about the zoom center and shifted by the pan, with stroke widths, marker radii and text sizes left as they are; the painter is clipped to the panel. Free per frame; lines stay one pixel wide at any zoom.
2. **egui's own `Shape::transform`.** One call, but it scales stroke widths with the picture, so a one-pixel cell outline is ten pixels at ten times. Not chosen.
3. **Re-plot through AST with an enlarged graphics box.** The grid would be drawn for an off-screen box, its labels placed at edges the viewer cannot see, and the plot and the cell polygons would be rebuilt on every wheel step and every frame of a drag (0.12 s at order 12). Not chosen.

## The design

The view state is a zoom factor and a pan offset in panel points, one for the 2-D picture whichever kind it is, reset when a case is selected.
A wheel event over the panel multiplies the factor by 1.1 to the power of the scroll in 50-point units (positive scroll zooms in), clamped to 1 to 50, and adjusts the pan so the sky point under the pointer stays under it.
A drag adds its delta to the pan; a double-click resets both.
The pan is clamped so the picture's edge never passes the panel's edge, to `(zoom - 1)` times half the panel size on each axis, which makes the pan 0 when the factor is 1 and keeps the panel from showing only blank.
The map applied to each shape is `p' = c + zoom * (p - c) + pan` for every position `p`, where `c` is the panel's center; stroke widths, radii and font sizes are untouched, and the painter uses the panel as its clip rectangle.
The map covers every shape kind the drawing produces: paths and line segments, circles (markers), rectangles, meshes (cell fills) and text (labels).
The status line gains "; zoom N.N×" when the factor is not 1, the status line's own clause separator; with the MOC off, when the line is otherwise empty, it reads "zoom N.N×" alone.
A Plot grid case has no status line of its own, so one appears, reading "zoom N.N×", only while the factor is not 1.
The README's STC-S section describes the gestures beside the existing controls.

## Tests

- The view after a scroll and after a drag are pure functions, tested for the step, the clamp, the reset at factor 1, and the invariant that the point under the pointer is fixed by a zoom about it.
- The shape map is tested over one shape of each kind, checking positions move and widths, radii and font sizes do not.
- An app-level frame test zooms a case and checks the drawn cell polygons scale about the pointer and the status names the factor.
- The feel of the gestures is the user's check by eye, as with the 3-D view.

## Left to the builder

- The names and placement of the view-state type and the two pure functions, alongside the 3-D view's `zoom` and `orbit_after_drag`.
- Whether the clip is applied with `Painter::with_clip_rect` or by clipping the `Ui`.
