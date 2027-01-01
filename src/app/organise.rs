//! Tags, units and axes: commands of the panels and dialogs about them.

use super::App;
use crate::units::Units;
use std::collections::HashMap;

impl App {
    /// For this document, and for new ones.
    pub fn set_units(&mut self, u: Units) {
        if u != self.unit {
            self.unit = u;
            self.settings.unit = u;
            self.dirty = true;
        }
    }
    /// Scales everything that is being edited.
    pub fn resize_all(&mut self, k: f64) {
        self.cancel();
        let before = self.doc.clone();
        if !self.doc.rescale(k) {
            self.note = self.t("Bu kadar büyütülemez ya da küçültülemez", "Cannot be scaled by that much").into();
            return;
        }
        self.sel.clear();
        self.commit(before);
        if self.doc.depth() == 0 {
            self.fit();
        }
    }
    /// The colours to show things in instead of their own.
    pub fn tag_colors(&self) -> Option<HashMap<u32, [u8; 3]>> {
        self.color_by_tag.then(|| self.doc.tags.list.iter().map(|t| (t.id, t.color)).collect())
    }
}
