# rlabels

A label designer for Brother P-touch printers, written in Rust. It is inspired by
[gLabels](https://github.com/j-evins/glabels-qt), prints directly over USB through
[ptouch-rs](https://github.com/vowstar/ptouch-rs) (no CUPS driver needed) and draws its interface with
[craft-libs](https://github.com/storytold/craft-libs).

The first target is the **PT-E550W** on Linux (Debian 13). Other platforms and printers come later.

> Status: early development (phase 1). Printing to a real PT-E550W has not been tested yet; the print
> path is tested against a simulated printer.

## Features

- Designer: text, boxes, ellipses, lines, images and barcodes, with move/resize handles, rotation,
  rulers, grid and snapping, zoom, align and distribute, stacking order, lock and hide, copy/paste,
  undo/redo and a black-and-white print preview.
- Barcodes and 2D codes: QR Code, Data Matrix, Aztec, PDF417, Code 128, Code 39, Code 93, EAN-13,
  EAN-8, UPC-A, UPC-E, ITF and Codabar. Codes snap to whole printer dots so they scan reliably.
- Label setup: built-in TZe tape list (3.5 to 24 mm), length that grows with the content or is
  fixed, margins, orientation (vertical by default) and cutting. Setups can be saved as presets,
  managed in Settings and shared as `.rlpresets` files.
- Tape detection: reads the inserted tape from the printer, offers to switch the label to it and warns
  before printing on the wrong tape.
- Variables and data: text and codes hold `{{name}}` placeholders. Each variable is a data column
  (with a sample value for single labels) or a date. The data table at the bottom shows a CSV or TSV
  file; assign its columns to variables in the column headers, pick a row to preview it on the label,
  and print one label per row.
- Printing: copies, collation, a cut after each label or chain printing (one cut at the end), and
  cancelling a running job.
- Headless batch printing from the command line.

## Install

Download the release tarball, unpack it and run:

```sh
sudo ./install.sh
```

This installs `rlabels` to `/usr/local/bin` and a udev rule
(`/etc/udev/rules.d/60-rlabels-ptouch.rules`) that lets the logged-in user use the printer without
root. Reconnect the printer afterwards. `sudo ./install.sh --uninstall` removes both.

## Build from source

Needs [rustup](https://rustup.rs) (the toolchain is pinned in `rust-toolchain.toml`; Debian's own
`rustc` is too old) and the udev headers:

```sh
sudo apt install build-essential pkg-config libudev-dev
cargo build --release
```

The binary is `target/release/rlabels`. `packaging/linux/dist.sh` builds the release tarball.

## Usage

```sh
rlabels                      # open the designer
rlabels badge.rlabel         # open a design
rlabels printers             # list P-touch printers on USB
rlabels status               # printer state and inserted tape
rlabels print badge.rlabel --csv people.csv --copies 2 --cut chain
rlabels print badge.rlabel --dry-run --png-dir out/   # check without printing
```

See `rlabels print --help` for all options.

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
| `rlabels-profiles` | Tape list, presets, tape detection matching |
| `rlabels-merge` | CSV/TSV merge data, variables and counters |
| `rlabels-printer` | Print jobs, raster packing, USB backend (ptouch-rs) |
| `rlabels` | Designer GUI and command line |

## License

GPL-3.0-or-later (see `LICENSE`). rlabels links ptouch-core, which is GPL-3.0-or-later.
