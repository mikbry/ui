// Which panes and directions `verify-message-scroller.mjs` runs for its
// arguments: `[dom] [reference] [gpu] [--dir ltr|rtl] [--motion]`. Apart from
// the script so that `checks.test.mjs` can prove that the entries of
// `checks.mjs` cover everything.
export const HOSTS = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };

export function messageScrollerPlan(argv, env = {}) {
  const hosts = [];
  let only, motion = false;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === '--motion') motion = true;
    else if (argv[i] === '--dir') only = argv[++i] ?? '';
    else if (Object.hasOwn(HOSTS, argv[i])) hosts.push(argv[i]);
    else throw new Error(`unknown argument ${argv[i]}`);
  }
  // Motion is checked left to right only.
  const directions = motion ? ['ltr'] : ['ltr', 'rtl'];
  if (only !== undefined && !directions.includes(only)) throw new Error(`--dir ${only}: not one of ${directions.join(', ')}`);
  return Object.keys(HOSTS)
    .filter(host => (!hosts.length || hosts.includes(host)) && (!env.VIEWER_HOST || host === env.VIEWER_HOST))
    .flatMap(host => (only ? [only] : directions).map(dir => ({ host, dir, motion })));
}
