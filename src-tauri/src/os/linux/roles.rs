//! What AT-SPI calls the kinds of elements and their states, and what the brain calls them.

/// Only those that matter here.
pub mod role {
    pub const ALERT: u32 = 2;
    pub const CHECK_BOX: u32 = 7;
    pub const CHECK_MENU_ITEM: u32 = 8;
    pub const COLOR_CHOOSER: u32 = 9;
    pub const COLUMN_HEADER: u32 = 10;
    pub const COMBO_BOX: u32 = 11;
    pub const DESKTOP_ICON: u32 = 13;
    pub const DIAL: u32 = 15;
    pub const DIALOG: u32 = 16;
    pub const FILE_CHOOSER: u32 = 19;
    pub const FONT_CHOOSER: u32 = 22;
    pub const FRAME: u32 = 23;
    pub const ICON: u32 = 26;
    pub const IMAGE: u32 = 27;
    pub const LABEL: u32 = 29;
    pub const LAYERED_PANE: u32 = 30;
    pub const LIST: u32 = 31;
    pub const LIST_ITEM: u32 = 32;
    pub const MENU: u32 = 33;
    pub const MENU_BAR: u32 = 34;
    pub const MENU_ITEM: u32 = 35;
    pub const OPTION_PANE: u32 = 36;
    pub const PAGE_TAB: u32 = 37;
    pub const PAGE_TAB_LIST: u32 = 38;
    pub const PANEL: u32 = 39;
    pub const PASSWORD_TEXT: u32 = 40;
    pub const POPUP_MENU: u32 = 41;
    pub const PROGRESS_BAR: u32 = 42;
    pub const PUSH_BUTTON: u32 = 43;
    pub const RADIO_BUTTON: u32 = 44;
    pub const RADIO_MENU_ITEM: u32 = 45;
    pub const ROOT_PANE: u32 = 46;
    pub const SCROLL_BAR: u32 = 48;
    pub const SCROLL_PANE: u32 = 49;
    pub const SEPARATOR: u32 = 50;
    pub const SLIDER: u32 = 51;
    pub const SPIN_BUTTON: u32 = 52;
    pub const TABLE: u32 = 55;
    pub const TABLE_CELL: u32 = 56;
    pub const TABLE_COLUMN_HEADER: u32 = 57;
    pub const TEAROFF_MENU_ITEM: u32 = 59;
    pub const TERMINAL: u32 = 60;
    pub const TEXT: u32 = 61;
    pub const TOGGLE_BUTTON: u32 = 62;
    pub const TOOL_BAR: u32 = 63;
    pub const TREE: u32 = 65;
    pub const TREE_TABLE: u32 = 66;
    pub const WINDOW: u32 = 69;
    pub const PARAGRAPH: u32 = 73;
    pub const APPLICATION: u32 = 75;
    pub const AUTOCOMPLETE: u32 = 76;
    pub const EDITBAR: u32 = 77;
    pub const ENTRY: u32 = 79;
    pub const CAPTION: u32 = 81;
    pub const DOCUMENT_FRAME: u32 = 82;
    pub const HEADING: u32 = 83;
    pub const SECTION: u32 = 85;
    pub const LINK: u32 = 88;
    pub const TABLE_ROW: u32 = 90;
    pub const TREE_ITEM: u32 = 91;
    pub const DOCUMENT_SPREADSHEET: u32 = 92;
    pub const DOCUMENT_WEB: u32 = 95;
    pub const LIST_BOX: u32 = 98;
    pub const LEVEL_BAR: u32 = 103;
    pub const STATIC: u32 = 116;
    pub const PUSH_BUTTON_MENU: u32 = 129;
    pub const SWITCH: u32 = 130;
}

/// A set of states is a number with a bit for each.
pub mod state {
    pub const ACTIVE: u64 = 1 << 1;
    pub const CHECKED: u64 = 1 << 4;
    pub const EDITABLE: u64 = 1 << 7;
    pub const ENABLED: u64 = 1 << 8;
    pub const EXPANDED: u64 = 1 << 10;
    pub const FOCUSABLE: u64 = 1 << 11;
    pub const FOCUSED: u64 = 1 << 12;
    pub const MULTI_LINE: u64 = 1 << 17;
    pub const PRESSED: u64 = 1 << 20;
    pub const SELECTABLE: u64 = 1 << 22;
    pub const SELECTED: u64 = 1 << 23;
    pub const SENSITIVE: u64 = 1 << 24;
    pub const SHOWING: u64 = 1 << 25;
    pub const VERTICAL: u64 = 1 << 29;
    pub const VISIBLE: u64 = 1 << 30;
    pub const MANAGES_DESCENDANTS: u64 = 1 << 31;
    pub const IS_DEFAULT: u64 = 1 << 39;
    pub const CHECKABLE: u64 = 1 << 41;
    pub const HAS_POPUP: u64 = 1 << 42;

    /// They come as two halves.
    pub fn read(said: Option<Vec<u32>>) -> u64 {
        let said = said.unwrap_or_default();
        let half = |i: usize| u64::from(said.get(i).copied().unwrap_or(0));
        half(0) | half(1) << 32
    }
}

use role::*;
use state::*;

/// A menu, or something in one.
pub fn in_menu(role: u32) -> bool {
    matches!(
        role,
        MENU | MENU_BAR
            | MENU_ITEM
            | POPUP_MENU
            | CHECK_MENU_ITEM
            | RADIO_MENU_ITEM
            | TEAROFF_MENU_ITEM
    )
}

/// `None` if it is not something that is on or off.
pub fn is_on(role: u32, now: u64) -> Option<bool> {
    match role {
        PAGE_TAB => Some(now & (SELECTED | CHECKED) != 0),
        CHECK_BOX | RADIO_BUTTON | SWITCH | TOGGLE_BUTTON | CHECK_MENU_ITEM | RADIO_MENU_ITEM => {
            Some(now & (CHECKED | PRESSED) != 0)
        }
        _ => None,
    }
}

/// It can have far more children than fit on the screen.
pub fn is_long(role: u32, now: u64) -> bool {
    now & MANAGES_DESCENDANTS != 0
        || matches!(
            role,
            TABLE | TREE | TREE_TABLE | LIST | LIST_BOX | LAYERED_PANE | DOCUMENT_SPREADSHEET
        )
}

/// What a tab shows, and not what the tab itself is made of.
pub fn is_page(role: u32) -> bool {
    !matches!(
        role,
        PUSH_BUTTON | TOGGLE_BUTTON | LABEL | STATIC | IMAGE | ICON | SEPARATOR
    )
}

/// Nothing inside it is worth reading, once it has a name.
pub fn is_whole(role: u32) -> bool {
    matches!(
        role,
        PUSH_BUTTON
            | CHECK_BOX
            | RADIO_BUTTON
            | SWITCH
            | SLIDER
            | DIAL
            | SCROLL_BAR
            | SEPARATOR
            | PROGRESS_BAR
            | LEVEL_BAR
            | IMAGE
            | STATIC
    )
}

/// It may hold text of its own, between its children.
pub fn holds_text(role: u32, now: u64) -> bool {
    match role {
        TEXT | ENTRY | PASSWORD_TEXT | TERMINAL | AUTOCOMPLETE | EDITBAR | COMBO_BOX => true,
        SPIN_BUTTON | LABEL | STATIC | CAPTION | PARAGRAPH | HEADING => true,
        _ => now & EDITABLE != 0,
    }
}

/// The kind of an element in the words of the brain. `named`: it has a name of its own. `inside`: the
/// kind of its parent, 0 if that is not known.
pub fn ax(role: u32, now: u64, named: bool, inside: u32) -> &'static str {
    let is = |s: u64| now & s != 0;
    let field = || match is(MULTI_LINE) {
        true => "AXTextArea",
        false => "AXTextField",
    };
    match role {
        PUSH_BUTTON if is(HAS_POPUP) => "AXMenuButton",
        PUSH_BUTTON | COLUMN_HEADER | TABLE_COLUMN_HEADER => "AXButton",
        PUSH_BUTTON_MENU => "AXMenuButton",
        TOGGLE_BUTTON if is(HAS_POPUP) => "AXMenuButton",
        CHECK_BOX | SWITCH | TOGGLE_BUTTON => "AXCheckBox",
        RADIO_BUTTON => "AXRadioButton",
        COMBO_BOX if is(EDITABLE) => "AXComboBox",
        COMBO_BOX => "AXPopUpButton",
        AUTOCOMPLETE => "AXComboBox",
        PASSWORD_TEXT | EDITBAR => "AXTextField",
        SPIN_BUTTON if is(EDITABLE) => "AXTextField",
        SPIN_BUTTON => "AXIncrementor",
        TERMINAL => "AXTextArea",
        TEXT | ENTRY if is(EDITABLE) || role == ENTRY => field(),
        // Something to read, although it looks like a field.
        TEXT if is(FOCUSABLE) => field(),
        TEXT => "AXStaticText",
        // A part of a document that is written in directly.
        PARAGRAPH | SECTION | HEADING | DOCUMENT_FRAME if is(EDITABLE) && is(FOCUSABLE) => {
            "AXTextArea"
        }
        LABEL | STATIC | CAPTION => "AXStaticText",
        LINK => "AXLink",
        PAGE_TAB => "AXRadioButton",
        PAGE_TAB_LIST => "AXTabGroup",
        SLIDER | DIAL => "AXSlider",
        // In a menu bar and in a menu, this is the item that opens the next one.
        MENU if in_menu(inside) && named => "AXMenuItem",
        MENU | POPUP_MENU => "AXMenu",
        MENU_ITEM | CHECK_MENU_ITEM | RADIO_MENU_ITEM | TEAROFF_MENU_ITEM => "AXMenuItem",
        MENU_BAR => "AXMenuBar",
        // On a page this is only a point in a list.
        LIST_ITEM if !is(SELECTABLE) && !is(FOCUSABLE) => "AXGroup",
        LIST_ITEM | TREE_ITEM | TABLE_ROW => "AXRow",
        TABLE_CELL => "AXCell",
        ICON | IMAGE | DESKTOP_ICON => "AXImage",
        DOCUMENT_WEB => "AXWebArea",
        FRAME | DIALOG | FILE_CHOOSER | COLOR_CHOOSER | FONT_CHOOSER => "AXWindow",
        WINDOW | ALERT if inside == APPLICATION => "AXWindow",
        TOOL_BAR => "AXToolbar",
        SCROLL_PANE => "AXScrollArea",
        SCROLL_BAR => "AXScrollBar",
        PROGRESS_BAR | LEVEL_BAR => "AXProgressIndicator",
        SEPARATOR => "AXSplitter",
        _ => "AXGroup",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_get_the_names_the_brain_knows() {
        let edit = EDITABLE | FOCUSABLE;
        assert_eq!(ax(ENTRY, edit, true, 0), "AXTextField");
        assert_eq!(ax(TEXT, edit | MULTI_LINE, false, 0), "AXTextArea");
        assert_eq!(ax(TEXT, 0, false, 0), "AXStaticText");
        assert_eq!(ax(MENU, 0, true, MENU_BAR), "AXMenuItem");
        assert_eq!(ax(MENU, 0, false, WINDOW), "AXMenu");
        assert_eq!(ax(LIST_ITEM, 0, false, LIST), "AXGroup");
        assert_eq!(ax(LIST_ITEM, SELECTABLE, false, LIST), "AXRow");
        assert_eq!(ax(TOGGLE_BUTTON, HAS_POPUP, true, 0), "AXMenuButton");
        assert_eq!(ax(PARAGRAPH, edit, false, 0), "AXTextArea");
        // The brain finds the open tabs of a window by these two.
        assert_eq!(ax(PAGE_TAB, SELECTED, true, PAGE_TAB_LIST), "AXRadioButton");
        assert_eq!(ax(PAGE_TAB_LIST, 0, false, 0), "AXTabGroup");
        assert_eq!(is_on(PAGE_TAB, SELECTED), Some(true));
        assert_eq!(is_on(CHECK_BOX, 0), Some(false));
        assert_eq!(is_on(PUSH_BUTTON, PRESSED), None);
    }

    #[test]
    fn states_come_in_two_halves() {
        let now = read(Some(vec![1 << 25 | 1 << 12, 1 << 10]));
        assert!(now & SHOWING != 0 && now & FOCUSED != 0 && now & HAS_POPUP != 0);
        assert_eq!(read(None), 0);
    }
}
