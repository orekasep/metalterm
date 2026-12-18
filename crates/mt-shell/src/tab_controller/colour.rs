//! User-assigned tab colour: one optional preset per record.
//!
//! Kept out of `tab_controller.rs`, which is already above the file-size warning, and
//! shaped exactly like rename: the colour lives on the `TabRecord`, so a cross-window move
//! (which transfers the record itself) keeps it without any transfer-specific code.

use mt_core::TabColour;

use super::TabController;
use crate::tab_model::TabId;

impl TabController {
    /// Returns whether the stored colour changed. A real edge bumps the order generation
    /// so the header's single generation check picks it up; a repeated choice from the
    /// menu is a no-op and costs neither a repaint nor a restoration write.
    pub(crate) fn set_colour(&mut self, id: TabId, colour: Option<TabColour>) -> bool {
        let Some(record) = self.records.iter_mut().find(|record| record.id == id) else {
            return false;
        };
        if record.colour == colour {
            return false;
        }
        record.colour = colour;
        self.order.mark_changed();
        true
    }

    #[must_use]
    pub(crate) fn colour(&self, id: TabId) -> Option<TabColour> {
        self.records.iter().find(|record| record.id == id)?.colour
    }

    /// Mirrors `sync_labels`: copies colours in visible order into the header's retained
    /// vector and reports whether anything differs. `Option<TabColour>` is `Copy`, so an
    /// unchanged sync allocates nothing beyond the vector's existing capacity.
    pub(crate) fn sync_colours(&self, colours: &mut Vec<Option<TabColour>>) -> bool {
        let mut changed = colours.len() != self.order.ids().len();
        colours.truncate(self.order.ids().len());
        for (index, record) in self.ordered_records().enumerate() {
            match colours.get_mut(index) {
                Some(existing) if *existing == record.colour => {}
                Some(existing) => {
                    *existing = record.colour;
                    changed = true;
                }
                None => {
                    colours.push(record.colour);
                    changed = true;
                }
            }
        }
        changed
    }
}
