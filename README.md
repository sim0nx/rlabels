# rlabels

A label designer for Brother P-touch printers, written in Rust. It is inspired by
[gLabels](https://github.com/j-evins/glabels-qt), prints directly over USB through
[ptouch-rs](https://github.com/vowstar/ptouch-rs) (no CUPS driver needed) and draws its interface with
[iced](https://iced.rs).

It works with the Brother P-touch models ptouch-rs supports over USB (`rlabels udev-rules` lists
them). Linux (Debian 13) comes first; other platforms come later.

![The rlabels designer with an asset tag label and its data table](docs/screenshot.png)

The design in the screenshot is [`docs/demo.rlabel`](docs/demo.rlabel), with its data in
[`docs/demo.csv`](docs/demo.csv).

> Status: early development (phase 1). Tested on a real Brother PT-E550W; other models ptouch-rs
> supports should work but are untested.

## Features

- Designer: text, boxes, ellipses, lines, images and barcodes, with move/resize handles, rotation,
  rulers, grid and snapping, zoom, align and distribute, stacking order, lock and hide, cut/copy/paste,
  duplicate, undo/redo, a black-and-white print preview and PNG export. The label is drawn by the
  same renderer that prints it.
- Barcodes and 2D codes: QR Code, Data Matrix, Aztec, PDF417, Code 128, Code 39, Code 93, EAN-13,
  EAN-8, UPC-A, UPC-E, ITF and Codabar. Codes snap to whole printer dots so they scan reliably.
- Label setup: the printer model the label is for (a new label takes the connected printer's), its
  TZe tape list (3.5 mm up to 24 or 36 mm, depending on the model) and print area, length that grows
  with the content or is fixed, margins, orientation (vertical by default) and cutting. Setups can be saved as presets,
  managed in Settings and shared as `.rlpresets` files.
- Printer and tape detection: reads the printer model and inserted tape, offers to switch the label to
  them, warns before printing on the wrong tape and offers to switch a label made for another model.
- Variables and data: text and codes hold `{{name}}` placeholders. Each variable is a data column
  (with a sample value for single labels) or a date, set up in the element's inspector. The data
  table at the bottom shows a CSV or TSV file; assign its columns to variables in the column headers, pick a row to preview it on the label,
  and print one label per row.
- Printing: copies, collation, a cut after each label or chain printing (one cut at the end), and
  cancelling a running job.
- Headless batch printing from the command line.

## Install

### Debian 13 / Ubuntu 26.04

Download `rlabels_X.Y.Z-1_amd64.deb` from the [releases](https://github.com/sim0nx/rlabels/releases)
and install it:

```sh
sudo apt install ./rlabels_0.1.0-1_amd64.deb
```

This installs the designer (with a menu entry and the `.rlabel` file type), the `rlabels` command
and a udev rule (`/usr/lib/udev/rules.d/60-rlabels-ptouch.rules`) that lets the logged-in user use
any supported printer without root. Reconnect the printer afterwards.

### Other Linux distributions

Download the release tarball, unpack it and run:

```sh
sudo ./install.sh
```

This installs `rlabels` to `/usr/local/bin` and the udev rule to `/etc/udev/rules.d/`. The rule is
generated with `rlabels udev-rules`. Reconnect the printer afterwards. `sudo ./install.sh --uninstall`
removes both.

## Build from source

Needs [rustup](https://rustup.rs) (the toolchain is pinned in `rust-toolchain.toml`; Debian's own
`rustc` is too old) and the udev headers:

```sh
sudo apt install build-essential pkg-config libudev-dev
cargo build --release
```

The binary is `target/release/rlabels`. `packaging/linux/dist.sh` builds the release tarball and
`packaging/debian/build-deb.sh` the .deb (needs `cargo install cargo-deb` and
`cargo install --features cli cargo-about`, plus `python3`).

## Releases

Pushing a tag `vX.Y.Z` that matches the version in `Cargo.toml` builds the .deb (on Debian 13,
checked with lintian, test-installed on Debian 13 and Ubuntu 26.04) and the tarball, and publishes
them with `SHA256SUMS` as a GitHub Release. Before tagging, add a `<release>` entry to
`packaging/linux/io.github.sim0nx.rlabels.metainfo.xml`.

## Usage

```sh
rlabels                      # open the designer
rlabels badge.rlabel         # open a design
rlabels printers             # list P-touch printers on USB
rlabels status               # printer state and inserted tape
rlabels print badge.rlabel --csv people.csv --copies 2 --cut chain
rlabels print badge.rlabel --dry-run --png-dir out/   # check without printing
rlabels print badge.rlabel --retarget                 # a design made for another model
rlabels udev-rules           # the udev rule for every supported printer
```

See `rlabels print --help` for all options. A design is made for one printer model; printing it on
another model is refused unless `--retarget` switches it (check the result with `--png-dir`).

## File format

Designs are saved as `.rlabel` files: a zip holding `document.json` (the versioned design),
the embedded images under `assets/` and a `preview.png` thumbnail. Merge data stays a separate file;
its path is stored relative to the design.

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

Git hooks run through [prek](https://github.com/j178/prek): `prek install`.

| Crate | Purpose |
|---|---|
| `rlabels-model` | Document model, `.rlabel` files, undo history |
| `rlabels-barcode` | Barcode and 2D code encoding (rxing) |
| `rlabels-render` | Rendering for screen, PNG and the print head (tiny-skia, cosmic-text, resvg) |
| `rlabels-profiles` | Printer models and their tape lists, presets, tape detection matching |
| `rlabels-merge` | CSV/TSV merge data and variables |
| `rlabels-printer` | Print jobs, raster packing, USB backend (ptouch-rs) |
| `rlabels-editor` | Toolkit-free editing state: selection, tools, undoable edits |
| `rlabels` | Designer GUI (iced) and command line |

## License

GPL-3.0-or-later (see `LICENSE`). rlabels links ptouch-core, which is GPL-3.0-or-later.
The interface icons are from [Lucide](https://lucide.dev) (ISC) and [Phosphor](https://phosphoricons.com)
(MIT); their licences are in `crates/rlabels/icons/`. The app icon's "Aa" uses glyph outlines from
DejaVu Sans Bold (Bitstream Vera licence).
