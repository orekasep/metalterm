//! Free-function API for a tab's user-assigned colour, beside `tabs.rs`'s rename.
//!
//! A separate file because `tabs.rs` sits just under the file-size warning. The shape
//! follows `rename_tab` deliberately: one controller transaction, the header told only on
//! a real edge, and the window marked for restoration. Unlike rename it never touches the
//! public window title, because the title does not depend on colour.

use super::*;

pub(crate) fn set_tab_colour(
    window: &NSWindow,
    id: crate::tab_model::TabId,
    colour: Option<mt_core::TabColour>,
) -> bool {
    let Some(content) = window
        .contentView()
        .and_then(|view| view.downcast::<WindowContentView>().ok())
    else {
        return false;
    };
    let changed = content
        .ivars()
        .tabs
        .borrow_mut()
        .as_mut()
        .is_some_and(|tabs| tabs.set_colour(id, colour));
    if changed
        && let Some(header) = content.ivars().header.borrow().as_ref()
        && let Some(tabs) = content.ivars().tabs.borrow().as_ref()
    {
        header.controller_changed(window, tabs);
    }
    if changed {
        crate::app::invalidate_window_restoration(window);
    }
    changed
}

#[must_use]
pub(crate) fn tab_colour(
    window: &NSWindow,
    id: crate::tab_model::TabId,
) -> Option<mt_core::TabColour> {
    window
        .contentView()
        .and_then(|view| view.downcast::<WindowContentView>().ok())
        .and_then(|content| content.ivars().tabs.borrow().as_ref()?.colour(id))
}
