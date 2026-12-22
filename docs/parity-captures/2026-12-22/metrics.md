# Capture matrix metrics

Ink: fully covered pixels of the text line; in brackets, the ratio to the reference.
Corners: sum of the per-row insets in px (reference), and the difference from it (web, graphics).
A corner marked * is measured on the inner contour of the border, in all three sources.

| Family | State | Theme | Ink: reference | Ink: web | Ink: graphics | Corners: reference | Corners: web | Corners: graphics |
|---|---|---|---|---|---|---|---|---|
| card | idle | light | 335.854 | 335.854 (1) | 334.62 (0.996) | tl 38.13, tr 38.13, br* 35.72, bl* 35.72 | tl +0.14, tr +0.14, br* 0, bl* 0 | tl +1.73, tr +1.73, br* -1.3, bl* -1.3 |
| card | idle | dark | 335.859 | 335.859 (1) | 336.974 (1.003) | tl 41.9, tr 41.8, br 41.95, bl 41.9 | tl 0, tr 0, br -0.02, bl -0.1 | tl -1.08, tr -0.98, br -1.13, bl -1.08 |
| button | idle | light | 291.363 | 242.243 (0.831) | 291.399 (1) | tl 13.38, tr 13.38, br 13.38, bl 13.38 | tl -12.21, tr -12.21, br -12.21, bl -12.21 | tl +0.18, tr +1.22, br +1.22, bl +0.18 |
| button | idle | dark | 291.322 | 242.149 (0.831) | 293.383 (1.007) | tl 13.38, tr 13.38, br 13.38, bl 13.38 | tl -12.29, tr -12.29, br -12.29, bl -12.29 | tl +0.08, tr +0.06, br +0.06, bl +0.08 |
| button | focus-visible | light | 291.363 | 242.243 (0.831) | 291.399 (1) | tl 12.75, tr 12.75, br 13.38, bl 13.38 | tl -11.05, tr -11.05, br -11.68, bl -11.68 | tl +0.61, tr +2.21, br +2.1, bl +0.46 |
| button | focus-visible | dark | 291.322 | 242.149 (0.831) | 293.383 (1.007) | tl 12.56, tr 12.56, br 13.38, bl 13.38 | tl -10.88, tr -10.87, br -11.68, bl -11.46 | tl +0.06, tr -0.59, br -0.4, bl +0.07 |
| input | idle | light | 266.862 | 267.283 (1.002) | 260.243 (0.975) | tl 13.31, tr 13.31, br* 10.05, bl* 10.05 | tl 0, tr 0, br* 0, bl* 0 | tl -5.54, tr -5.54, br* -5.06, bl* -5.06 |
| input | idle | dark | 266.657 | 267.125 (1.002) | 296.295 (1.111) | tl 13.43, tr 13.42, br 13.43, bl 13.42 | tl 0, tr 0, br 0, bl 0 | tl -6.6, tr -6.59, br -6.6, bl -6.59 |
| input | focus-visible | light | n/a [1] | n/a [1] | n/a [1] | tl* 10.09, tr* 10.09, br* 10.1, bl* 10.1 | tl* 0, tr* 0, br* 0, bl* 0 | tl* -5.38, tr* -5.38, br* -5.39, bl* -5.39 |
| input | focus-visible | dark | n/a [1] | n/a [1] | n/a [1] | tl* 10.05, tr* 10.05, br* 10.05, bl* 10.05 | tl* 0, tr* 0, br* 0, bl* 0 | tl* -3.84, tr* -3.84, br* -3.84, bl* -3.84 |
| badge | idle | light | 67.721 | 84.624 (1.25) | 73.89 (1.091) | tl 25.63, tr 25.63, br 25.63, bl 25.63 | tl n/a [2], tr n/a [3], br n/a [4], bl n/a [4] | tl -16.72, tr -16.72, br -16.72, bl -16.72 |
| badge | idle | dark | 67.668 | 84.621 (1.251) | 74.364 (1.099) | tl 25.61, tr 25.61, br 25.61, bl 25.61 | tl n/a [2], tr n/a [3], br n/a [4], bl n/a [4] | tl -19.08, tr -19.08, br -19.08, bl -19.08 |
| scroll | idle | light | 129.248 | 129.248 (1) | 130.302 (1.008) | tl 13.57, tr 13.57, br 13.57, bl 13.57 | tl 0, tr 0, br 0, bl 0 | tl -0.47, tr -0.47, br -0.47, bl -0.47 |
| scroll | idle | dark | 129.278 | 129.278 (1) | 133.042 (1.029) | tl 13.37, tr 13.37, br 13.37, bl 13.37 | tl 0, tr 0, br 0, bl 0 | tl -1.39, tr -1.39, br -1.39, bl -1.39 |
| toggle | idle | light | 66.896 | 66.896 (1) | 46.187 (0.69) | tl 13.39, tr 0, br 0, bl 13.39 | tl 0, tr 0, br 0, bl 0 | tl -9.84, tr +3.55, br +3.55, bl -9.84 |
| toggle | idle | dark | 66.877 | 66.877 (1) | 54.202 (0.81) | tl 13.33, tr 0, br 0, bl 13.33 | tl 0, tr 0, br 0, bl 0 | tl -10.75, tr +2.58, br +2.58, bl -10.75 |

1. the focused field draws its caret inside the placeholder line, where it would count as ink
2. no distinguishable edge at the top corners (contrast between edge and outside below 8)
3. the edge never reaches half contrast on row 0 from the top
4. no distinguishable edge at the bottom corners (contrast between edge and outside below 8)
