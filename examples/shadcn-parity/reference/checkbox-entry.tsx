// Real pinned shadcn source, with locked React/Radix/Lucide dependencies.
import * as React from 'react';
import { createRoot } from 'react-dom/client';
import { Checkbox } from './checkbox';

const root = document.querySelector('#checkbox-reference');
createRoot(root).render(<div className="parity-checkbox-row flex flex-wrap items-center gap-4 mt-6">
  <Checkbox aria-label="Unchecked" />
  <Checkbox aria-label="Checked" defaultChecked />
  <Checkbox aria-label="Mixed" defaultChecked="indeterminate" />
  <Checkbox aria-label="Disabled" disabled />
</div>);
