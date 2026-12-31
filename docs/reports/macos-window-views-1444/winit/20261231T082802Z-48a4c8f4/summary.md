| Run | Window | Valid | Drawn / skipped | Redraw busy, median / max ms | Redraw with the wait for a drawable, median / max ms | Wake busy, max ms | Over 16 ms (after first frame) | Close until return ms | Footprint start / last / peak MiB | Processor % | Processor at rest % | Events after 5 s | View runs |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| table-10 | winit | yes | 362 / 11 | 4.45 / 12.79 | 4.55 / 17.14 | 6.12 | 1 (0) | 12.71 | 2 / 450 / 456 | 5.55 | 5.01 | 1935 | 308 |
| table-1000 | winit | yes | 5161 / 18 | 4.85 / 140.43 | 5.60 / 152.01 | 66.34 | 25 (23) | 13.84 | 2 / 451 / 454 | 88.94 | 90.44 | 14001 | 5172 |
| table-idle | winit | yes | 60 / 10 | 2.10 / 73.60 | 4.90 / 79.49 | 0.01 | 7 (5) | 9.72 | 2 / 100 / 447 | 0.66 | 0.00 | 580 | 1 |
