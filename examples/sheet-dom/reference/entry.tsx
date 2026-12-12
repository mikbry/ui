import * as React from 'react';
import { createRoot } from 'react-dom/client';
import { Sheet, SheetContent, SheetTitle, SheetTrigger } from './sheet';

const side = new URLSearchParams(location.search).get('side') === 'left' ? 'left' : 'right';
createRoot(document.getElementById('root')!).render(<>
  <h1>Sheet settings</h1>
  <p>Open any edge. Tab stays in the Sheet. Escape, Close or an outside press dismisses it.</p>
  <button id="before">Before</button>
  <Sheet>
    <SheetTrigger id={'open-' + side}>{side === 'left' ? 'Left' : 'Right'}</SheetTrigger>
    <SheetContent side={side} aria-describedby={undefined} data-side={side}>
      <div className="fixture-content">
        <SheetTitle>{side} settings</SheetTitle>
        <label>Name <input id={side + '-input'} defaultValue="Ada" /></label>
        <button id={side + '-action'}>Keep editing</button>
        <button disabled>Unavailable</button>
        <p style={{height: 1000}}>Scrollable Sheet content</p>
      </div>
    </SheetContent>
  </Sheet>
  <button id="after">After</button>
  <p id="status">No background actions</p>
</>);
window.sheetReference = true;
