// One screenshot of one page instance, shared by compare-computed-styles.mjs
// (`--out-dir`) and capture-matrix.mjs: the page's own shot report is read and
// checked in the same instance that produces the PNG.
import { withRetry } from './compare-lib.mjs';

/**
 * `cdp` is the measure-input-text.mjs module. `check` returns problems; any
 * problem fails the capture and no PNG is returned.
 */
export async function captureShot(cdp, { url, width, height, side, label, check }) {
  const one = async () => cdp.withPage(url, async (page) => {
    await page.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    await cdp.evaluate(page, 'document.fonts.ready.then(() => true)', { awaitPromise: true });
    await new Promise((r) => setTimeout(r, 150));
    const report = await cdp.evaluate(page, 'typeof window.__shotReport === "function" ? window.__shotReport() : null');
    if (!report) throw new Error(`${side}: the page published no shot report (self-check failed or ?shot= not applied)`);
    const problems = check(report);
    if (problems.length) throw new Error(`${side} ${label}: ${problems.join('; ')}`);
    const shot = await page.send('Page.captureScreenshot', { format: 'png' });
    return { report, png: Buffer.from(shot.data, 'base64') };
  });
  const result = await withRetry(
    async () => {
      try { return { ok: true, ...(await one()) }; } catch (error) { return { ok: false, error }; }
    },
    (r) => !r.ok && /Chrome|CDP|timed out/i.test(String(r.error?.message)),
    { onRetry: (r) => console.log(`retrying ${side} capture: ${String(r.error?.message).split('\n')[0]}`) },
  );
  if (!result.ok) throw result.error;
  return { report: result.report, png: result.png };
}
