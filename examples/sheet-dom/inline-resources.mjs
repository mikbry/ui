// Optional hermetic delivery for full Chrome environments that deny HTTP
// navigation. Only resource loading changes: actual fixture/compiled bytes,
// browser layout, accessibility, input, and the owned Rust recipe still run.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';

export async function inlineNavigation(root, url) {
  const {pathname,search}=new URL(url);
  assert(['/', '/reference'].includes(pathname));
  const read=file=>readFile(resolve(root,file));
  const data=(type,bytes)=>`data:${type};base64,${bytes.toString('base64')}`;
  const tokens=data('text/css',await read('target/sheet-reference/tokens.css'));
  let html=(await read(pathname==='/'?'examples/sheet-dom/index.html':'examples/sheet-dom/reference/index.html')).toString();
  if (pathname==='/') {
    const glue=data('text/javascript',await read('target/sheet-dom-pkg/sheet_dom.js'));
    const wasm=(await read('target/sheet-dom-pkg/sheet_dom_bg.wasm')).toString('base64');
    assert(html.includes("import init, * as recipe from './pkg/sheet_dom.js';\nawait init();"));
    html=html.replace("import init, * as recipe from './pkg/sheet_dom.js';\nawait init();",
      `import init, * as recipe from '${glue}';\nawait init({module_or_path:Uint8Array.from(atob('${wasm}'),c=>c.charCodeAt(0))});`);
  } else {
    html=html.replace('href="/reference.css"',`href="${data('text/css',await read('target/sheet-reference/reference.css'))}"`)
      .replace('href="/tokens.css"',`href="${tokens}"`)
      .replace('src="/reference.js"',`src="${data('text/javascript',await read('target/sheet-reference/reference.js'))}"`);
  }
  html=html.replace('<meta charset="utf-8">',`<meta charset="utf-8"><script>window.sheetTokensURL=${JSON.stringify(tokens)}</script>`);
  // data: URLs expose their query in location.search but also include it in
  // the response body. An EOF comment keeps it out of the visible fixture.
  return 'data:text/html;charset=utf-8,'+encodeURIComponent(html+'<!--')+search;
}
