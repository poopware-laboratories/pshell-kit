# pshell-kit

The toolkit that [pShellMaterial](https://github.com/poopware-laboratories/pShellMaterial)'s apps
are made with. The same app runs inside the shell, drawn by it, and as an ordinary window on any
Linux desktop.

So far it holds the drawing: surfaces, text with colour emoji, Material glyphs, the theme's
colours from one seed, and springs for movement. The app interface and the window of its own come
next, as the apps move here from the shell.

    [dependencies]
    pshell-kit = { git = "https://github.com/poopware-laboratories/pshell-kit", tag = "v0.1.0" }

Text is drawn with the fonts in `PSHELL_FONTS`, or Inter, Noto Sans or DejaVu Sans where the system
keeps them; colour emoji with Noto Color Emoji, Twemoji, or the font in `PSHELL_EMOJI`.

## Licence

AGPL-3.0-or-later, as pShellMaterial. The glyphs in `data/glyphs.txt` are Google's Material
Symbols, under [Apache-2.0](LICENSES/Apache-2.0.txt).
