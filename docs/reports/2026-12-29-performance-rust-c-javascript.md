# Performance of AST in Rust, C and JavaScript

This report compares the speed of three ways to run AST: the Rust library in this repository, the C library, and the npm package, which is the Rust library compiled to WebAssembly.
It was written on 2026-12-29, when the Rust library had just been brought into step with version 9.7.0 of the C library, and is not updated for later versions.
The C library has [its own report](https://github.com/Starlink/ast/blob/v9.7.0/docs/reports/performance-9.7.0.md) on how version 9.7.0 was made faster than 9.6.0.

## Summary

- **Rust is about as fast as C for a whole image.**
  By its ordinary path, which treats AST's bad value as C does, it takes between 0.95 and 1.02 of the time of C for two real cameras.
  Finding the position on the sky of every pixel of a detector takes 0.84 seconds in Rust and 0.87 in C for the Wide Field Instrument of the Roman Space Telescope, and 0.76 and 0.74 for LSSTCam at the Rubin Observatory, with one thread of an Apple M4 Max.
  From the sky to pixels it takes 0.84 and 0.86 for Roman, and 1.63 and 1.72 for LSSTCam.
- **Rust has [a second path](#the-nan-path), for data that never holds the bad value, which takes 2 to 5 percent less time than the first for these cameras**, and 0.92 to 1.00 of the time of C.
  It was no slower for any image tested, to the precision of the measurements, and matrices gain most, up to 1.5 times.
- **Some single Mappings are slower in Rust**, by 5 to 36 percent on the ordinary path and up to 19 on the NaN path: [they are listed below](#where-rust-is-slower-than-c).
- **Rust is 5 to 10 times faster than C for a single position**, because it does far less to prepare each call.
- **WebAssembly makes the same code 1.7 to 1.9 times slower** for these two cameras.
  JavaScript takes 1.4 seconds for a Roman detector in either direction, and 1.30 to the sky and 2.99 to pixels for LSSTCam.
  It is still faster than C for fewer than about 250 Roman positions in a call, or about 30 LSSTCam ones.
- **WebAssembly's vector instructions, which the package does not use, would reduce that to 1.4 to 1.5 times.**
- The three agree on every position to within 2.2E-10 arcseconds on the sky, and 5E-10 pixels.

| Seconds for every pixel of one detector | Direction | Rust | Rust, NaN path | C | JavaScript | JavaScript, with vector instructions |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Roman WFI, 16.7 million pixels | To sky | 0.84 | 0.81 | 0.87 | 1.42 | 1.16 |
| | To pixels | 0.84 | 0.81 | 0.86 | 1.38 | 1.16 |
| LSSTCam, 16.3 million pixels | To sky | 0.76 | 0.74 | 0.74 | 1.30 | 1.06 |
| | To pixels | 1.63 | 1.59 | 1.72 | 2.99 | 2.33 |

## How the times were measured

- **Rust** is the development version of `starlink-ast` at commit `b52c4dfb`, built by Rust 1.101 with the ordinary release options.
- **C** is AST 9.7.0, built by Apple Clang 21 with CMake's ordinary release options (`-O3 -DNDEBUG`).
- **JavaScript** is the npm package built from the same commit by `tools/build_js.sh`, in Node 26.15, whose JavaScript engine is that of Chrome.
- The computer is a laptop with an Apple M4 Max processor, in macOS's High Power Mode, in which one thread ran at about 4.0 GHz.
  In Low Power Mode, which holds it at 2.6 GHz, every engine took about 1.55 times as long and the ratios between them were the same.
- The engines were run in turn, five times each.
  Each time in the tables is the median.
  Half of the times varied by less than 6 percent over the five runs, and 90 percent by less than 14, so smaller differences mean little.
- One thread is used.
- Each transformation is the simplified Mapping between the pixels and the sky, as a program that transforms many positions should use.
  The positions are a square grid that covers the image.

Unless stated otherwise, times are nanoseconds for each position when 65536 are transformed in one call.

The Rust library has two paths, which give the same results:

- The ordinary path, `transform_into`, follows the C library.
  A position with no value holds the number `AST__BAD`, and each step tests for it.
  It is the path to compare with C, and the one that data made for the C library needs.
  "Rust" alone means this path.
- The NaN path, `transform_into_nan`, is for data that never holds `AST__BAD`, and marks a position with no value by NaN.
  Arithmetic carries a NaN through by itself, so many of the tests are not needed.

**JavaScript uses the NaN path**, so the cost of WebAssembly is found by comparing it with the NaN path in Rust.

## Two real cameras

These are the two images of the C library's report.

- **The Wide Field Instrument of the Roman Space Telescope**: 4088 x 4088 pixels, with a distortion that is a polynomial of degree 5.
- **LSSTCam, the camera of the Vera C. Rubin Observatory**: one of its 189 detectors, with 4072 x 4000 pixels, whose distortion is a polynomial and a cubic spline.
  The spline has to be inverted by iteration to go from the sky to pixels.

![Four charts of the millions of positions transformed each second by the two paths in Rust, by C and by JavaScript, against the number in a call, for the Roman and LSSTCam images in each direction. All rise with the number of positions up to about 4096 and are then constant up to 16 million. There, the ordinary path in Rust, the NaN path and C reach 19.8, 20.6 and 19.2 for Roman to the sky, 19.8, 20.7 and 19.4 to pixels, 21.6, 22.0 and 22.0 for LSSTCam to the sky, and 10.0, 10.3 and 9.5 to pixels. JavaScript reaches 11.8, 12.1, 12.5 and 5.4. For small calls Rust is the fastest, by either path, and C is the slowest.](2026-12-29-performance-cameras.svg)

- **The speed is the same for 16 thousand positions as for 16 million**, in all three.
  They work through the positions in batches, so a program does not have to divide an image to make them efficient.
- **In JavaScript it is worth dividing a large image all the same, to save memory.**
  The package copies the positions into WebAssembly's memory and the results out again, so a whole Roman detector needs 0.5 gigabytes there, as well as the 0.5 that the program's own arrays take.
  Calls of 65536 positions are as fast and need 2 megabytes.
- **Small calls are where Rust gains most.**

  | Microseconds for one call | Positions | Rust | Rust, NaN path | C | JavaScript |
  | --- | ---: | ---: | ---: | ---: | ---: |
  | Roman, to sky | 1 | 1.4 | 1.4 | 11.6 | 3.5 |
  | | 16 | 2.2 | 2.2 | 12.3 | 4.6 |
  | | 64 | 4.6 | 4.4 | 14.6 | 8.8 |
  | | 256 | 14.6 | 13.8 | 24.9 | 25.2 |
  | | 1024 | 53.2 | 50.2 | 63.2 | 89.9 |
  | LSSTCam, to sky | 1 | 0.5 | 0.5 | 3.7 | 1.6 |
  | | 16 | 2.4 | 2.4 | 4.8 | 4.1 |
  | | 64 | 5.1 | 5.1 | 7.3 | 8.8 |
  | | 256 | 15.5 | 15.2 | 16.9 | 25.7 |
  | | 1024 | 53.5 | 52.2 | 53.1 | 88.5 |

  A program that shows the coordinates under the pointer asks for one position at a time.
  The package's `tranPoint` does that in 2.7 microseconds for Roman and 1.2 for LSSTCam.
- **Many positions should still be passed in one call.**
  In Rust, a Roman position costs 28 times as much alone as it does in a large call, and in JavaScript 41 times.

## Compared with the M1 Ultra of the C report

The C library's report gives times for an Apple M1 Ultra, a processor of 2022 whose fast cores run at 3.2 GHz.
Its library was the development version of 28 and 29 December, which became the 9.7.0 used here, and Apple Clang 21 built both.
Two things make the comparison approximate:

- Other programs were running on the M1 Ultra, so its times may be a little long.
- Its positions for PolyMap, MatrixMap and SphMap were in random order, and are in the order of the pixels here.

| Seconds for every pixel of one detector | Direction | C, M1 Ultra | C, M4 Max | Times faster | Rust, M4 Max | Rust, NaN path, M4 Max | JavaScript, M4 Max |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Roman WFI | To sky | 1.27 | 0.87 | 1.46 | 0.84 | 0.81 | 1.42 |
| | To pixels | 1.28 | 0.86 | 1.48 | 0.84 | 0.81 | 1.38 |
| LSSTCam | To sky | 1.05 | 0.74 | 1.42 | 0.76 | 0.74 | 1.30 |
| | To pixels | 3.17 | 1.72 | 1.84 | 1.63 | 1.59 | 2.99 |

| Nanoseconds for each position | C, M1 Ultra | C, M4 Max | Times faster | Rust, M4 Max | Rust, NaN path, M4 Max |
| --- | ---: | ---: | ---: | ---: | ---: |
| PolyMap, 2 axes, degree 1 | 1.00 | 0.764 | 1.31 | 0.895 | 0.752 |
| PolyMap, 2 axes, degree 2 | 2.14 | 1.53 | 1.40 | 1.74 | 1.60 |
| PolyMap, 2 axes, degree 2, inverse | 20.7 | 12.4 | 1.66 | 16.1 | 13.1 |
| PolyMap, 2 axes, degree 5 | 7.25 | 5.21 | 1.39 | 5.70 | 5.60 |
| ChebyMap, 2 axes, degree 3 | 3.73 | 2.63 | 1.42 | 2.50 | 2.31 |
| ChebyMap, 2 axes, degree 3, inverse | 49.4 | 30.4 | 1.62 | 37.4 | 36.1 |
| SplineMap, cubic, pixel order | 16.9 | 11.0 | 1.53 | 12.9 | 12.8 |
| SplineMap, cubic, pixel order, inverse | 73.9 | 50.9 | 1.45 | 59.0 | 57.9 |
| MatrixMap, 2 x 2 | 0.97 | 0.576 | 1.68 | 0.615 | 0.399 |
| MatrixMap, 3 x 3 | 2.02 | 1.31 | 1.54 | 1.18 | 0.984 |
| SphMap | 12.5 | 8.98 | 1.39 | 8.69 | 8.68 |
| SphMap, inverse | 8.19 | 5.66 | 1.45 | 5.80 | 5.79 |

- **C is 1.4 to 1.8 times faster on the M4 Max** for the two cameras.
  About 1.25 of that is the clock.
- The gain is greater from the sky to pixels, at 1.8 to 3.0 times over the images that both reports time, than from pixels to the sky, at 1.4 to 1.7.
- **JavaScript on the M4 Max takes 0.9 to 1.2 times as long as C did on the M1 Ultra.**
- Rust was not timed on the M1 Ultra for this report.

## The NaN path

For whole images the NaN path takes between 0.93 and 1.00 of the time of the ordinary path, and on average 0.97.
The difference is small because the ordinary path was already written to test a block of positions at once where it can, and most of the time goes on trigonometry, which is the same in both.

| Mapping | NaN path / ordinary path |
| --- | ---: |
| MatrixMap, 2 x 2 | 0.65 |
| MatrixMap, 3 x 3 | 0.66 to 0.84 |
| PolyMap, forward, degree 1, 2 and 5 | 0.84, 0.92 and 0.98 |
| PolyMap, inverse, degree 1, 2 and 5 | 0.76, 0.81 and 0.91 |
| ChebyMap, forward and inverse | 0.93 and 0.97 |
| SplineMap, SphMap, WcsMap | 0.98 to 1.01 |

These are for data in which every position has a value.
A program whose data cannot hold `AST__BAD` has no reason not to use the NaN path.

## What WebAssembly costs

For Roman, the NaN path takes 48 nanoseconds for each position in Rust and 85 in WebAssembly.
Part of the difference can be measured.

| Roman, pixels to sky | Nanoseconds |
| --- | ---: |
| The NaN path in Rust | 47.5 |
| Copying the positions in and the results out | 0.9 |
| Not using vector instructions | 17.1 |
| Everything else | 19.2 |
| JavaScript | 84.8 |

- **Copying does not matter.**
  A UnitMap, which only copies, takes 0.9 nanoseconds for each position from JavaScript.
- **Vector instructions are the largest part that is known.**
  The Rust code for an ordinary processor does two or more positions at once.
  WebAssembly has instructions that do two, but they have to be asked for when the package is built, and it does not ask.
  A trial build that did (`-C target-feature=+simd128`) was 1.2 times faster for both cameras to the sky and Roman to pixels, and 1.3 times for LSSTCam to pixels.
  Every major browser has had these instructions since 2023.
- **Optimizing for size costs nothing.**
  `tools/build_js.sh` asks `wasm-opt` for a small module (`-Oz`).
  With `-O3` the times are the same to 2 percent, with vector instructions or without.
- **The rest was not divided further.**
  One likely part is that WebAssembly has no fused multiply-add among the instructions used here, and the Rust sines, cosines and arctangents use them on other processors.
  Another may be that the browser has less time to optimize the code than a compiler has.

The cost depends on what is done.
It is least, at 1.2 to 1.4 times, for the ZPX and HEALPix images to the sky, and for the TNX and DSS images to pixels, whose polynomial is inverted by iteration.
It is greatest for the simplest arithmetic: 3.0 to 3.4 times for a matrix, and 2.2 to 2.7 for a polynomial forward.

Every call from JavaScript also takes about 0.5 microseconds before any arithmetic is done.

**The first calls are slower**, because the engine starts with code that it can make quickly, and replaces it as the program runs.
In a new Node process the first 65536 Roman positions took 191 nanoseconds each, the next 65536 took 103, and all those after took about 92.
Loading the module took 9 to 11 milliseconds, and reading the first FrameSet 16 to 17.

## FITS headers and FrameSets

These are whole transformations for a grid of 256 x 256 positions that covers the image.

| Pixels to sky | Rust | Rust, NaN path | C | JavaScript | Rust / C | Rust NaN / C | JavaScript / Rust NaN |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Roman WFI (`roman`) | 49.4 | 47.5 | 50.8 | 84.8 | 0.97 | 0.94 | 1.78 |
| LSSTCam, with a SplineMap (`lsst2`) | 46.9 | 46.1 | 46.1 | 81.0 | 1.02 | 1.00 | 1.76 |
| LSSTCam, with PolyMaps alone (`lsst`) | 32.8 | 32.3 | 34.3 | 57.8 | 0.96 | 0.94 | 1.79 |
| Spitzer IRAC, SIP distortion (`sip`) | 30.4 | 30.2 | 32.2 | 52.5 | 0.94 | 0.94 | 1.74 |
| Mosaic camera, SIP distortion (`sip-mosaic`) | 32.0 | 31.3 | 33.6 | 54.2 | 0.95 | 0.93 | 1.73 |
| KPNO mosaic camera, TNX distortion (`tnx`) | 31.6 | 31.2 | 32.2 | 52.4 | 0.98 | 0.97 | 1.68 |
| Mosaic camera, ZPX distortion (`zpx`) | 65.0 | 64.1 | 56.7 | 83.6 | 1.15 | 1.13 | 1.30 |
| JCMT spectral cube (`cube`) | 29.0 | 27.7 | 31.5 | 47.4 | 0.92 | 0.88 | 1.71 |
| Digitized Sky Survey plate (`dss`) | 31.9 | 31.7 | 32.2 | 50.7 | 0.99 | 0.98 | 1.60 |
| Plain TAN projection, rotated (`tan-rotated`) | 28.0 | 27.5 | 29.8 | 46.2 | 0.94 | 0.92 | 1.68 |
| Whole sky in HEALPix (`hpx-wholesky`) | 6.19 | 6.06 | 6.70 | 7.30 | 0.92 | 0.90 | 1.21 |

| Sky to pixels | Rust | Rust, NaN path | C | JavaScript | Rust / C | Rust NaN / C | JavaScript / Rust NaN |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Roman WFI (`roman`) | 49.4 | 47.9 | 51.1 | 84.9 | 0.97 | 0.94 | 1.77 |
| LSSTCam, with a SplineMap (`lsst2`) | 102 | 98.7 | 108 | 186 | 0.95 | 0.92 | 1.89 |
| LSSTCam, with PolyMaps alone (`lsst`) | 63.9 | 60.4 | 74.0 | 117 | 0.86 | 0.82 | 1.93 |
| Spitzer IRAC, SIP distortion (`sip`) | 34.7 | 34.0 | 48.1 | 66.0 | 0.72 | 0.71 | 1.94 |
| Mosaic camera, SIP distortion (`sip-mosaic`) | 33.5 | 32.7 | 47.5 | 63.1 | 0.71 | 0.69 | 1.93 |
| KPNO mosaic camera, TNX distortion (`tnx`) | 72.1 | 71.7 | 82.0 | 99.7 | 0.88 | 0.88 | 1.39 |
| Mosaic camera, ZPX distortion (`zpx`) | 27.0 | 26.3 | 33.6 | 46.1 | 0.80 | 0.78 | 1.75 |
| JCMT spectral cube (`cube`) | 30.9 | 28.9 | 45.6 | 56.7 | 0.68 | 0.63 | 1.97 |
| Digitized Sky Survey plate (`dss`) | 72.3 | 71.3 | 81.1 | 98.7 | 0.89 | 0.88 | 1.38 |
| Plain TAN projection, rotated (`tan-rotated`) | 28.9 | 28.5 | 42.8 | 54.1 | 0.68 | 0.67 | 1.90 |
| Whole sky in HEALPix (`hpx-wholesky`) | 9.51 | 9.04 | 11.6 | 13.4 | 0.82 | 0.78 | 1.49 |

- To the sky, Rust takes 0.92 to 1.02 of the time of C, and 0.88 to 1.00 by the NaN path, except for the ZPX image, where it is slower.
- To pixels, Rust is faster for every image, at 0.68 to 0.97 of the time of C, and 0.63 to 0.94 by the NaN path.
  A plain TAN projection takes 0.7 of the time, because the Rust WcsMap works on many positions at once and the C one does not.

## Mappings

| Forward | Rust | Rust, NaN path | C | JavaScript | Rust / C | Rust NaN / C | JavaScript / Rust NaN |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| PolyMap, 2 axes, degree 1 | 0.895 | 0.752 | 0.764 | 1.99 | 1.17 | 0.98 | 2.65 |
| PolyMap, 2 axes, degree 2 | 1.74 | 1.60 | 1.53 | 3.72 | 1.13 | 1.05 | 2.32 |
| PolyMap, 2 axes, degree 5 | 5.70 | 5.60 | 5.21 | 12.2 | 1.09 | 1.07 | 2.18 |
| ChebyMap, 2 axes, degree 3 | 2.50 | 2.31 | 2.63 | 5.54 | 0.95 | 0.88 | 2.39 |
| SplineMap, cubic, 30 x 30 coefficients | 12.9 | 12.8 | 11.0 | 23.5 | 1.17 | 1.16 | 1.83 |
| MatrixMap, 2 x 2 | 0.615 | 0.399 | 0.576 | 1.35 | 1.07 | 0.69 | 3.39 |
| MatrixMap, 3 x 3 | 1.18 | 0.984 | 1.31 | 3.01 | 0.90 | 0.75 | 3.06 |
| SphMap | 8.69 | 8.68 | 8.98 | 15.2 | 0.97 | 0.97 | 1.76 |
| WcsMap, TAN | 12.5 | 12.5 | 25.3 | 22.8 | 0.49 | 0.50 | 1.82 |
| UnitMap, 2 axes | 0.214 | 0.199 | 0.194 | 0.907 | 1.11 | 1.03 | 4.56 |

| Inverse | Rust | Rust, NaN path | C | JavaScript | Rust / C | Rust NaN / C | JavaScript / Rust NaN |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| PolyMap, 2 axes, degree 1 | 7.36 | 5.62 | 5.42 | 8.68 | 1.36 | 1.04 | 1.55 |
| PolyMap, 2 axes, degree 2 | 16.1 | 13.1 | 12.4 | 21.8 | 1.29 | 1.05 | 1.66 |
| PolyMap, 2 axes, degree 5 | 33.3 | 30.3 | 30.5 | 59.9 | 1.09 | 0.99 | 1.98 |
| ChebyMap, 2 axes, degree 3 | 37.4 | 36.1 | 30.4 | 49.7 | 1.23 | 1.19 | 1.38 |
| SplineMap, cubic, 30 x 30 coefficients | 59.0 | 57.9 | 50.9 | 114 | 1.16 | 1.14 | 1.97 |
| MatrixMap, 2 x 2 | 0.616 | 0.401 | 0.584 | 1.36 | 1.05 | 0.69 | 3.38 |
| MatrixMap, 3 x 3 | 1.18 | 0.782 | 1.23 | 2.37 | 0.96 | 0.64 | 3.03 |
| SphMap | 5.80 | 5.79 | 5.66 | 13.2 | 1.02 | 1.02 | 2.28 |
| WcsMap, TAN | 11.2 | 11.3 | 12.2 | 14.9 | 0.92 | 0.93 | 1.32 |
| UnitMap, 2 axes | 0.206 | 0.203 | 0.195 | 0.903 | 1.05 | 1.04 | 4.45 |

The forward transformation of a SphMap is from Cartesian to spherical coordinates, and that of a WcsMap from the sky to the plane of the projection.

## Reading an image

This is the time to read the file, take the Mapping from its FrameSet, and simplify it.

| Image | Rust | C | JavaScript |
| --- | ---: | ---: | ---: |
| Roman WFI, FrameSet | 1.40 ms | 2.06 ms | 1.77 ms |
| LSSTCam with a SplineMap, FrameSet | 1.49 ms | 2.43 ms | 1.67 ms |
| Spitzer IRAC, header with SIP distortion | 2.39 ms | 2.83 ms | 3.26 ms |
| Mosaic camera, header with SIP distortion | 1.18 ms | 0.83 ms | 1.55 ms |
| KPNO mosaic camera, header with TNX distortion | 0.53 ms | 1.18 ms | 0.67 ms |
| Plain TAN projection, header | 0.14 ms | 0.20 ms | 0.18 ms |

WebAssembly costs less here, at 1.1 to 1.6 times over all of the images, since this work has little arithmetic to do on many numbers at once.

## Where Rust is slower than C

These are the large calls that take at least 1.05 times as long as in C by either path.

| | Rust / C | Rust NaN / C |
| --- | ---: | ---: |
| PolyMap forward, degree 1, 2 and 5 | 1.17, 1.13 and 1.09 | 0.98, 1.05 and 1.07 |
| PolyMap inverse, degree 1, 2 and 5 | 1.36, 1.29 and 1.09 | 1.04, 1.05 and 0.99 |
| ChebyMap, inverse | 1.23 | 1.19 |
| SplineMap, forward and inverse | 1.17 and 1.16 | 1.16 and 1.14 |
| MatrixMap, 2 x 2, forward and inverse | 1.07 and 1.05 | 0.69 and 0.69 |
| UnitMap, forward and inverse | 1.11 and 1.05 | 1.03 and 1.04 |
| ZPX image, to sky | 1.15 | 1.13 |

- **A PolyMap** is slower mostly by the ordinary path.
  That path tests every value that goes in and comes out, which costs most where there is least arithmetic.
  C has to make such tests too, and why they cost less there has not been looked for.
  At degree 5 the NaN path is slower than C as well: neither library fuses operations there, and longer blocks do not help.
- **A SplineMap** is why LSSTCam to the sky is no faster than in C.
  Rust checks the bounds of its arrays 12 times for each position, where C has one test.
  A trial build with no checks still took about 1.1 times as long as C, for a reason that is not known.
- For the inverse of **a ChebyMap** and for **the ZPX image** the reasons have not been looked for.
- The differences for a MatrixMap and a UnitMap are 0.01 to 0.04 nanoseconds for each position.
- **The mosaic camera's header with SIP distortion** takes 1.4 times as long to read, for a reason that has not been looked for.

## Accuracy

The coordinates from each engine were compared with those from C, for 65536 positions in each image and both directions.
For the way back, every engine was given the same positions.

| Largest difference from C | Rust, either path | JavaScript |
| --- | ---: | ---: |
| On the sky, any image | 2.2E-10 arcseconds | 2.2E-10 arcseconds |
| In pixels, any image | 4.7E-10 | 4.7E-10 |

- The same positions have no value in all of them.
- Nearly all of the difference between Rust and C comes from the C compiler, which fuses multiplications and additions where it can.
  If it is told not to (`-ffp-contract=off`), Rust and C give the same positions on the sky, to the last bit, for the five images tried (Roman, LSSTCam, TNX, HEALPix and the spectral cube), and differ by at most 2E-11 pixels the other way.
- JavaScript differs from Rust in the last digits, because it has no fused operations and its own mathematical library.

## Limits of this report

- The times are for one computer.
  The ratio between Rust and C may differ on x86-64 processors, where both choose between AVX2 and AVX-512 when they run and WebAssembly's vectors still hold two numbers.
- Node has the JavaScript engine of Chrome.
  Firefox and Safari have others, which were not tried.
- The build with vector instructions was made for this report.
  It passes the package's tests, and its coordinates for the two cameras are as close to those from C as the package's are.
  At 7.03 megabytes it is over the limit of 7.0 that `tools/build_js.sh --check-size` sets, but it is no larger to download: both are 2.16 megabytes when compressed.

## Repeating it

    tools/perf/build_c_engine.sh release
    cargo build --release -p ast-bench --features c-oracle
    tools/build_js.sh --require-wasm-opt
    tools/perf/compare_engines.py time -o cameras.tsv --only roman,lsst2,unit
    tools/perf/compare_engines.py time -o cases.tsv --sides 1,8,256
    tools/perf/compare_engines.py tables cases.tsv
    tools/perf/compare_engines.py figure cameras.tsv cameras.svg
    tools/perf/compare_engines.py values

The two `time` commands took 8 and 5 minutes, with the trial build of the package as well.
The computer should have nothing else to do.
Every time behind this report is in `docs/perf/2026-12-29-macos-aarch64-engines-cameras.tsv` and `docs/perf/2026-12-29-macos-aarch64-engines-cases.tsv`.
`crates/ast-bench/README.md` describes the programs.
