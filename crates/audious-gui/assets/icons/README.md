# Icons

- Most icons are from [Lucide](https://lucide.dev), under the ISC licence in `LICENSE-LUCIDE`.
- `window-minimize.svg`, `window-maximize.svg`, `window-restore.svg`, `window-close.svg`,
  `maximize-2.svg` and `minimize-2.svg` are drawn for this app (the title bar's window
  buttons). They share one style: a 1.5 stroke inside the middle 12×12 of the 24×24 box, so
  they look like a set. A test in `src/ui/title_bar.rs` checks the stroke width.
  The minimise, maximise, restore and close shapes follow KDE Plasma's Breeze window
  decoration: a down chevron, an up chevron, a diamond and an X.

- `pipette-off.svg` is Lucide's `pipette` with a diagonal slash added, in the style of
  Lucide's other "off" icons (`m2 2 20 20`). Lucide has no crossed-out eyedropper of its own.

- `pixel/` holds a second version of every icon, under the same file name, for the retro interface.
  They are redrawn from the icons above (and share Lucide's licence where those do) on a 12×12
  grid, so each pixel is a 2×2 square of the 24×24 box. The Android app's icons use the same grid.

GPUI tints every icon with the surrounding text color, so the stroke color in the files
doesn't matter. To add an icon, put the SVG here, its pixel version in `pixel/`, and add a `Name => "file.svg",` line to
the `icons!` list in `src/ui/icon.rs`.
