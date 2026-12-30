`Plot` is a FrameSet that draws coordinate grids, borders, curves, markers and text.
Each drawing method is given the graphics backend to draw with: `SvgGrf`, which makes an SVG document, `CanvasGrf`, or any object with the methods of the `Grf` interface.
What a backend throws is thrown by the drawing method, and the Plot can still be used.
