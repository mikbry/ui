# Noto Sans Arabic Regular, Medium and Bold

All three panes of the parity viewer draw Arabic with these files: static
regular-width instances of the Noto Sans Arabic font from
[Google Fonts revision 97b86ff6](https://github.com/google/fonts/tree/97b86ff6f36da243cc5de16185f9e82eebec2970/ofl/notosansarabic),
which the pinned documentation uses for `[data-lang="ar"]`. The upstream variable
font is `NotoSansArabic[wdth,wght].ttf`. Its SHA-256 is
`63111b5b2e074dd48cc67692e0a2726d86ee94c1c37fe8598257b7b4e87e869e`.
The instances use the same [SIL Open Font License](OFL.txt).

```sh
for instance in Regular:400 Medium:500 Bold:700; do
  fonttools varLib.instancer 'NotoSansArabic[wdth,wght].ttf' wdth=100 wght=${instance#*:} \
    --no-recalc-timestamp -o NotoSansArabic-${instance%:*}.ttf
done
```

Generated with FontTools 4.61.1. The instances keep the variable font's default
names, so a browser reports the same face name for all three. SHA-256:

- Regular `65efad4885c590b640d9601b8cc6d9b66026e9ff74154ac600207600842c0f70`
- Medium `3fed0849ae477b5535bc2d4fb0acf59adbed07f9e844fe1e27219b6b32bc8932`
- Bold `862feea3f560d0a974103b2b5f80d767abea4dde58f9e0873c14b3afcbf4296e`
