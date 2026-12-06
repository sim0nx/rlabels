//! Button icons: craft's built-in set (Lucide) plus the app's own drawings in the same style for
//! what the set lacks (printer, 2D code, the data table, import and export).

use craft::behavior::IconId;
use craft::ui::primitives::{AppIcons, register_app_icons};

macro_rules! app_icons {
    ($($name:literal => $file:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../../icons/", $file)).as_slice())),*]
    };
}

static APP_ICONS: AppIcons = AppIcons::new(
    "rlabels",
    Some(2.0),
    app_icons! {
        "rl_printer" => "printer.svg",
        "rl_qr_code" => "qr-code.svg",
        "rl_table" => "table.svg",
        "rl_export" => "export.svg",
        "rl_import" => "import.svg",
        "rl_select" => "select.svg",
        "rl_line" => "line.svg",
        "rl_braces" => "braces.svg",
        "rl_scan_tape" => "scan-tape.svg",
        "rl_fit" => "fit.svg",
        "rl_fill_width" => "fill-width.svg",
        "rl_fill_height" => "fill-height.svg",
    },
);

/// Registers the app's icons; call before the first frame.
pub fn register() {
    register_app_icons(&APP_ICONS);
}

pub const NEW: IconId = IconId::new("new_file");
pub const OPEN: IconId = IconId::new("folder_open");
pub const SAVE: IconId = IconId::new("save");
pub const UNDO: IconId = IconId::new("undo");
pub const REDO: IconId = IconId::new("redo");
pub const ZOOM_IN: IconId = IconId::new("zoom_in");
pub const ZOOM_OUT: IconId = IconId::new("zoom_out");
pub const FIT: IconId = IconId::new("rl_fit");
pub const SETTINGS: IconId = IconId::new("settings");
pub const PRINT: IconId = IconId::new("rl_printer");
pub const DELETE: IconId = IconId::new("trash");
pub const DUPLICATE: IconId = IconId::new("copy");
pub const SHOWN: IconId = IconId::new("eye");
pub const HIDDEN: IconId = IconId::new("eye_off");
pub const LOCKED: IconId = IconId::new("lock");
pub const UNLOCKED: IconId = IconId::new("lock_open");
pub const REFRESH: IconId = IconId::new("refresh");
pub const PREV: IconId = IconId::new("chevron_left");
pub const NEXT: IconId = IconId::new("chevron_right");
pub const FIRST: IconId = IconId::new("chevrons_left");
pub const LAST: IconId = IconId::new("chevrons_right");
pub const ADD: IconId = IconId::new("plus");
pub const REMOVE: IconId = IconId::new("close");
pub const TABLE: IconId = IconId::new("rl_table");
pub const IMPORT: IconId = IconId::new("rl_import");
pub const EXPORT: IconId = IconId::new("rl_export");
pub const DETECT: IconId = IconId::new("rl_scan_tape");
pub const VARIABLE: IconId = IconId::new("rl_braces");
pub const SELECT: IconId = IconId::new("rl_select");
pub const TEXT: IconId = IconId::new("text");
pub const BOX: IconId = IconId::new("square");
pub const ELLIPSE: IconId = IconId::new("circle");
pub const LINE: IconId = IconId::new("rl_line");
pub const CODE: IconId = IconId::new("rl_qr_code");
pub const IMAGE: IconId = IconId::new("image");
pub const ALIGN_LEFT: IconId = IconId::new("align_edge_left");
pub const ALIGN_HCENTER: IconId = IconId::new("align_edge_hcenter");
pub const ALIGN_RIGHT: IconId = IconId::new("align_edge_right");
pub const ALIGN_TOP: IconId = IconId::new("align_edge_top");
pub const ALIGN_VCENTER: IconId = IconId::new("align_edge_vcenter");
pub const ALIGN_BOTTOM: IconId = IconId::new("align_edge_bottom");
pub const UP: IconId = IconId::new("chevron_up");
pub const DOWN: IconId = IconId::new("chevron_down");
pub const DISTRIBUTE_H: IconId = IconId::new("distribute_horizontal");
pub const DISTRIBUTE_V: IconId = IconId::new("distribute_vertical");
pub const FILL_WIDTH: IconId = IconId::new("rl_fill_width");
pub const FILL_HEIGHT: IconId = IconId::new("rl_fill_height");
pub const TEXT_LEFT: IconId = IconId::new("align_left");
pub const TEXT_CENTER: IconId = IconId::new("align_center");
pub const TEXT_RIGHT: IconId = IconId::new("align_right");
pub const TEXT_TOP: IconId = IconId::new("text_align_top");
pub const TEXT_MIDDLE: IconId = IconId::new("text_align_middle");
pub const TEXT_BOTTOM: IconId = IconId::new("text_align_bottom");
