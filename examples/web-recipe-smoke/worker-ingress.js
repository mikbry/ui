// Browser owner adapter. The Rust session owns the tree and latest-value slot;
// the dedicated worker owns computation. No shared WASM memory is involved.
export function connect(api, hostId, { noDrain = false, disposePending = false } = {}) {
  const host = document.getElementById(hostId);
  const id = api.worker_ingress_mount(hostId);
  let worker, frame = null, closed = false, messages = 0, drains = 0;
  const report = { id, messages, drains, closed, framesScheduled: 0, error: null };
  function dispose() {
    if (closed) return;
    closed = true;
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
    dispose();
    document.documentElement.dataset.ingress = 'fail';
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
        if (!wake) throw Error('expected fresh progress after permit');
        if (frame !== null) throw Error('duplicate scheduled frame');
        report.framesScheduled++;
        frame = requestAnimationFrame(() => {
          frame = null; // Re-arm before projection, like taking the Rust slot.
          if (closed || noDrain) return;
          try {
            api.worker_ingress_drain(id);
            drains++;
            report.drains = drains;
            const state = JSON.parse(api.worker_ingress_state(id));
            if (state.highWater < 48) worker.postMessage('next');
            else host.dataset.done = 'true';
          } catch (error) { fail(error); }
        });
        report.pendingFrame = true;
        if (disposePending) {
          report.beforeDispose = JSON.parse(api.worker_ingress_state(id));
          dispose();
        }
      } catch (error) { fail(error); }
    };
    worker.postMessage('next');
  } catch (error) { fail(error); }
  return {
    dispose,
    state() {
      return { ...report, pendingFrame: frame !== null,
        tree: closed ? null : JSON.parse(api.worker_ingress_state(id)) };
    },
  };
}
