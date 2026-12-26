# Noto Sans Hebrew Regular, Medium and Bold

All three panes of the parity viewer draw Hebrew with these files: static
regular-width instances of the Noto Sans Hebrew font from
[Google Fonts revision 97b86ff6](https://github.com/google/fonts/tree/97b86ff6f36da243cc5de16185f9e82eebec2970/ofl/notosanshebrew),
which the pinned documentation uses for `[data-lang="he"]`. The upstream variable
font is `NotoSansHebrew[wdth,wght].ttf`. Its SHA-256 is
`7ef36a2c3593758cdb622e1bdef4f84523e92fbc3ccc667438dd80ff54c2de88`.
The instances use the same [SIL Open Font License](OFL.txt).

```sh
fonttools varLib.instancer 'NotoSansHebrew[wdth,wght].ttf' wdth=100 wght=400 -o NotoSansHebrew-Regular.ttf
for instance in Medium:500 Bold:700; do
  fonttools varLib.instancer 'NotoSansHebrew[wdth,wght].ttf' wdth=100 wght=${instance#*:} \
    --no-recalc-timestamp -o NotoSansHebrew-${instance%:*}.ttf
done
```

Generated with FontTools 4.61.1. The instances keep the variable font's default
names, "Noto Sans Hebrew Thin", so a browser reports that for all three. SHA-256:

- Regular `b0960408d28940a200e0db21f81a712b8d0ba060c7b98174526f68de5b881b8e`
- Medium `c9b8b3d2c0e2bc2feed9f871298af5371fe7857b62691fcfd07a2d750918beb6`
- Bold `3527c7cf29af005fbc7772de0596a7553fa5c6d78c610172f552639f921a70da`
