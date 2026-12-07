//! The icons: Lucide (ISC) and three Phosphor text glyphs (MIT), copied from craft-libs with their
//! licences in `icons/`, and the rlabels drawings, embedded in the binary.

use iced::widget::svg::Handle;

/// An embedded SVG icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Icon(&'static [u8]);

impl Icon {
    pub fn handle(self) -> Handle {
        Handle::from_memory(self.0)
    }
}

macro_rules! icons {
    ($($name:ident = $file:literal;)*) => {
        $(pub const $name: Icon = Icon(include_bytes!(concat!("../icons/", $file)));)*
    };
}

icons! {
    NEW = "lucide/file-plus.svg";
    OPEN = "lucide/folder-open.svg";
    SAVE = "lucide/save.svg";
    UNDO = "lucide/undo-2.svg";
    REDO = "lucide/redo-2.svg";
    ZOOM_IN = "lucide/zoom-in.svg";
    ZOOM_OUT = "lucide/zoom-out.svg";
    FIT = "fit.svg";
    SETTINGS = "lucide/settings.svg";
    PRINT = "printer.svg";
    DELETE = "lucide/trash.svg";
    DUPLICATE = "lucide/copy.svg";
    SHOWN = "lucide/eye.svg";
    HIDDEN = "lucide/eye-off.svg";
    LOCKED = "lucide/lock.svg";
    UNLOCKED = "lucide/lock-open.svg";
    REFRESH = "lucide/refresh-cw.svg";
    PREV = "lucide/chevron-left.svg";
    NEXT = "lucide/chevron-right.svg";
    FIRST = "lucide/chevrons-left.svg";
    LAST = "lucide/chevrons-right.svg";
    REMOVE = "lucide/x.svg";
    TABLE = "table.svg";
    IMPORT = "import.svg";
    EXPORT = "export.svg";
    VARIABLE = "braces.svg";
    ADD = "lucide/plus.svg";
    DETECT = "scan-tape.svg";
    SELECT = "select.svg";
    TEXT = "lucide/type.svg";
    BOX = "lucide/square.svg";
    ELLIPSE = "lucide/circle.svg";
    LINE = "line.svg";
    CODE = "qr-code.svg";
    IMAGE = "lucide/image.svg";
    ALIGN_LEFT = "lucide/align-start-vertical.svg";
    ALIGN_HCENTER = "lucide/align-center-vertical.svg";
    ALIGN_RIGHT = "lucide/align-end-vertical.svg";
    ALIGN_TOP = "lucide/align-start-horizontal.svg";
    ALIGN_VCENTER = "lucide/align-center-horizontal.svg";
    ALIGN_BOTTOM = "lucide/align-end-horizontal.svg";
    PLACE_TOP_LEFT = "place-top-left.svg";
    PLACE_TOP_RIGHT = "place-top-right.svg";
    PLACE_BOTTOM_LEFT = "place-bottom-left.svg";
    PLACE_BOTTOM_RIGHT = "place-bottom-right.svg";
    PLACE_CENTER = "place-center.svg";
    UP = "lucide/chevron-up.svg";
    DOWN = "lucide/chevron-down.svg";
    FILL_WIDTH = "fill-width.svg";
    FILL_HEIGHT = "fill-height.svg";
    TEXT_LEFT = "lucide/align-left.svg";
    TEXT_CENTER = "lucide/align-center.svg";
    TEXT_RIGHT = "lucide/align-right.svg";
    TEXT_TOP = "phosphor/text-align-top.svg";
    TEXT_MIDDLE = "phosphor/text-align-middle.svg";
    TEXT_BOTTOM = "phosphor/text-align-bottom.svg";
}
