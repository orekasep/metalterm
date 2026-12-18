//! Tab colour in the header: precomputed per-preset tints and the context submenu.
//!
//! Painting must stay allocation-free (see `Palette`'s cached inks), so every tinted step
//! is converted to a compositor wash once per theme or opacity edge, exactly where the
//! neutral steps are. Seven presets × four steps plus a drag ghost each is 35 retained
//! `NSColor`s per header, built only on those edges; a draw then only picks a reference.
//! Building the washes lazily per paint was the alternative, and it would put
//! `colorWithSRGBRed:` calls on the hover/selection animation path the header otherwise
//! keeps allocation-free.

use super::*;
use mt_core::TabColour;

const PRESETS: usize = TabColour::ALL.len();
/// Menu swatch diameter in points; drawn at 2× so it stays crisp on Retina menus.
const SWATCH_POINTS: f64 = 12.0;
const SWATCH_SCALE: usize = 2;

pub(super) struct TabTints {
    steps: [[Retained<NSColor>; 4]; PRESETS],
    ghosts: [Retained<NSColor>; PRESETS],
}

#[inline]
fn slot(colour: TabColour) -> usize {
    usize::from(colour.to_byte() - 1)
}

fn preset_at(slot: usize) -> TabColour {
    u8::try_from(slot + 1)
        .ok()
        .and_then(TabColour::from_byte)
        .expect("wire bytes 1..=PRESETS are exactly the presets")
}

impl TabTints {
    pub(super) fn new(theme: &Theme, surface: HeaderSurface) -> Self {
        let bg_up = swatch_colour(theme.bg_up());
        // Indexed by wire byte rather than by `ALL`'s menu order, so lookup is one
        // subtraction and a future reorder of the menu cannot swap every tab's colour.
        let steps: [[Retained<NSColor>; 4]; PRESETS] = std::array::from_fn(|index| {
            let colour = preset_at(index);
            let tinted = theme.tab_tinted(colour);
            std::array::from_fn(|tier| surface.wash_over(&bg_up, &swatch_colour(tinted[tier])))
        });
        let ghosts = std::array::from_fn(|index| ghost_fill(&steps[index][2]));
        Self { steps, ghosts }
    }

    /// (resting, hover, selected, selected + hover) for one preset.
    #[inline]
    pub(super) fn steps(&self, colour: TabColour) -> &[Retained<NSColor>; 4] {
        &self.steps[slot(colour)]
    }

    #[inline]
    pub(super) fn ghost(&self, colour: TabColour) -> &Retained<NSColor> {
        &self.ghosts[slot(colour)]
    }
}

/// Accessibility help carries the colour after the position/activity text. VoiceOver users
/// otherwise have no way to learn which tab is "the red one" a sighted colleague means.
pub(super) fn help_with_colour(help: String, colour: Option<TabColour>) -> String {
    match colour {
        Some(colour) => format!("{help} — {} tab", colour.name()),
        None => help,
    }
}

/// The opaque selected step for the standalone drag card, which has no window substrate
/// under it and so cannot use the compositor washes.
pub(super) fn drag_card_fill(theme: &Theme, colour: Option<TabColour>) -> Retained<NSColor> {
    let packed = colour.map_or_else(
        || theme.tab_selected(),
        |colour| theme.tab_tinted(colour)[2],
    );
    Palette::wash(&swatch_colour(packed), 0.98)
}

/// `Some(None)` is the explicit "None" item; a missing or foreign value is `None` so a
/// malformed item is a no-op rather than clearing the tab's colour.
fn menu_item_colour(item: &NSMenuItem) -> Option<Option<TabColour>> {
    let number = item.representedObject()?.downcast::<NSNumber>().ok()?;
    match number.as_u8() {
        0 => Some(None),
        byte => TabColour::from_byte(byte).map(Some),
    }
}

/// A filled, antialiased circle in the preset's full-strength hue. Built only while a
/// context menu is being assembled and released with it.
fn swatch_image(packed: u32) -> Option<Retained<NSImage>> {
    let side = SWATCH_POINTS as usize * SWATCH_SCALE;
    let [r, g, b, _] = packed.to_be_bytes();
    let radius = side as f64 / 2.0;
    let mut pixels = vec![0_u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            let dx = x as f64 + 0.5 - radius;
            let dy = y as f64 + 0.5 - radius;
            // One-pixel linear edge ramp: enough antialiasing at 2× without supersampling.
            let coverage = (radius - dx.hypot(dy)).clamp(0.0, 1.0);
            let at = (y * side + x) * 4;
            pixels[at..at + 4].copy_from_slice(&[r, g, b, (coverage * 255.0).round() as u8]);
        }
    }
    crate::settings_ui::palette::bitmap(
        &pixels,
        side,
        side,
        objc2_foundation::NSSize::new(SWATCH_POINTS, SWATCH_POINTS),
    )
}

impl TabHeaderView {
    /// Builds `Tab Color ▸`: one item per preset plus None, the current choice checked.
    /// Every item carries the clicked stable `TabId` (tag) and the colour's wire byte
    /// (represented object), so a tab that closes while the menu is open turns the choice
    /// into a harmless no-op, matching the other context items.
    pub(super) fn add_tab_colour_submenu(&self, menu: &NSMenu, mtm: MainThreadMarker, id: TabId) {
        let Ok(tag) = isize::try_from(id.raw()) else {
            return;
        };
        let current = self
            .window()
            .and_then(|window| crate::window_background::tab_colour(&window, id));
        let theme = self.ivars().theme.get();
        let submenu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(TAB_COLOR));
        let item = |title: &str, byte: u8, checked: bool| {
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(title),
                    Some(sel!(setContextTabColour:)),
                    &NSString::from_str(""),
                )
            };
            item.setTag(tag);
            unsafe {
                item.setRepresentedObject(Some(&NSNumber::new_u8(byte)));
                item.setTarget(Some(self.as_ref()));
            }
            if checked {
                item.setState(NSControlStateValueOn);
            }
            item
        };
        for colour in TabColour::ALL {
            let entry = item(colour.name(), colour.to_byte(), current == Some(colour));
            if let Some(image) = swatch_image(theme.tab_hue(colour)) {
                entry.setImage(Some(&image));
            }
            submenu.addItem(&entry);
        }
        submenu.addItem(&NSMenuItem::separatorItem(mtm));
        submenu.addItem(&item("None", 0, current.is_none()));
        let holder = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(TAB_COLOR),
                None,
                &NSString::from_str(""),
            )
        };
        holder.setSubmenu(Some(&submenu));
        menu.addItem(&holder);
    }

    pub(super) fn apply_context_tab_colour(&self, sender: &NSMenuItem) {
        let (Some(id), Some(colour), Some(window)) = (
            menu_item_tab_id(sender),
            menu_item_colour(sender),
            self.window(),
        ) else {
            return;
        };
        let _ = crate::window_background::set_tab_colour(&window, id, colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_slots_cover_every_preset_once() {
        for colour in TabColour::ALL {
            assert_eq!(preset_at(slot(colour)), colour);
        }
    }

    #[test]
    fn colour_help_is_appended_only_when_set() {
        assert_eq!(help_with_colour("Tab 1 of 2".into(), None), "Tab 1 of 2");
        assert_eq!(
            help_with_colour("Tab 1 of 2".into(), Some(TabColour::Blue)),
            "Tab 1 of 2 — Blue tab"
        );
    }

    #[test]
    fn swatch_is_opaque_at_centre_and_clear_in_corners() {
        // Pure-pixel check of the generator; `bitmap` needs AppKit, the ramp does not.
        let side = SWATCH_POINTS as usize * SWATCH_SCALE;
        let radius = side as f64 / 2.0;
        let coverage = |x: usize, y: usize| {
            let (dx, dy) = (x as f64 + 0.5 - radius, y as f64 + 0.5 - radius);
            (radius - dx.hypot(dy)).clamp(0.0, 1.0)
        };
        assert_eq!(coverage(side / 2, side / 2), 1.0);
        assert_eq!(coverage(0, 0), 0.0);
        assert_eq!(coverage(side - 1, side - 1), 0.0);
    }
}
