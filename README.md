# pshell-kit

The toolkit that [pShellMaterial](https://github.com/poopware-laboratories/pShellMaterial)'s apps
are made with. The same app runs inside the shell, drawn by it, and as an ordinary window on any
Linux desktop.

An app describes its page as a `View`, a list of items such as rows, switches, sliders, chips,
text fields, buttons and pictures, and answers to taps. pShellMaterial lays that out inside the
shell. Elsewhere `pshell_kit::window::run` opens it as a window on any Wayland desktop, drawn the
same way: a finger, the mouse and the keyboard work. The keyboard's layout comes from the desktop.

    [dependencies]
    pshell-kit = { git = "https://github.com/poopware-laboratories/pshell-kit", tag = "v0.2.0" }

Try it with `cargo run --example demo`. `examples/demo.rs` is a whole app in a hundred lines.

| Module | What it holds |
| --- | --- |
| `app` | `App`, `View`, the items, and `Cx`: settings, work on threads, what an app asks for |
| `page` | a whole page: title, body, side, foot, dialog |
| `pen` | how each item is measured and drawn, and where it can be touched |
| `window` | the window on other desktops; the `window` feature, on by default |
| `draw` | surfaces, text with colour emoji, Material glyphs, the theme's colours, springs |
| `settings` | an app's settings: one JSON file |

The colours follow pShellMaterial's own settings where the shell is installed, so an app looks
like the shell around it. Text is drawn with the fonts in `PSHELL_FONTS`, or Inter, Noto Sans or
DejaVu Sans where the system keeps them; colour emoji with Noto Color Emoji, Twemoji, or the font
in `PSHELL_EMOJI`.

## Licence

AGPL-3.0-or-later, as pShellMaterial. The glyphs in `data/glyphs.txt` are Google's Material
Symbols, under [Apache-2.0](LICENSES/Apache-2.0.txt).
