// Browser owner adapter. The Rust session owns the tree and latest-value slot;
// the dedicated worker owns computation. No shared WASM memory is involved.
export function connect(api, hostId, { noDrain = false, disposePending = false,
  // Canvas consumer hooks stay local to this recipe, not a toolkit API.
  draw = null, rearmDuringDrain = false, disposeDuringDrain = false, startDelay = 0,
} = {}) {
  const host = document.getElementById(hostId);
  const id = api.worker_ingress_mount(hostId);
  let worker, frame = null, closed = false, messages = 0, drains = 0;
  let draining = false, deferredWake = false, releaseDrain = null, startup = null;
  const report = { id, messages, drains, closed, framesScheduled: 0, error: null,
    deliveriesDuringDrain: 0, rearmedWake: false, idleWakes: 0 };
  function dispose() {
    if (closed) return;
    closed = true;
    if (startup !== null) clearTimeout(startup);
    startup = null;
    releaseDrain?.(); releaseDrain = null;
    deferredWake = false;
    if (frame !== null) cancelAnimationFrame(frame);
    frame = null;
    if (worker) {
      worker.onmessage = worker.onerror = worker.onmessageerror = null;
      worker.terminate();
    }
    api.worker_ingress_dispose(id);
    Object.assign(report, { closed, pendingFrame: false });
    host.dataset.closed = 'true';
  }
  function fail(error) {
    report.error = String(error);
    try { report.beforeFailure = JSON.parse(api.worker_ingress_state(id)); } catch {}
    dispose();
    document.documentElement.dataset.ingress = 'fail';
  }
  function schedule() {
    if (closed || frame !== null) return;
    if (draining) { deferredWake = true; return; }
    report.framesScheduled++;
    frame = requestAnimationFrame(() => {
      frame = null;
      if (closed || noDrain) return;
      draining = true;
      const finish = () => {
        if (closed) { draining = false; return; }
        try {
          if (draw) draw(id);
          drains++;
          report.drains = drains;
          draining = false;
          const state = JSON.parse(api.worker_ingress_state(id));
          if (deferredWake) { deferredWake = false; schedule(); }
          else if (state.highWater < 48) worker.postMessage('next');
          else host.dataset.done = 'true';
        } catch (error) { draining = false; fail(error); }
      };
      try {
        api.worker_ingress_drain(id); // Canvas takes/re-arms; DOM also projects.
        if (draw && rearmDuringDrain && drains === 0) {
          // Test-only split: real Worker delivery after take, before draw.
          // No timer or synthetic receive drives this interleaving.
          releaseDrain = finish;
          worker.postMessage('next');
        } else finish();
      } catch (error) { draining = false; fail(error); }
    });
  }
  try {
    worker = new Worker('./worker-ingress-worker.js');
    worker.onerror = event => { event.preventDefault(); fail(event.message || 'worker error'); };
    worker.onmessageerror = () => fail('worker message decode failed');
    worker.onmessage = event => {
      try {
        if (closed) return;
        if (!event.isTrusted || typeof event.data !== 'string') throw Error('expected real worker message');
        messages++;
        report.messages = messages;
        const wake = api.worker_ingress_receive(id, event.data);
        if (draining) {
          report.deliveriesDuringDrain++;
          report.rearmedWake = wake;
        } else if (frame === null) report.idleWakes++;
        if (wake) schedule();
        if (draining && releaseDrain) {
          report.duringDrain = JSON.parse(api.worker_ingress_state(id));
          const finish = releaseDrain;
          releaseDrain = null;
          if (disposeDuringDrain) { report.beforeDispose = report.duringDrain; dispose(); }
          finish();
        }
        if (disposePending) {
          report.beforeDispose = JSON.parse(api.worker_ingress_state(id));
          dispose();
        }
      } catch (error) { fail(error); }
    };
    // One automatic startup delay allows the Chrome probe to capture the
    // initial idle scene. It is not a recurring timer or UI poll.
    if (startDelay) startup = setTimeout(() => {
      startup = null;
      try { if (!closed) worker.postMessage('next'); } catch (error) { fail(error); }
    }, startDelay);
    else worker.postMessage('next');
  } catch (error) { fail(error); }
  return {
    dispose,
    state() {
      return { ...report, pendingFrame: frame !== null, draining,
        tree: closed ? null : JSON.parse(api.worker_ingress_state(id)) };
    },
  };
}
