import { connect } from './worker-ingress.js';

// Own the canvas listener scope and reuse the exact DOM Worker bridge.
export async function connectCanvas(api, hostId, options = {}) {
  const { ownerSignal, ...bridgeOptions } = options;
  const id = await api.worker_canvas_mount(hostId);
  if (ownerSignal?.aborted) {
    api.worker_canvas_dispose(id);
    throw Error('canvas host disposed during mount');
  }
  const listeners = new AbortController();
  const canvas = document.querySelector(`#${hostId} canvas`);
  const facade = {
    worker_ingress_mount: () => id,
    worker_ingress_receive: api.worker_canvas_receive,
    worker_ingress_drain: api.worker_canvas_take,
    worker_ingress_state: api.worker_canvas_state,
    worker_ingress_dispose: () => { listeners.abort(); api.worker_canvas_dispose(id); },
  };
  const connection = connect(facade, hostId, { ...bridgeOptions, draw: api.worker_canvas_draw });
  for (const [type, down] of [['pointerdown', true], ['pointerup', false]]) {
    canvas.addEventListener(type, event => {
      if (!event.isTrusted || !event.isPrimary || event.button !== 0) return;
      const rect = canvas.getBoundingClientRect();
      api.worker_canvas_pointer(id, down, (event.clientX - rect.x) * 480 / rect.width,
        (event.clientY - rect.y) * 144 / rect.height);
    }, { signal: listeners.signal });
  }
  ownerSignal?.addEventListener('abort', connection.dispose, { once: true, signal: listeners.signal });
  return connection;
}
