# Performance of AST in Rust, C and JavaScript

This report compares the speed of three ways to run AST: the Rust library in this repository, the C library, and the npm package, which is the Rust library compiled to WebAssembly.
It was written on 2026-12-29, when the Rust library had just been brought into step with version 9.7.0 of the C library, and is not updated for later versions.
The C library has [its own report](https://github.com/Starlink/ast/blob/v9.7.0/docs/reports/performance-9.7.0.md) on how version 9.7.0 was made faster than 9.6.0.

## Summary

- **Rust and C take about the same time for a whole image.**
  Finding the position on the sky of every pixel of a detector takes 1.35 seconds in Rust, by [its faster path](#the-nan-path), and 1.31 in C for the Wide Field Instrument of the Roman Space Telescope, and 1.21 and 1.14 for LSSTCam at the Rubin Observatory.
  From the sky to pixels, Rust is 3 percent slower for Roman and 3 percent faster for LSSTCam.
- **Rust is 5 to 10 times faster than C for a single position**, because it does far less to prepare each call.
- **WebAssembly makes the same code 1.6 to 1.9 times slower** for these two cameras.
  JavaScript takes 2.2 seconds for a Roman detector in either direction, and 2.05 to the sky and 4.77 to pixels for LSSTCam.
  It is still faster than C for fewer than about 200 Roman positions in a call, or 16 LSSTCam ones.
- **WebAssembly's vector instructions, which the package does not use, would reduce that to about 1.4 times.**
- **The path for data that never holds AST's bad value is up to 4 percent faster for these cameras**, and no slower for any image tested.
  Matrices gain most, up to 1.5 times.
- The three agree on every position to within 2.2E-10 arcseconds on the sky, and 5E-10 pixels.

| Seconds for every pixel of one detector | Direction | Rust | Rust, NaN path | C | JavaScript | JavaScript, with vector instructions |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Roman WFI, 16.7 million pixels | To sky | 1.40 | 1.35 | 1.31 | 2.22 | 1.86 |
| | To pixels | 1.40 | 1.36 | 1.32 | 2.19 | 1.87 |
| LSSTCam, 16.3 million pixels | To sky | 1.22 | 1.21 | 1.14 | 2.05 | 1.69 |
| | To pixels | 2.62 | 2.55 | 2.63 | 4.77 | 3.66 |

## How the times were measured

- **Rust** is the development version of `starlink-ast` at commit `38fbfb5f`, built by Rust 1.101 with the ordinary release options.
- **C** is AST 9.7.0, built by Apple Clang 21 with CMake's ordinary release options (`-O3 -DNDEBUG`).
- **JavaScript** is the npm package built from the same commit by `tools/build_js.sh`, in Node 26.15, whose JavaScript engine is that of Chrome.
- The computer is a laptop with an Apple M4 Max processor.
  **It was in Low Power Mode, which held the clock at 2.6 GHz**, so it is slower than such a processor can be.
  All of the engines ran at that speed, so the ratios are not much affected.
- The engines were run in turn, five times each.
  Each time in the tables is the median.
  Half of the times varied by less than 3 percent over the five runs, and 90 percent by less than 9, so smaller differences mean little.
- One thread is used.
- Each transformation is the simplified Mapping between the pixels and the sky, as a program that transforms many positions should use.
  The positions are a square grid that covers the image.

Unless stated otherwise, times are nanoseconds for each position when 65536 are transformed in one call.

The Rust library has two paths, which give the same results:

- The ordinary path, `transform_into`, follows the C library.
  A position with no value holds the number `AST__BAD`, and each step tests for it.
- The NaN path, `transform_into_nan`, is for data that never holds `AST__BAD`, and marks a position with no value by NaN.
  Arithmetic carries a NaN through by itself, so many of the tests are not needed.

**JavaScript uses the NaN path**, so the cost of WebAssembly is found by comparing it with the NaN path in Rust.

## Two real cameras

These are the two images of the C library's report.

- **The Wide Field Instrument of the Roman Space Telescope**: 4088 x 4088 pixels, with a distortion that is a polynomial of degree 5.
- **LSSTCam, the camera of the Vera C. Rubin Observatory**: one of its 189 detectors, with 4072 x 4000 pixels, whose distortion is a polynomial and a cubic spline.
  The spline has to be inverted by iteration to go from the sky to pixels.

![Four charts of the millions of positions transformed each second by the NaN path in Rust, by C and by JavaScript, against the number in a call, for the Roman and LSSTCam images in each direction. All rise with the number of positions up to about 4096 and are then constant up to 16 million. There, Rust and C are within 6 percent of each other: 12.4 and 12.8 for Roman to the sky, 12.3 and 12.7 to pixels, 13.5 and 14.3 for LSSTCam to the sky, and 6.4 and 6.2 to pixels. JavaScript reaches 7.5, 7.6, 7.9 and 3.4. For small calls Rust is the fastest, and C is the slowest.](2026-12-29-performance-cameras.svg)

- **The speed is the same for 16 thousand positions as for 16 million**, in all three.
  They work through the positions in batches, so a program does not have to divide an image to make them efficient.
- **In JavaScript it is worth dividing a large image all the same, to save memory.**
  The package copies the positions into WebAssembly's memory and the results out again, so a whole Roman detector needs 0.5 gigabytes there, as well as the 0.5 that the program's own arrays take.
  Calls of 65536 positions are as fast and need 2 megabytes.
- **Small calls are where Rust gains most.**

  | Microseconds for one call | Positions | Rust, NaN path | C | JavaScript |
  | --- | ---: | ---: | ---: | ---: |
  | Roman, to sky | 1 | 2.1 | 16.9 | 4.8 |
  | | 16 | 3.5 | 18.2 | 7.2 |
  | | 64 | 7.7 | 21.8 | 14.0 |
  | | 256 | 24.5 | 37.0 | 40.7 |
  | | 1024 | 87.9 | 96.1 | 146 |
  | LSSTCam, to sky | 1 | 0.8 | 5.7 | 2.3 |
  | | 16 | 4.1 | 7.2 | 6.8 |
  | | 64 | 7.9 | 10.8 | 13.8 |
  | | 256 | 25.4 | 25.6 | 41.0 |
  | | 1024 | 87.4 | 81.4 | 143 |

  A program that shows the coordinates under the pointer asks for one position at a time.
  The package's `tranPoint` does that in 4.3 microseconds for Roman and 1.8 for LSSTCam.
- **Many positions should still be passed in one call.**
  In Rust, a Roman position costs 26 times as much alone as it does in a large call, and in JavaScript 36 times.

## The NaN path

For whole images the NaN path takes between 0.95 and 1.00 of the time of the ordinary path, and on average 0.98.
The difference is small because the ordinary path was already written to test a block of positions at once where it can, and most of the time goes on trigonometry, which is the same in both.

| Mapping | NaN path / ordinary path |
| --- | ---: |
| MatrixMap, 2 x 2 | 0.65 |
| MatrixMap, 3 x 3 | 0.67 to 0.84 |
| PolyMap, inverse, degree 1, 2 and 5 | 0.82, 0.88 and 0.94 |
| ChebyMap, inverse | 0.97 |
| PolyMap and ChebyMap forward, SplineMap, SphMap, WcsMap | 0.98 to 1.01 |

These are for data in which every position has a value.
A program whose data cannot hold `AST__BAD` has no reason not to use the NaN path.

## What WebAssembly costs

For Roman, the NaN path takes 81 nanoseconds for each position in Rust and 133 in WebAssembly.
Part of the difference can be measured.

| Roman, pixels to sky | Nanoseconds |
| --- | ---: |
| The NaN path in Rust | 81 |
| Copying the positions in and the results out | 1.4 |
| Not using vector instructions | 23 |
| Everything else | 28 |
| JavaScript | 133 |

- **Copying does not matter.**
  A UnitMap, which only copies, takes 1.4 nanoseconds for each position from JavaScript.
- **Vector instructions are the largest single part.**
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
It is greatest for the simplest arithmetic: 3.0 to 3.4 times for a matrix, and 2.2 to 2.8 for a polynomial forward.

Every call from JavaScript also takes about 0.8 microseconds before any arithmetic is done.

**The first calls are slower**, because the engine starts with code that it can make quickly, and replaces it as the program runs.
In a new Node process the first 65536 Roman positions took 286 nanoseconds each, the next 65536 took 160, and all those after took 138.
Loading the module took 13 to 24 milliseconds, and reading the first FrameSet 21 to 29.

## FITS headers and FrameSets

These are whole transformations for a grid of 256 x 256 positions that covers the image.

| Pixels to sky | Rust | Rust, NaN path | C | JavaScript | Rust NaN / C | JavaScript / Rust NaN |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Roman WFI (`roman`) | 83.6 | 80.8 | 78.6 | 133 | 1.03 | 1.65 |
| LSSTCam, with a SplineMap (`lsst2`) | 76.6 | 75.4 | 70.8 | 129 | 1.07 | 1.71 |
| LSSTCam, with PolyMaps alone (`lsst`) | 52.5 | 51.7 | 53.1 | 89.0 | 0.97 | 1.72 |
| Spitzer IRAC, SIP distortion (`sip`) | 48.7 | 48.1 | 49.8 | 79.8 | 0.97 | 1.66 |
| Mosaic camera, SIP distortion (`sip-mosaic`) | 50.5 | 49.6 | 50.2 | 83.5 | 0.99 | 1.68 |
| KPNO mosaic camera, TNX distortion (`tnx`) | 50.6 | 50.0 | 49.5 | 79.1 | 1.01 | 1.58 |
| Mosaic camera, ZPX distortion (`zpx`) | 101 | 100 | 87.9 | 128 | 1.14 | 1.28 |
| JCMT spectral cube (`cube`) | 46.8 | 45.0 | 49.1 | 72.3 | 0.92 | 1.61 |
| Digitized Sky Survey plate (`dss`) | 50.8 | 50.3 | 50.1 | 78.5 | 1.00 | 1.56 |
| Plain TAN projection, rotated (`tan-rotated`) | 44.5 | 44.0 | 46.1 | 71.2 | 0.95 | 1.62 |
| Whole sky in HEALPix (`hpx-wholesky`) | 9.44 | 9.31 | 10.3 | 11.3 | 0.91 | 1.21 |

| Sky to pixels | Rust | Rust, NaN path | C | JavaScript | Rust NaN / C | JavaScript / Rust NaN |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Roman WFI (`roman`) | 83.4 | 80.6 | 78.5 | 131 | 1.03 | 1.62 |
| LSSTCam, with a SplineMap (`lsst2`) | 161 | 158 | 165 | 298 | 0.96 | 1.89 |
| LSSTCam, with PolyMaps alone (`lsst`) | 100 | 96.8 | 114 | 180 | 0.85 | 1.86 |
| Spitzer IRAC, SIP distortion (`sip`) | 55.2 | 54.4 | 74.6 | 101 | 0.73 | 1.86 |
| Mosaic camera, SIP distortion (`sip-mosaic`) | 53.6 | 52.9 | 72.4 | 96.8 | 0.73 | 1.83 |
| KPNO mosaic camera, TNX distortion (`tnx`) | 113 | 113 | 127 | 150 | 0.89 | 1.33 |
| Mosaic camera, ZPX distortion (`zpx`) | 43.5 | 42.5 | 51.4 | 71.1 | 0.83 | 1.67 |
| JCMT spectral cube (`cube`) | 49.7 | 47.0 | 72.4 | 84.7 | 0.65 | 1.80 |
| Digitized Sky Survey plate (`dss`) | 112 | 111 | 124 | 151 | 0.89 | 1.36 |
| Plain TAN projection, rotated (`tan-rotated`) | 46.5 | 45.7 | 65.4 | 82.7 | 0.70 | 1.81 |
| Whole sky in HEALPix (`hpx-wholesky`) | 14.1 | 13.8 | 17.1 | 20.2 | 0.81 | 1.46 |

- To the sky, Rust and C are within 9 percent of each other, except for the ZPX image, where Rust is slower.
- To pixels, Rust is faster for every image but Roman.
  A plain TAN projection takes 0.7 of the time, because the Rust WcsMap works on many positions at once and the C one does not.
- The TNX and DSS images take 0.64 of the time to pixels that they took in Rust before it followed version 9.7.0.

## Mappings

| Forward | Rust | Rust, NaN path | C | JavaScript | Rust NaN / C | JavaScript / Rust NaN |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| PolyMap, 2 axes, degree 1 | 1.34 | 1.34 | 1.16 | 3.69 | 1.15 | 2.76 |
| PolyMap, 2 axes, degree 2 | 2.63 | 2.62 | 2.35 | 6.30 | 1.12 | 2.41 |
| PolyMap, 2 axes, degree 5 | 8.74 | 8.74 | 8.04 | 19.6 | 1.09 | 2.24 |
| ChebyMap, 2 axes, degree 3 | 4.82 | 4.81 | 4.00 | 10.9 | 1.20 | 2.27 |
| SplineMap, cubic, 30 x 30 coefficients | 22.0 | 21.6 | 17.1 | 38.7 | 1.27 | 1.79 |
| MatrixMap, 2 x 2 | 0.953 | 0.617 | 0.889 | 2.06 | 0.69 | 3.34 |
| MatrixMap, 3 x 3 | 1.81 | 1.53 | 1.98 | 4.73 | 0.77 | 3.10 |
| SphMap | 14.3 | 14.3 | 13.8 | 23.5 | 1.03 | 1.64 |
| WcsMap, TAN | 19.0 | 19.0 | 39.1 | 34.7 | 0.48 | 1.83 |
| UnitMap, 2 axes | 0.408 | 0.408 | 0.302 | 1.41 | 1.35 | 3.47 |

| Inverse | Rust | Rust, NaN path | C | JavaScript | Rust NaN / C | JavaScript / Rust NaN |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| PolyMap, 2 axes, degree 1 | 11.4 | 9.32 | 8.48 | 15.5 | 1.10 | 1.66 |
| PolyMap, 2 axes, degree 2 | 24.8 | 21.7 | 19.4 | 38.1 | 1.12 | 1.76 |
| PolyMap, 2 axes, degree 5 | 51.2 | 48.0 | 47.0 | 96.5 | 1.02 | 2.01 |
| ChebyMap, 2 axes, degree 3 | 60.2 | 58.7 | 46.7 | 84.3 | 1.26 | 1.44 |
| SplineMap, cubic, 30 x 30 coefficients | 94.7 | 95.4 | 78.8 | 184 | 1.21 | 1.93 |
| MatrixMap, 2 x 2 | 0.952 | 0.615 | 0.884 | 2.06 | 0.70 | 3.35 |
| MatrixMap, 3 x 3 | 1.83 | 1.22 | 2.16 | 3.64 | 0.57 | 2.98 |
| SphMap | 8.88 | 8.87 | 8.63 | 20.3 | 1.03 | 2.28 |
| WcsMap, TAN | 17.1 | 17.1 | 18.9 | 23.0 | 0.91 | 1.35 |
| UnitMap, 2 axes | 0.414 | 0.414 | 0.303 | 1.41 | 1.36 | 3.41 |

The forward transformation of a SphMap is from Cartesian to spherical coordinates, and that of a WcsMap from the sky to the plane of the projection.

## Reading an image

This is the time to read the file, take the Mapping from its FrameSet, and simplify it.

| Image | Rust | C | JavaScript |
| --- | ---: | ---: | ---: |
| Roman WFI, FrameSet | 2.20 ms | 3.20 ms | 2.53 ms |
| LSSTCam with a SplineMap, FrameSet | 2.26 ms | 3.71 ms | 2.54 ms |
| Spitzer IRAC, header with SIP distortion | 3.61 ms | 4.08 ms | 4.88 ms |
| Mosaic camera, header with SIP distortion | 1.77 ms | 1.26 ms | 2.36 ms |
| KPNO mosaic camera, header with TNX distortion | 0.80 ms | 1.83 ms | 1.00 ms |
| Plain TAN projection, header | 0.21 ms | 0.30 ms | 0.28 ms |

WebAssembly costs less here, at 1.1 to 1.5 times over all of the images, since this work has little arithmetic to do on many numbers at once.

## Where Rust is slower than C

All of these are for large calls.

- **A SplineMap** takes 1.27 times as long forward and 1.21 inverse, which is why LSSTCam takes 6 percent longer to the sky.
- **A ChebyMap** takes 1.20 times as long forward, and 1.26 inverse.
- **A PolyMap** takes 1.02 to 1.15 times as long.
- **The ZPX image** takes 1.14 times as long to the sky.
- **The mosaic camera's header with SIP distortion** takes 1.4 times as long to read.
- A UnitMap takes 0.1 nanoseconds more for each position.

The reasons have not been looked for.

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

- The times are for one computer, in its Low Power Mode.
  The ratio between Rust and C may differ on x86-64 processors, where both choose between AVX2 and AVX-512 when they run and WebAssembly's vectors still hold two numbers.
- Node has the JavaScript engine of Chrome.
  Firefox and Safari have others, which were not tried.
- The build with vector instructions was made for this report.
  It passes the package's tests, and its coordinates for the two cameras are as close to those from C as the package's are.
  At 7.42 megabytes with `-O3`, or 7.03 with `-Oz`, it is over the limit of 7.0 that `tools/build_js.sh --check-size` sets, but it is no larger to download: each of them is 2.2 megabytes when compressed.

## Repeating it

    tools/perf/build_c_engine.sh release
    cargo build --release -p ast-bench --features c-oracle
    tools/build_js.sh --require-wasm-opt
    tools/perf/compare_engines.py time -o cameras.tsv --only roman,lsst2,unit
    tools/perf/compare_engines.py time -o cases.tsv --sides 1,8,256
    tools/perf/compare_engines.py tables cases.tsv
    tools/perf/compare_engines.py figure cameras.tsv cameras.svg
    tools/perf/compare_engines.py values

The two `time` commands took 12 and 5 minutes, with the trial build of the package as well.
The computer should have nothing else to do.
Every time behind this report is in `docs/perf/2026-12-29-macos-aarch64-engines-cameras.tsv` and `docs/perf/2026-12-29-macos-aarch64-engines-cases.tsv`.
`crates/ast-bench/README.md` describes the programs.
