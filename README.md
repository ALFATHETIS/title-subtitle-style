# Subtitle Style

Restyles **only the subtitles** of TITLE (game 1.0.2.1), in the game's own font, with
choices the game does not offer. Everything else on screen stays as it is.

| Setting | Choices |
| --- | --- |
| Weight | Thin, Normal, Bold (the game's own bold face) |
| Outline | Off, Thin, Medium, Thick |
| Color | Red, Blue, Yellow, Green, Orange, Purple, Black, White |
| Size | Small, Normal, Large, Extra Large (Normal is the game's own size) |
| Background box | Off, Light, Dark |
| Shadow | Off, On |
| Height | Low, Normal, High, Higher |

- Subtitles hide the moment the game is paused and come back where they were when you resume.
- A line goes shortly after its voice stops; lines without a voice keep a reading time.
- Letters come from the game's own font library, read while the game runs. No game files are
  shipped or changed.

## Downloads

Two versions, from the Releases page:

| File | For |
| --- | --- |
| `Subtitle-Style-PengVIn-Linux-<version>.zip` | PengVIn on Linux |
| `Subtitle-Style-VISE-Windows-<version>-beta.zip` | Windows runners with VISE: VODKA, LarpCity, CNF-Larp, DILIH, Jaxe and the other forks VISE supports |

### PengVIn (Linux)

1. Drag the `subtitle-style` folder from the zip into `~/.local/share/PengVIn/mods/`.
2. Start the game, then Pause → Settings → PengVIn → Mods → Subtitle Style.

### Windows (VISE plugin, beta)

Needs [VISE](https://github.com/letilav0/VISE) 0.5.2 or newer installed for your runner.

1. Open your VISE folder (the one with `vise_core.dll` and a `plugins` folder).
2. Drag the `plugins` folder from the zip into it, merging folders.
3. Start the game; `vise.log` shows `Subtitle Style ready`.
4. Change settings in `plugins\subtitle-style.ini`; the game picks them up within a second.

The Windows build is a beta: it passes its tests under Wine against a stand-in for VISE, but it
has not been played on Windows yet. Reports are welcome.

Linux runners that load VISE through `LD_PRELOAD` (such as `xmem`) are not supported: VISE has
no game hooks or overlay drawing there. Use PengVIn.

## How it works

- The game hands every piece of UI text to one function; the subtitle element is recognised by
  its name and style. Its text is taken, and the game gets an empty line in its place.
- The game's font library passes through its UI movie loader; the glyph outlines of its subtitle
  faces are read from it.
- Lines are laid out and drawn (outline, shadow and box included) off the drawing thread, then put
  on screen with PengVIn's overlay canvases, or as solid rectangles on VISE's overlay.
- Pause and voice come from the game's own script functions, asked every script tick.

## Building

```bash
cargo test
./scripts/package.sh
```

Windows builds need the `x86_64-pc-windows-gnu` Rust target and MinGW-w64. To run the Windows
tests under Wine:

```bash
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine cargo test --target x86_64-pc-windows-gnu -p subtitle-style-core -p subtitle-style-vise
```

The end-to-end plugin test needs the game's font library, which is not part of this project: set
`SUBTITLE_STYLE_FONTLIB` to a copy taken from your own game, or the test is skipped.

## Layout

| Path | What |
| --- | --- |
| `crates/core` | Font reading, layout, drawing, timing, rectangles: shared by both builds |
| `crates/pengvin` | The PengVIn native mod |
| `crates/vise` | The VISE plugin for Windows |
| `vendor/pengvin-mod` | PengVIn's native mod interface (GPL-3.0-or-later) |
| `packaging` | What goes into each zip |

## License

GPL-3.0-or-later (see `LICENSE`), as the PengVIn mod interface it builds on. VISE is used through
its published C interface (MIT).
