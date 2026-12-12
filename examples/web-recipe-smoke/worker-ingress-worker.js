// Dedicated worker: owned numeric snapshots only, one bounded batch per permit.
let completed = 0, checksum = 0x272737, busy = false;
self.onmessage = ({ data }) => {
  if (data !== 'next' || busy || completed === 48) throw Error('invalid worker permit');
  busy = true;
  // Simulated computation latency; this timer never polls the UI.
  setTimeout(() => {
    const batch = [];
    for (let i = 0; i < 16; i++) {
      completed++;
      checksum = (((checksum << 7) | (checksum >>> 25)) ^ completed) >>> 0;
      batch.push([completed, checksum]);
    }
    // A deliberately stale tail must not roll the title backward.
    batch.push([completed - 1, 0]);
    self.postMessage(JSON.stringify(batch));
    busy = false;
  }, 80);
};
