// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

// The page's behaviour: fill the inputs from an example, redraw shortly
// after the last edit, and show each output or the error that replaced it.
// PLOTTER_WORKER (the text of the Worker's script, worker.js bundled with the
// starlink-ast package), PLOTTER_EXAMPLES and PLOTTER_WASM are defined by the
// script the build puts before this one.
//
// Drawing runs in a Worker, so the page stays responsive: some settings
// (a very small Tol, a very large MinTick) make a grid take minutes, in the
// C library as here. An edit while a draw runs stops its Worker and starts
// again, and a draw that runs past the time limit is stopped and reported.
//
// A 3-D header draws a grid the Worker keeps the scene of. The camera
// controls then show, and a drag on the grid, the wheel, the Perspective
// box, Reset view or a double-click asks the Worker to project that scene
// again from the new viewpoint, without reading the header again.
//
// The switch shows a grid three ways, each the package drawing through
// another backend: SVG, from SvgGrf; Canvas, a bitmap the Worker draws with
// CanvasGrf on an OffscreenCanvas; and, for a 3-D grid, WebGL (PlotterWebGL,
// webgl.js bundled by the build), for which the Worker draws the grid once
// more, collecting its lines and texts, and the page turns that geometry on
// the GPU, so the camera controls then send the Worker nothing. An edit
// always has the Worker draw the SVG, and the Canvas or WebGL view is asked
// for after it when it is the one shown. Each view drawn is kept until the
// grid or, but for WebGL, the viewpoint changes, so flicking between views
// asks the Worker for nothing new. Drawing the Canvas or WebGL view runs to
// the same time limit as a draw, an edit stops it as it stops a draw, and the
// grid shown stays until the new view replaces it.

'use strict';

(function () {
  const REDRAW_DELAY_MS = 400;
  const TIME_LIMIT_MS = 20000;
  const $ = (id) => document.getElementById(id);
  const inputs = ['header', 'plot-settings', 'fitschan-settings', 'width', 'height', 'version'];
  const DEGREES_PER_PIXEL = 0.5;
  const ZOOM_STEP = 1.1;
  const POINTS_PER_ZOOM_STEP = 50;
  const MIN_ZOOM = 0.2;
  const MAX_ZOOM = 10;
  // The elevation range the projector clamps to.
  const MIN_ELEVATION = -89;
  const MAX_ELEVATION = 89;

  let compiled = null; // a promise of the WebAssembly.Module, compiled once
  let workerUrl = null; // the Blob URL of the Worker's script, made once
  let worker = null; // the Worker that draws, or null
  let inFlight = null; // the draw the Worker is doing: { id, start, timer }
  let nextId = 0;
  let generation = 0; // counts redraws, so a superseded one does nothing
  let timer = null;
  let svgUrl = null;
  // The viewpoints of the 3-D grid shown, each [azimuth, elevation, zoom,
  // perspective]: the one it was first drawn from and the one shown now;
  // null when the grid shown is not a 3-D one or a redraw has replaced it.
  let view = null;
  let projectInFlight = null; // the projection the Worker is doing: { id }
  let projectQueued = false; // whether view.current changed since it was asked for
  let drag = null; // the pointer turning the grid: { pointerId, x, y }
  let mode = 'svg'; // the view the grid is shown in: 'svg', 'canvas' or 'webgl'
  // The grid shown, which the Worker holds: { id, is3d }, id being its draw's;
  // null while a draw runs, or when there is no grid.
  let grid = null;
  // The views of the grid drawn so far, each with the milliseconds it took.
  // The SVG and the Canvas view are each of the viewpoint their key names
  // (viewKey), the WebGL view of any.
  let svgKept = null; // { key, svg, error, ms }
  let canvasKept = null; // { key, ms }, its bitmap on bitmaps.canvas
  let webglKept = null; // { id, ms }: the grid whose geometry the WebGL view holds
  let webgl = null; // the WebGL view: { view, canvas }, or null
  let geometryInFlight = null; // the geometry the Worker is collecting: { id, start, timer }
  let bitmaps = null; // the Canvas view: { canvas, context }, a bitmaprenderer context
  // The bitmap the Worker is drawing: { id, key, start, timer, waiting },
  // `waiting` being when the user began waiting for a view asked for while
  // it was drawn.
  let canvasInFlight = null;
  // The viewpoint of the view on screen, as viewKey names it; null when the
  // grid shows no view, such as an error.
  let shownKey = null;
  // Why this browser cannot draw the Canvas or the WebGL view, or null.
  let canvasUnavailable = null;
  let webglUnavailable = null;
  const GRID_NAME = 'Coordinate grid of the header';
  const NAMES = { svg: 'SVG', canvas: 'Canvas', webgl: 'WebGL' };

  function wasmBytes() {
    const text = atob(PLOTTER_WASM);
    const bytes = new Uint8Array(text.length);
    for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
    return bytes;
  }

  function startWorker(module) {
    if (workerUrl === null) {
      workerUrl = URL.createObjectURL(new Blob([PLOTTER_WORKER], { type: 'text/javascript' }));
    }
    const w = new Worker(workerUrl);
    w.onmessage = onReply;
    w.onerror = (event) => {
      event.preventDefault();
      failDraw(`Internal error: the plotter could not run; this is a bug.\n${event.message}`);
    };
    w.postMessage({ module });
    return w;
  }

  function stopWorker() {
    if (inFlight !== null) clearTimeout(inFlight.timer);
    inFlight = null;
    if (worker !== null) worker.terminate();
    worker = null;
  }

  function showText(el, text, error) {
    el.classList.toggle('error', error !== undefined);
    el.textContent = error !== undefined ? error : text;
  }

  // Frees the WebGL view, removing its canvas if it is shown.
  function dropWebGL() {
    if (webgl === null) return;
    webgl.view.dispose();
    if ($('grid').firstElementChild === webgl.canvas) {
      $('grid').replaceChildren();
      shownKey = null;
    }
    webgl = null;
    webglKept = null;
  }

  // Shows `child`, a view's canvas of viewpoint `key`, in the grid's place.
  function showChild(child, key) {
    const el = $('grid');
    shownKey = key;
    el.classList.remove('error');
    if (el.firstElementChild !== child) el.replaceChildren(child);
    if (svgUrl !== null) URL.revokeObjectURL(svgUrl);
    svgUrl = null;
  }

  // Shows `svg`, of viewpoint `key`, or the message `error`. An image already
  // shown is given the new SVG rather than replaced, so a grid being turned
  // keeps showing until its next view has loaded.
  function showGrid(svg, error, key = null) {
    const el = $('grid');
    shownKey = error === undefined ? key : null;
    const old = svgUrl;
    svgUrl = null;
    if (error !== undefined) {
      el.replaceChildren();
      el.classList.add('error');
      el.textContent = error;
    } else {
      el.classList.remove('error');
      svgUrl = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
      let img = el.firstElementChild;
      if (img === null || img.tagName !== 'IMG') {
        el.replaceChildren();
        img = document.createElement('img');
        img.alt = GRID_NAME;
        img.draggable = false;
        el.appendChild(img);
      }
      img.src = svgUrl;
    }
    if (old !== null) URL.revokeObjectURL(old);
  }

  // The same message in place of every output, with a new Worker next time.
  function failDraw(message) {
    stopWorker();
    endView();
    grid = null;
    $('views').hidden = true;
    showGrid(undefined, message);
    showText($('fits'), undefined, message);
    showText($('ast'), undefined, message);
    $('status').textContent = '';
  }

  // Stops the camera controls acting on the grid shown, dropping the reply
  // to any projection still pending.
  function dropView() {
    view = null;
    projectInFlight = null;
    if (geometryInFlight !== null) clearTimeout(geometryInFlight.timer);
    geometryInFlight = null;
    if (canvasInFlight !== null) clearTimeout(canvasInFlight.timer);
    canvasInFlight = null;
    projectQueued = false;
    drag = null;
  }

  // The grid shown is not one the camera controls can turn.
  function endView() {
    dropView();
    dropWebGL();
    $('camera').hidden = true;
    $('grid').classList.remove('orbit');
  }

  // The grid shown is a 3-D one, first seen from `orbit`.
  function startView(orbit) {
    view = { auto: orbit.slice(), current: orbit.slice() };
    $('perspective').checked = orbit[3] !== 0;
    $('camera').hidden = false;
    $('grid').classList.add('orbit');
  }

  // The failure of a view stopped the Worker: the next draw shows the SVG
  // view, rather than failing the same way.
  function failView(message) {
    mode = 'svg';
    stopWorker();
    endView();
    grid = null;
    $('views').hidden = true;
    showMode();
    showGrid(undefined, message);
    $('status').textContent = '';
  }

  // The Worker is stopped, so the grid stays in SVG and cannot be turned or
  // drawn another way until the next draw.
  function viewTimedOut(name) {
    mode = 'svg';
    stopWorker();
    endView();
    grid = null;
    $('views').hidden = true;
    showMode();
    if (svgKept !== null) showGrid(svgKept.svg, svgKept.error, svgKept.key);
    $('status').textContent =
      `Stopped: drawing with ${name} took longer than ${TIME_LIMIT_MS / 1000} s. ` +
      `Pick ${name} again after the next edit to retry.`;
  }

  function showMode() {
    $('view-svg').checked = mode === 'svg';
    $('view-canvas').checked = mode === 'canvas';
    $('view-webgl').checked = mode === 'webgl';
    $('view-canvas').disabled = canvasUnavailable !== null;
    $('view-canvas-label').title = canvasUnavailable ?? '';
    if (webglUnavailable !== null) {
      $('view-webgl').disabled = true;
      $('view-webgl-label').title = webglUnavailable;
    } else if (grid !== null) {
      $('view-webgl').disabled = !grid.is3d;
      $('view-webgl-label').title = grid.is3d ? '' : 'WebGL draws 3-D grids only.';
    }
  }

  // The view `which`, 'canvas' or 'webgl', cannot be drawn in this browser,
  // for the reason `message` says: its option is disabled with the reason
  // as its tooltip, and the status line says it once, over the SVG view if
  // that view was chosen.
  function viewUnavailable(which, message) {
    if (which === 'canvas') canvasUnavailable = message;
    else webglUnavailable = message;
    showMode();
    if (mode === which) fallBackToSvg(message);
    else $('status').textContent = message;
  }

  // Names the grid shown and, for a 3-D grid, the viewpoint it is seen
  // from; a view kept under another key is out of date.
  function viewKey() {
    if (grid === null) return null;
    return view === null ? `${grid.id}` : `${grid.id} ${view.current.join(' ')}`;
  }

  // Says the view was drawn in `ms`; null, for a view that is an error,
  // clears the status line instead.
  function showDrawn(ms) {
    $('status').textContent = ms === null ? '' : `Drawn with ${NAMES[mode]} in ${Math.round(ms)} ms.`;
  }

  // Shows the grid in the view chosen from what was kept, and with
  // `withStatus` the time it was drawn in; false when nothing kept is of the
  // grid and viewpoint shown.
  function showKept(withStatus = true) {
    if (grid === null) return false;
    const key = viewKey();
    let ms;
    let failed = false;
    if (mode === 'svg' && svgKept !== null && svgKept.key === key) {
      showGrid(svgKept.svg, svgKept.error, key);
      ms = svgKept.ms;
      failed = svgKept.error !== undefined;
    } else if (mode === 'canvas' && canvasKept !== null && canvasKept.key === key) {
      showChild(bitmaps.canvas, key);
      ms = canvasKept.ms;
    } else if (mode === 'webgl' && webgl !== null && webglKept !== null && webglKept.id === grid.id) {
      showChild(webgl.canvas, key);
      webgl.view.setOrbit(currentOrbit());
      ms = webglKept.ms;
    } else {
      return false;
    }
    if (withStatus) showDrawn(failed ? null : ms);
    return true;
  }

  // Shows the grid in the view chosen, asking the Worker for it unless it
  // was kept; `start` is when the user began waiting, for the status line.
  // The view shown stays until the new one replaces it.
  function showView(start = performance.now()) {
    if (showKept()) return;
    if (mode === 'canvas') requestCanvas(start);
    else if (mode === 'webgl') startWebGL(start);
    else project(start);
  }

  // Shows the SVG view in place of one that cannot be drawn, saying why.
  function fallBackToSvg(message) {
    mode = 'svg';
    showMode();
    if (!showKept(false)) {
      // An earlier view of the grid shows until this one's projection does.
      if (svgKept !== null) showGrid(svgKept.svg, svgKept.error, svgKept.key);
      project(undefined, true);
    }
    $('status').textContent = message;
  }

  // The orbit of view.current, as the WebGL view takes it.
  function currentOrbit() {
    const [azimuth, elevation, zoom, perspective] = view.current;
    return { azimuth, elevation, zoom, perspective: perspective !== 0 };
  }

  // The WebGL view, made with its canvas if there is none; null, back in
  // SVG, when the browser gives no WebGL.
  function ensureWebGL() {
    if (webgl === null) {
      const canvas = document.createElement('canvas');
      try {
        webgl = { view: new PlotterWebGL.WebGLView(canvas), canvas };
      } catch (e) {
        viewUnavailable('webgl', `WebGL is not available: ${e.message}.`);
        return null;
      }
      canvas.setAttribute('role', 'img');
      canvas.setAttribute('aria-label', GRID_NAME);
    }
    return webgl;
  }

  // Asks the Worker for the geometry of the grid shown, once.
  function startWebGL(start = performance.now()) {
    if (view === null || worker === null) return;
    if (ensureWebGL() === null) return;
    $('status').textContent = 'Drawing with WebGL…';
    if (geometryInFlight !== null) return;
    const id = ++nextId;
    geometryInFlight = { id, start, timer: setTimeout(() => viewTimedOut('WebGL'), TIME_LIMIT_MS) };
    worker.postMessage({ id, webgl: [] });
  }

  // The Canvas view's canvas and its bitmaprenderer context, made once;
  // null, back in SVG, when the browser cannot show a bitmap on a canvas.
  function bitmapView() {
    if (bitmaps === null) {
      const canvas = document.createElement('canvas');
      const context = canvas.getContext('bitmaprenderer');
      if (context === null) {
        viewUnavailable('canvas', 'Canvas is not available: this browser cannot show a bitmap on a canvas.');
        return null;
      }
      canvas.setAttribute('role', 'img');
      canvas.setAttribute('aria-label', GRID_NAME);
      bitmaps = { canvas, context };
    }
    return bitmaps;
  }

  // Asks the Worker for the Canvas view of the grid shown, of view.current
  // for a 3-D grid. At most one is in flight: when its reply shows, a view
  // turned since is asked for then. `start`, when given, is when the user
  // began waiting, and the status line says the view is being drawn.
  function requestCanvas(start) {
    if (grid === null || worker === null) return;
    if (start !== undefined) $('status').textContent = 'Drawing with Canvas…';
    if (canvasInFlight !== null) {
      if (start !== undefined) canvasInFlight.waiting = start;
      return;
    }
    const id = ++nextId;
    const timer = setTimeout(() => viewTimedOut('Canvas'), TIME_LIMIT_MS);
    canvasInFlight = { id, key: viewKey(), start: start ?? performance.now(), timer };
    const [azimuth, elevation, zoom, perspective] = view === null ? [NaN, NaN, 1, 0] : view.current;
    worker.postMessage({
      id,
      canvas: [pixels('width'), pixels('height'), devicePixelRatio, azimuth, elevation, zoom, perspective],
    });
  }

  function onCanvasReply(reply) {
    const { key, start, timer, waiting } = canvasInFlight;
    clearTimeout(timer);
    canvasInFlight = null;
    if (reply.internal !== undefined) {
      failView(`Internal error: the plotter stopped on this view; this is a bug.\n${reply.internal}`);
      return;
    }
    if (reply.error !== undefined) {
      if (reply.unsupported) viewUnavailable('canvas', `Canvas is not available: ${reply.error}.`);
      else if (mode === 'canvas') fallBackToSvg(`The grid could not be drawn with Canvas: ${reply.error}`);
      return;
    }
    const target = bitmapView();
    if (target === null) {
      reply.bitmap.close?.();
      return;
    }
    const { canvas, context } = target;
    canvas.width = reply.bitmap.width;
    canvas.height = reply.bitmap.height;
    context.transferFromImageBitmap(reply.bitmap);
    // The bitmap's CSS size, its height following from the box's aspect
    // ratio, rather than the rounded bitmap's, so a narrow panel shrinks the
    // view without stretching it.
    canvas.style.width = `${reply.width}px`;
    canvas.style.aspectRatio = `${reply.width} / ${reply.height}`;
    canvasKept = { key, ms: performance.now() - start };
    if (mode !== 'canvas') return;
    // The view was turned while this one was drawn. Turning in Canvas shows
    // each view drawn as it comes, but one older than the view on screen,
    // shown in SVG or WebGL, waits for the view asked for now.
    const turned = key !== viewKey();
    if (turned && $('grid').firstElementChild !== canvas && shownKey !== key) {
      requestCanvas(waiting ?? start);
      return;
    }
    showChild(canvas, key);
    showDrawn(canvasKept.ms);
    if (turned) requestCanvas();
  }

  // The size, in pixels, of the largest box of the aspect ratio of window
  // [x1, x2, y1, y2] that fits in the Width and Height asked for, as the
  // SVG view letterboxes.
  function letterbox(window) {
    const fit = (id) => {
      const n = pixels(id);
      return Number.isFinite(n) ? Math.min(4096, Math.max(16, Math.round(n))) : 600;
    };
    const [width, height] = [fit('width'), fit('height')];
    const [x1, x2, y1, y2] = window;
    const aspect = Math.abs((x2 - x1) / (y2 - y1));
    const [w, h] =
      width > aspect * height ? [Math.round(aspect * height), height] : [width, Math.round(width / aspect)];
    return [Math.min(width, Math.max(1, w)), Math.min(height, Math.max(1, h))];
  }

  function onGeometryReply(reply) {
    const { start, timer } = geometryInFlight;
    clearTimeout(timer);
    geometryInFlight = null;
    if (reply.internal !== undefined) {
      failView(`Internal error: the plotter stopped on this view; this is a bug.\n${reply.internal}`);
      return;
    }
    if (reply.error !== undefined) {
      dropWebGL();
      if (reply.unsupported) viewUnavailable('webgl', `WebGL is not available: ${reply.error}.`);
      else if (mode === 'webgl') fallBackToSvg(`The grid could not be drawn with WebGL: ${reply.error}`);
      return;
    }
    const { canvas, view: gl } = webgl;
    const [width, height] = letterbox(reply.geometry.window);
    // The height follows from the box's aspect ratio, so a narrow panel
    // shrinks the view without stretching it.
    canvas.style.width = `${width}px`;
    canvas.style.aspectRatio = `${width} / ${height}`;
    canvas.width = Math.round(width * devicePixelRatio);
    canvas.height = Math.round(height * devicePixelRatio);
    gl.setGeometry(reply.geometry);
    webglKept = { id: grid.id, ms: performance.now() - start };
    if (mode === 'webgl') showKept();
  }

  // Shows view.current: turns the WebGL view, or asks the Worker for the
  // SVG or Canvas view.
  function viewChanged() {
    if (mode === 'webgl') {
      // While geometry is collected, the canvas shown, if any, is the grid
      // being replaced; the new one is shown from view.current when it comes.
      if (webgl !== null && geometryInFlight === null) {
        webgl.view.setOrbit(currentOrbit());
        if ($('grid').firstElementChild === webgl.canvas) shownKey = viewKey();
      }
      return;
    }
    if (mode === 'canvas') requestCanvas();
    else project();
  }

  function setMode(next) {
    if (next === mode) return;
    mode = next;
    showMode();
    // While a draw runs, its reply shows the view chosen.
    if (grid !== null) showView();
  }

  // Asks the Worker to draw the kept scene from view.current. At most one
  // projection is in flight: a change while one is pending is drawn when its
  // reply arrives, from the viewpoint current then, so a fast drag does not
  // queue a projection per pointer move. `start` is when the user began
  // waiting; a `quiet` projection leaves the status line as it is.
  function project(start = performance.now(), quiet = false) {
    if (view === null || worker === null) return;
    if (projectInFlight !== null) {
      // The reply to the one in flight keeps a message a quiet request
      // leaves in the status line.
      if (quiet) projectInFlight.quiet = true;
      projectQueued = true;
      return;
    }
    const [azimuth, elevation, zoom, perspective] = view.current;
    const id = ++nextId;
    projectInFlight = { id, key: viewKey(), start, quiet };
    worker.postMessage({
      id,
      project: [azimuth, elevation, zoom, perspective !== 0, pixels('width'), pixels('height'), true],
    });
  }

  function onProjectReply(reply) {
    const { key, start, quiet } = projectInFlight;
    projectInFlight = null;
    if (reply.internal !== undefined) {
      failView(`Internal error: the plotter stopped on this view; this is a bug.\n${reply.internal}`);
      return;
    }
    svgKept = { key, svg: reply.svg, error: reply.error, ms: performance.now() - start };
    if (mode !== 'svg') {
      // Asked for before a switch to another view, which shows the grid now.
      projectQueued = false;
      return;
    }
    showGrid(reply.svg, reply.error, key);
    if (!quiet) showDrawn(reply.error === undefined ? svgKept.ms : null);
    // A view asked for while this one was drawn, unless it was this one.
    if (projectQueued) {
      projectQueued = false;
      if (key !== viewKey()) project(undefined, quiet);
    }
  }

  function onReply(event) {
    const reply = event.data;
    // A trapped instance is unusable whichever request it answers, so even a
    // stale internal reply discards the Worker; the next draw makes a new one.
    if (
      reply.internal !== undefined &&
      !(projectInFlight !== null && reply.id === projectInFlight.id) &&
      !(geometryInFlight !== null && reply.id === geometryInFlight.id) &&
      !(canvasInFlight !== null && reply.id === canvasInFlight.id) &&
      !(inFlight !== null && reply.id === inFlight.id)
    ) {
      failDraw(`Internal error: the plotter stopped; this is a bug.\n${reply.internal}`);
      return;
    }
    if (projectInFlight !== null && reply.id === projectInFlight.id) {
      onProjectReply(reply);
      return;
    }
    if (geometryInFlight !== null && reply.id === geometryInFlight.id) {
      onGeometryReply(reply);
      return;
    }
    if (canvasInFlight !== null && reply.id === canvasInFlight.id) {
      onCanvasReply(reply);
      return;
    }
    if (inFlight === null || reply.id !== inFlight.id) return;
    const { start } = inFlight;
    clearTimeout(inFlight.timer);
    inFlight = null;
    if (reply.internal !== undefined) {
      failDraw(`Internal error: the plotter stopped on this input; this is a bug.\n${reply.internal}`);
      return;
    }
    showText($('fits'), reply.fits, reply.fitsError);
    showText($('ast'), reply.ast, reply.astError);
    const ms = performance.now() - start;
    canvasKept = null;
    if (reply.svgError !== undefined) {
      endView();
      $('views').hidden = true;
      showGrid(undefined, reply.svgError);
      $('status').textContent = `Drawn in ${Math.round(ms)} ms.`;
      return;
    }
    grid = { id: reply.id, is3d: reply.is3d && reply.orbit.length === 4 };
    if (grid.is3d) {
      startView(reply.orbit);
    } else {
      endView();
      if (mode === 'webgl') mode = 'svg';
    }
    svgKept = { key: viewKey(), svg: reply.svg, ms };
    $('views').hidden = false;
    showMode();
    showView(start);
  }

  function timedOut() {
    failDraw(
      `Stopped: drawing took longer than ${TIME_LIMIT_MS / 1000} s. ` +
        'Some settings, such as a very small Tol or a very large MinTick, ' +
        'make a grid take minutes.',
    );
  }

  // The size as typed, for the plotter to check: a blank field or text that
  // is not a number is NaN.
  function pixels(id) {
    const text = $(id).value.trim();
    return text === '' ? NaN : Number(text);
  }

  async function redraw() {
    const mine = ++generation;
    // A draw still running, or the collecting of its geometry for WebGL, is
    // abandoned, so an edit always takes effect however long the previous
    // inputs take to draw.
    if (inFlight !== null || geometryInFlight !== null || canvasInFlight !== null) stopWorker();
    // A projection still pending is of the grid this draw replaces, so its
    // reply is dropped, and the controls and the switch act on no grid until
    // this draw's result shows or hides them.
    dropView();
    grid = null;
    $('status').textContent = 'Drawing…';
    let module;
    try {
      if (compiled === null) compiled = WebAssembly.compile(wasmBytes());
      module = await compiled;
    } catch (e) {
      failDraw(`Internal error: the plotter could not be loaded; this is a bug.\n${e}`);
      return;
    }
    if (mine !== generation) return;
    if (worker === null) worker = startWorker(module);
    const id = ++nextId;
    inFlight = { id, start: performance.now(), timer: setTimeout(timedOut, TIME_LIMIT_MS) };
    worker.postMessage({
      id,
      args: [
        $('header').value,
        $('plot-settings').value,
        $('fitschan-settings').value,
        pixels('width'),
        pixels('height'),
        $('version').value,
        true,
      ],
    });
  }

  function clamp(value, low, high) {
    return Math.min(high, Math.max(low, value));
  }

  // The camera controls. They are always listened to and do nothing unless
  // a 3-D grid is shown.
  const gridEl = $('grid');
  gridEl.addEventListener('pointerdown', (event) => {
    if (view === null || event.button !== 0) return;
    event.preventDefault();
    gridEl.setPointerCapture(event.pointerId);
    drag = { pointerId: event.pointerId, x: event.clientX, y: event.clientY };
  });
  gridEl.addEventListener('pointermove', (event) => {
    if (view === null || drag === null || event.pointerId !== drag.pointerId) return;
    const dx = event.clientX - drag.x;
    const dy = event.clientY - drag.y;
    if (dx === 0 && dy === 0) return;
    drag.x = event.clientX;
    drag.y = event.clientY;
    // Dragging right lowers the azimuth; dragging down raises the eye.
    view.current[0] -= DEGREES_PER_PIXEL * dx;
    view.current[1] = clamp(view.current[1] + DEGREES_PER_PIXEL * dy, MIN_ELEVATION, MAX_ELEVATION);
    viewChanged();
  });
  const endDrag = (event) => {
    if (drag !== null && event.pointerId === drag.pointerId) drag = null;
  };
  gridEl.addEventListener('pointerup', endDrag);
  gridEl.addEventListener('pointercancel', endDrag);
  gridEl.addEventListener(
    'wheel',
    (event) => {
      if (view === null || !Number.isFinite(event.deltaY) || event.deltaY === 0) return;
      event.preventDefault();
      // Scrolling up (negative deltaY) zooms in, by ZOOM_STEP per
      // POINTS_PER_ZOOM_STEP of scroll, so a trackpad's small deltas zoom
      // smoothly.
      const factor = Math.pow(ZOOM_STEP, -event.deltaY / POINTS_PER_ZOOM_STEP);
      view.current[2] = clamp(view.current[2] * factor, MIN_ZOOM, MAX_ZOOM);
      viewChanged();
    },
    { passive: false },
  );
  function resetView() {
    if (view === null) return;
    view.current = view.auto.slice();
    $('perspective').checked = view.current[3] !== 0;
    viewChanged();
  }
  gridEl.addEventListener('dblclick', resetView);
  $('reset-view').addEventListener('click', resetView);
  $('perspective').addEventListener('change', () => {
    if (view === null) return;
    view.current[3] = $('perspective').checked ? 1 : 0;
    viewChanged();
  });

  $('view-svg').addEventListener('change', () => {
    if ($('view-svg').checked) setMode('svg');
  });
  $('view-canvas').addEventListener('change', () => {
    if ($('view-canvas').checked) setMode('canvas');
  });
  $('view-webgl').addEventListener('change', () => {
    if ($('view-webgl').checked) setMode('webgl');
  });

  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(redraw, REDRAW_DELAY_MS);
  }

  // As the CGI page's loadExample does: the header, the Plot settings and
  // the version character come from the example.
  function loadExample(index) {
    const example = PLOTTER_EXAMPLES[index];
    $('header').value = example.header;
    $('plot-settings').value = example.settings;
    $('version').value = example.version.trim();
    clearTimeout(timer);
    redraw();
  }

  const menu = $('example');
  PLOTTER_EXAMPLES.forEach((example, i) => {
    const option = document.createElement('option');
    option.value = String(i);
    option.textContent = example.name;
    menu.appendChild(option);
  });
  menu.addEventListener('change', () => loadExample(Number(menu.value)));
  for (const id of inputs) $(id).addEventListener('input', schedule);

  loadExample(0);
})();
