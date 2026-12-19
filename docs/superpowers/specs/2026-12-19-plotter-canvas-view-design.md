# The plotter's Canvas view, and `CanvasGrf` in graphics coordinates 0 to 1

Approved 2026-12-19.
It extends [the js-plot design](2026-12-19-js-plot-design.md), whose Stage 4 built the browser plotter on the npm package and whose Stage 5 added the WebGL view.

## Intent

The browser plotter (`web/plotter/`) is a demo of the npm package.
It should show each of the package's drawing backends on the same grid, with a switch that flicks between them: SVG and Canvas for a 2-D grid, and SVG, Canvas and WebGL for a 3-D grid.
Today the page draws only SVG, and WebGL for a 3-D grid; `CanvasGrf` ships in the package but nothing on the page uses it.

## Goals

- One "Drawn with" switch for every grid: SVG, Canvas and WebGL, with WebGL disabled for a 2-D grid.
  It leaves the camera bar, which stays for a 3-D grid only, so a 2-D grid has the switch too.
- The Canvas view is drawn by the package's `CanvasGrf`, in the Worker, on an `OffscreenCanvas` sized in device pixels, and handed to the page as an `ImageBitmap` without copying.
  A 2-D grid is drawn again through `CanvasGrf`; a 3-D grid's recorded scene is projected through it, and projected again as the view turns, as the SVG view does.
- Flicking is instant after the first switch: a view, once drawn for the current grid (and, in 3-D, the current view of it), is kept until the next edit or turn.
  The three views of a 3-D grid share the camera.
- The status line names the backend and its time, for example "Drawn with Canvas in 12 ms."
- The Canvas view looks like the other two: PLplot's colours on black, as `SvgGrf` and the WebGL view draw them, and text 14 CSS pixels high at `Size` 1.
- The 20 s time limit covers drawing on the canvas as it covers WebGL geometry; a Worker stopped at the limit leaves the page in the SVG view.
- A browser whose Workers have no `OffscreenCanvas` with a 2-D context gets the Canvas option disabled, with the reason in the status line and as the option's tooltip, as the WebGL option is when WebGL is missing or its Worker cannot measure text.

## The package change

Projecting a scene puts what it draws in graphics coordinates 0 to 1 each way, as `SvgGrf` takes them; `CanvasGrf` takes graphics coordinates as the canvas's pixels.
Projected through `CanvasGrf`, a scene is drawn inside one pixel, though the README names `CanvasGrf` as a backend to project through.

`CanvasGrf` gains the option `unitSquare`: when true, graphics coordinates 0 to 1 span the canvas each way, with y up, as `SvgGrf`'s span its image.
Positions convert, as do the boxes `textExtent` returns and the heights `charHeight` returns (along x for text with a vertical baseline, along y for horizontal).
The up vector of a text does not: it stays a direction on the canvas, and `scales` stays equal, as `SvgGrf` reads its up vectors and answers its scales.
`Scene.project` hands a backend its up vectors as directions in page pixels and requires them unscaled, so scaling them by the canvas's width and height, as PGPLOT's backend scales its up vectors by its axis scales, would tilt projected text on any canvas that is not square.
The default stays pixels, as code fitting a grid to a canvas in pixels uses it.
With the option, the page projects a 3-D grid onto a canvas exactly as onto its SVG image, which stretches graphics coordinates 0 to 1 over the image too.

A 2-D grid needs no option.
The page's 2-D SVG is drawn with `SvgGrf`'s `equalAspect`, which puts graphics coordinates 0 to 1 on the largest square inside a margin of four character heights, with characters 1/40 of the image's shorter side high, as PGPLOT lays a page out.
The Worker draws the Canvas view of a 2-D grid in pixels, with a Plot whose graphics box is the pixels that square gives the SVG's graphics box, and text of the same height, so the two views overlay.
This is the planner's call: stretching 0 to 1 over the canvas would not match the SVG's layout.

## Approaches

- **Chosen: draw in the Worker, send the bitmap.**
  The library stays off the page's thread, so a slow grid cannot freeze the page and the time limit can stop it, as for the other views.
- Rejected: draw with `CanvasGrf` on the page's thread.
  The library would run there, and the time limit could not stop a slow drawing.
- Rejected: hand the visible canvas to the Worker with `transferControlToOffscreen`.
  A canvas can be handed over once, and is lost whenever the time limit stops the Worker.
- For the coordinates, the user chose the `CanvasGrf` option over a `graphicsBox` option on `scene.project`.
  The option makes projecting onto a canvas the same as onto SVG in the TypeScript layer alone; the projection option would have changed the Rust binding.

## Left to the builder

- The request and reply messages between page and Worker, following the existing `project` and `webgl` ones.
- An edit still has the Worker draw the SVG, which is the fallback the time limit and errors show and costs little; the Canvas view, like WebGL, is drawn after it when it is the view shown.
  This is the builder's call, and differs from "an edit draws only the view shown" in the approved sketch only in that the SVG is always drawn.
- How the Worker keeps a 2-D grid's coordinate system between a draw and a later switch to Canvas.
- The page canvas's `bitmaprenderer` context and its CSS size.
