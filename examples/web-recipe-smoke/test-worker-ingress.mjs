// Failure/lifecycle tests for the owner adapter. These mocks are NOT browser
// delivery evidence; check-worker-ingress.mjs supplies that separate proof.
import assert from 'node:assert/strict';
import test from 'node:test';
import { connect } from './worker-ingress.js';

function fixture(t, { scheduleFails = false, drainFails = false, startupFails = false, drawFails = false, rearmDuringDrain = false } = {}) {
  const saved = new Map(['document', 'Worker', 'requestAnimationFrame', 'cancelAnimationFrame']
    .map(name => [name, Object.getOwnPropertyDescriptor(globalThis, name)]));
  t.after(() => {
    for (const [name, descriptor] of saved) {
      if (descriptor) Object.defineProperty(globalThis, name, descriptor);
      else delete globalThis[name];
    }
  });
  const host = { dataset: {} }, root = { dataset: {} }, calls = [], frames = new Map();
  let worker, pending = false, disposed = false;
  globalThis.document = { getElementById: () => host, documentElement: root };
  globalThis.Worker = class {
    constructor() {
      if (startupFails) throw Error('worker startup failed');
      worker = this;
    }
    postMessage(value) { calls.push(value); }
    terminate() { calls.push('terminate'); }
  };
  globalThis.requestAnimationFrame = callback => {
    if (scheduleFails) throw Error('schedule failed');
    frames.set(1, callback); return 1;
  };
  globalThis.cancelAnimationFrame = id => { calls.push('cancel'); frames.delete(id); };
  const api = {
    worker_ingress_mount: () => 1,
    worker_ingress_receive() { assert(!disposed); pending = true; return true; },
    worker_ingress_drain() {
      if (drainFails) throw Error('projection failed');
      pending = false;
    },
    worker_ingress_state: () => JSON.stringify({ pending, highWater: 48 }),
    worker_ingress_dispose() { disposed = true; pending = false; calls.push('dispose'); },
  };
  const connection = connect(api, 'app', { rearmDuringDrain,
    draw: drawFails || rearmDuringDrain ? () => {
      calls.push('draw'); if (drawFails) throw Error('surface acquisition failed');
    } : null,
  });
  return { connection, calls, root, frames, get worker() { return worker; },
    message() { worker.onmessage({ isTrusted: true, data: '[[16,42]]' }); },
    frame() { const callback = frames.get(1); frames.clear(); callback(); },
    get pending() { return pending; }, get disposed() { return disposed; } };
}

test('failed scheduling closes accepted state and terminates the producer', t => {
  const f = fixture(t, { scheduleFails: true });
  f.message();
  assert(f.disposed && !f.pending);
  assert.equal(f.connection.state().pendingFrame, false);
  assert.match(f.connection.state().error, /schedule failed/);
  assert.deepEqual(f.calls, ['next', 'terminate', 'dispose']);
  assert.equal(f.worker.onmessage, null);
  assert.equal(f.root.dataset.ingress, 'fail');
});

test('failed projection closes rather than silently accepting future work', t => {
  const f = fixture(t, { drainFails: true });
  f.message(); f.frame();
  assert(f.disposed && !f.pending);
  assert.match(f.connection.state().error, /projection failed/);
  assert.equal(f.calls.filter(call => call === 'next').length, 1);
});

test('disposal cancels scheduled output, removes handlers and is idempotent', t => {
  const f = fixture(t);
  f.message();
  const lateCallback = f.worker.onmessage, cancelledFrame = f.frames.get(1);
  f.connection.dispose(); f.connection.dispose();
  assert.deepEqual(f.calls, ['next', 'cancel', 'terminate', 'dispose']);
  assert.equal(f.frames.size, 0);
  assert.equal(f.worker.onerror, null);
  assert.equal(f.worker.onmessageerror, null);
  lateCallback({ isTrusted: true, data: 'late' }); cancelledFrame();
  assert(f.disposed && !f.pending);
  assert.equal(f.connection.state().drains, 0);
});

test('worker startup failure disposes the Rust session', t => {
  const f = fixture(t, { startupFails: true });
  assert(f.disposed);
  assert.match(f.connection.state().error, /worker startup failed/);
});

test('worker error cancels any pending frame and closes the session', t => {
  const f = fixture(t);
  f.message();
  let prevented = false;
  f.worker.onerror({ message: 'computation failed', preventDefault() { prevented = true; } });
  assert(prevented && f.disposed && !f.pending);
  assert.equal(f.frames.size, 0);
  assert.match(f.connection.state().error, /computation failed/);
});


test('canvas draw failure closes the mount before another worker permit', t => {
  const f = fixture(t, { drawFails: true });
  f.message(); f.frame();
  assert(f.disposed && !f.pending);
  assert.match(f.connection.state().error, /surface acquisition failed/);
  assert.equal(f.calls.filter(call => call === 'next').length, 1);
  assert.equal(f.connection.state().drains, 0);
});

test('disposing a held canvas drain releases it without drawing or accepting late output', t => {
  const f = fixture(t, { rearmDuringDrain: true });
  f.message(); f.frame();
  assert.equal(f.connection.state().draining, true);
  assert.deepEqual(f.calls, ['next','next']);
  const late = f.worker.onmessage;
  f.connection.dispose();
  late({isTrusted:true, data:'late'});
  assert.equal(f.connection.state().draining, false);
  assert(!f.calls.includes('draw'));
  assert.equal(f.connection.state().messages, 1);
});
