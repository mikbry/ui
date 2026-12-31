| Run | Window | Valid | Drawn / skipped | Redraw busy, median / max ms | Redraw with the wait for a drawable, median / max ms | Wake busy, max ms | Over 16 ms (after first frame) | Close until return ms | Footprint start / last / peak MiB | Processor % | Processor at rest % | Events after 5 s | View runs |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| table-10 | winit | yes | 347 / 10 | 4.65 / 14.32 | 4.75 / 16.54 | 4.51 | 2 (1) | 32.63 | 2 / 453 / 453 | 5.50 | 4.96 | 1865 | 292 |
| table-1000 | winit | yes | 5255 / 13 | 4.80 / 20.44 | 5.55 / 29.73 | 20.23 | 7 (6) | 12.57 | 2 / 441 / 481 | 89.83 | 90.08 | 14206 | 5265 |
| table-idle | winit | yes | 60 / 10 | 1.10 / 14.21 | 1.20 / 17.05 | 0.01 | 1 (0) | 9.50 | 2 / 100 / 453 | 0.55 | 0.00 | 501 | 1 |
