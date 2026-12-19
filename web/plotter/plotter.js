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
// A 3-D grid can also be shown in WebGL (PlotterWebGL, webgl.js bundled by
// the build). The Worker then draws the grid once more, collecting its
// lines and texts, and the page turns that geometry on the GPU: the camera
// controls then send the Worker nothing. Collecting runs to the same time
// limit as a draw, an edit stops it as it stops a draw, and the grid shown
// stays until the new one's geometry replaces it.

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
  let mode = 'svg'; // how a 3-D grid is shown: 'svg' or 'webgl'
  let webgl = null; // the WebGL view: { view, canvas, shown }, or null
  let geometryInFlight = null; // the geometry the Worker is collecting: { id, start, timer }
  // A drawn grid's SVG, { svg, error }, kept while its WebGL view is collected,
  // to show if that fails; null otherwise.
  let heldGrid = null;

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
    if (webgl.shown) $('grid').replaceChildren();
    webgl = null;
  }

  // An image already shown is given the new SVG rather than replaced, so a
  // grid being turned keeps showing until its next view has loaded.
  function showGrid(svg, error) {
    dropWebGL();
    const el = $('grid');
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
        img.alt = 'Coordinate grid of the header';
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
    heldGrid = null;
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

  // `start` is when the user began waiting for the grid, for the status line.
  function startView(orbit, start) {
    view = { auto: orbit.slice(), current: orbit.slice() };
    $('perspective').checked = orbit[3] !== 0;
    $('camera').hidden = false;
    $('grid').classList.add('orbit');
    showMode();
    if (mode === 'webgl') startWebGL(start);
  }

  function showMode() {
    $('view-svg').checked = mode === 'svg';
    $('view-webgl').checked = mode === 'webgl';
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
        webgl = { view: new PlotterWebGL.WebGLView(canvas), canvas, shown: false };
      } catch (e) {
        mode = 'svg';
        showMode();
        $('status').textContent = `WebGL is not available: ${e.message}.`;
        return null;
      }
    }
    return webgl;
  }

  // Asks the Worker for the geometry of the grid shown, once.
  function startWebGL(start = performance.now()) {
    if (view === null || worker === null || geometryInFlight !== null) return;
    if (ensureWebGL() === null) return;
    const id = ++nextId;
    geometryInFlight = { id, start, timer: setTimeout(geometryTimedOut, TIME_LIMIT_MS) };
    $('status').textContent = 'Drawing in WebGL…';
    worker.postMessage({ id, webgl: [] });
  }

  // The Worker is stopped, so the grid stays in SVG and cannot be turned
  // until the next draw.
  function geometryTimedOut() {
    const held = heldGrid;
    mode = 'svg';
    showMode();
    stopWorker();
    endView();
    if (held !== null) showGrid(held.svg, held.error);
    $('status').textContent =
      `Stopped: drawing in WebGL took longer than ${TIME_LIMIT_MS / 1000} s. ` +
      'Pick WebGL again after the next edit to retry.';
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
    const held = heldGrid;
    heldGrid = null;
    if (reply.internal !== undefined) {
      // Back to SVG, so that the next draw shows a grid and the switch to
      // try WebGL again, rather than failing the same way.
      mode = 'svg';
      showMode();
      stopWorker();
      endView();
      showGrid(undefined, `Internal error: the plotter stopped on this view; this is a bug.\n${reply.internal}`);
      return;
    }
    if (reply.error !== undefined) {
      mode = 'svg';
      showMode();
      dropWebGL();
      if (held !== null) showGrid(held.svg, held.error);
      // The view may have been turned while the geometry was collected.
      project();
      $('status').textContent = `The grid could not be drawn in WebGL: ${reply.error}`;
      return;
    }
    if (mode !== 'webgl' || ensureWebGL() === null) return;
    const { canvas, view: gl } = webgl;
    const [width, height] = letterbox(reply.geometry.window);
    // The height follows from the canvas's own aspect ratio, so a narrow
    // panel shrinks the view without stretching it.
    canvas.style.width = `${width}px`;
    canvas.width = Math.round(width * devicePixelRatio);
    canvas.height = Math.round(height * devicePixelRatio);
    const el = $('grid');
    el.classList.remove('error');
    el.replaceChildren(canvas);
    webgl.shown = true;
    if (svgUrl !== null) URL.revokeObjectURL(svgUrl);
    svgUrl = null;
    gl.setGeometry(reply.geometry);
    gl.setOrbit(currentOrbit());
    $('status').textContent = `Drawn in ${Math.round(performance.now() - start)} ms.`;
  }

  // Shows view.current: turns the WebGL view, or asks the Worker for an SVG.
  function viewChanged() {
    if (mode === 'webgl') {
      // While geometry is collected, the canvas shown, if any, is the grid
      // being replaced; the new one is shown from view.current when it comes.
      if (webgl !== null && geometryInFlight === null) webgl.view.setOrbit(currentOrbit());
      return;
    }
    project();
  }

  function setMode(next) {
    if (next === mode) return;
    mode = next;
    showMode();
    if (view === null) return;
    if (mode === 'webgl') {
      startWebGL();
      return;
    }
    // Geometry still being collected is dropped when it comes.
    if (geometryInFlight !== null) $('status').textContent = '';
    project();
  }

  // Asks the Worker to draw the kept scene from view.current. At most one
  // projection is in flight: a change while one is pending is drawn when its
  // reply arrives, from the viewpoint current then, so a fast drag does not
  // queue a projection per pointer move.
  function project() {
    if (view === null || worker === null) return;
    if (projectInFlight !== null) {
      projectQueued = true;
      return;
    }
    const [azimuth, elevation, zoom, perspective] = view.current;
    const id = ++nextId;
    projectInFlight = { id };
    worker.postMessage({
      id,
      project: [azimuth, elevation, zoom, perspective !== 0, pixels('width'), pixels('height'), true],
    });
  }

  function onProjectReply(reply) {
    projectInFlight = null;
    if (reply.internal === undefined && mode === 'webgl') {
      // Asked for before the switch to WebGL, which shows the grid now.
      projectQueued = false;
      return;
    }
    if (reply.internal !== undefined) {
      // The trapped instance is unusable: the next redraw makes a new one.
      stopWorker();
      endView();
      showGrid(
        undefined,
        `Internal error: the plotter stopped on this view; this is a bug.\n${reply.internal}`,
      );
      return;
    }
    showGrid(reply.svg, reply.error);
    if (projectQueued) {
      projectQueued = false;
      project();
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
    // Set first, so that a message about WebGL replaces it.
    $('status').textContent = `Drawn in ${Math.round(performance.now() - start)} ms.`;
    const is3d = reply.is3d && reply.orbit.length === 4;
    if (is3d && mode === 'webgl' && ensureWebGL() !== null) {
      // The grid shown stays until the WebGL view replaces it.
      heldGrid = { svg: reply.svg, error: reply.svgError };
      startView(reply.orbit, start);
      return;
    }
    showGrid(reply.svg, reply.svgError);
    if (is3d) startView(reply.orbit, start);
    else endView();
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
    if (inFlight !== null || geometryInFlight !== null) stopWorker();
    // A projection still pending is of the grid this draw replaces, so its
    // reply is dropped, and the controls do nothing until this draw's result
    // shows or hides them.
    dropView();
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
  const grid = $('grid');
  grid.addEventListener('pointerdown', (event) => {
    if (view === null || event.button !== 0) return;
    event.preventDefault();
    grid.setPointerCapture(event.pointerId);
    drag = { pointerId: event.pointerId, x: event.clientX, y: event.clientY };
  });
  grid.addEventListener('pointermove', (event) => {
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
  grid.addEventListener('pointerup', endDrag);
  grid.addEventListener('pointercancel', endDrag);
  grid.addEventListener(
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
  grid.addEventListener('dblclick', resetView);
  $('reset-view').addEventListener('click', resetView);
  $('perspective').addEventListener('change', () => {
    if (view === null) return;
    view.current[3] = $('perspective').checked ? 1 : 0;
    viewChanged();
  });

  $('view-svg').addEventListener('change', () => {
    if ($('view-svg').checked) setMode('svg');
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
