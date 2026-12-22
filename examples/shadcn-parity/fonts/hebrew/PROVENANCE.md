# Noto Sans Hebrew Regular

The WebGPU Button viewer uses a static regular-width instance of the Noto Sans
Hebrew font from [Google Fonts revision 97b86ff6](https://github.com/google/fonts/tree/97b86ff6f36da243cc5de16185f9e82eebec2970/ofl/notosanshebrew).
The upstream variable font is `NotoSansHebrew[wdth,wght].ttf`. Its SHA-256 is
`7ef36a2c3593758cdb622e1bdef4f84523e92fbc3ccc667438dd80ff54c2de88`.
The static instance uses the same [SIL Open Font License](OFL.txt).

```sh
fonttools varLib.instancer 'NotoSansHebrew[wdth,wght].ttf' wdth=100 wght=400 -o NotoSansHebrew-Regular.ttf
```

Generated with FontTools 4.61.1. The static instance SHA-256 is
`b0960408d28940a200e0db21f81a712b8d0ba060c7b98174526f68de5b881b8e`.
