//! User-assigned tab colours: a closed set of presets, each resolved through the theme.
//!
//! A preset stores *which* colour the user chose, never an RGB value. The hue comes from
//! the active palette's own ANSI table, so "red" on Solarized is Solarized's red and a
//! theme switch recolours every tab without touching saved state. A stored RGB value would
//! instead pin a dark-theme tint onto a light theme after a switch, and would need a
//! migration whenever the ANSI derivation changes. The preset is also one byte in the
//! restoration archive, where an unknown value can degrade to "no colour" exactly.
//!
//! There is deliberately no grey preset: on these palettes the neutral tab steps already
//! *are* grey, so a grey tab would be indistinguishable from an uncoloured one.

use super::{Theme, from_oklab, mix_oklab, oklab};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabColour {
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Blue,
    Purple,
}

/// Target OKLab chroma of each tinted step (resting, hover, selected, selected + hover),
/// and the lightness each step moves from the neutral step it replaces.
///
/// Every tinted step starts from the neutral step's OKLab `L` and moves its `a`/`b` axes
/// along the preset hue's direction by this chroma offset. Two earlier shapes failed:
///
/// - Mixing whole colours (`mix_oklab`) pulled a dark ANSI red's lightness into the selected
///   tab and cut the title contrast on Anodised Obsidian from 4.4 to 3.1.
/// - Mixing a fixed *share* of the hue's chroma left the resting step almost grey wherever a
///   palette's ANSI hue is muted (Anodised Obsidian's green moved only 0.013).
///
/// The first target-chroma version (0.035–0.066 at the neutral lightness) still read as
/// black on dark palettes: at `L` ≈ 0.25 that little chroma is a faint cast, not a colour.
/// So dark steps now also rise in `L` (colour needs light to show), and chroma roughly
/// doubles. The lift is the part that costs title contrast, so `tab_tinted` backs it off
/// per step against `CONTRAST_KEPT`. Light steps darken slightly instead: paper tabs sit
/// near `L` 0.88 where sRGB has little room for blue or purple chroma.
const DARK: [f64; 4] = [0.080, 0.090, 0.110, 0.120];
const LIGHT: [f64; 4] = [0.060, 0.070, 0.090, 0.100];
const DARK_LIFT: [f64; 4] = [0.050, 0.060, 0.075, 0.085];
const LIGHT_LIFT: [f64; 4] = [-0.010, -0.012, -0.015, -0.018];

/// Share of the title's plain-tab contrast every tinted step must keep. The test below
/// holds 0.8; the extra margin absorbs sRGB rounding between this check and the wash.
const CONTRAST_KEPT: f64 = 0.82;
/// Lift shares tried strongest first; the last is the neutral lightness.
const LIFT_SHARES: [f64; 5] = [1.0, 0.75, 0.5, 0.25, 0.0];

impl TabColour {
    /// Menu order: the conventional colour-wheel sequence users know from Finder tags.
    pub const ALL: [Self; 7] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Cyan,
        Self::Blue,
        Self::Purple,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Cyan => "Cyan",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
        }
    }

    /// Stable wire value. `0` is reserved for "no colour" so an `Option<TabColour>` fits
    /// one byte; values are explicit rather than `as u8` so reordering `ALL` for the menu
    /// can never reinterpret a saved archive.
    #[must_use]
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Red => 1,
            Self::Orange => 2,
            Self::Yellow => 3,
            Self::Green => 4,
            Self::Cyan => 5,
            Self::Blue => 6,
            Self::Purple => 7,
        }
    }

    #[must_use]
    pub const fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            1 => Self::Red,
            2 => Self::Orange,
            3 => Self::Yellow,
            4 => Self::Green,
            5 => Self::Cyan,
            6 => Self::Blue,
            7 => Self::Purple,
            _ => return None,
        })
    }
}

impl Theme {
    /// The preset's full-strength hue on this palette, used for menu swatches. Orange is
    /// the one preset the ANSI table has no slot for; the OKLab midpoint of the palette's
    /// red and yellow keeps it in the same family as its neighbours.
    #[must_use]
    pub fn tab_hue(&self, colour: TabColour) -> u32 {
        let ansi = self.ansi();
        match colour {
            TabColour::Red => ansi[1],
            TabColour::Orange => mix_oklab(ansi[1], ansi[3], 0.5),
            TabColour::Yellow => ansi[3],
            TabColour::Green => ansi[2],
            TabColour::Cyan => ansi[6],
            TabColour::Blue => ansi[4],
            TabColour::Purple => ansi[5],
        }
    }

    /// Opaque tinted tab steps in the same order as the neutral ones: resting, hover,
    /// selected, selected + hover. The header converts them to compositor washes exactly as
    /// it does the neutral steps.
    #[must_use]
    pub fn tab_tinted(&self, colour: TabColour) -> [u32; 4] {
        let hue = oklab(self.tab_hue(colour));
        let (chroma, lift) = if self.is_dark() {
            (DARK, DARK_LIFT)
        } else {
            (LIGHT, LIGHT_LIFT)
        };
        let neutral = [
            self.tab_rest(),
            self.tab_hover(),
            self.tab_selected(),
            self.tab_selected_hover(),
        ];
        // A preset hue with no chroma (a monochrome custom palette) has no direction to
        // tint along; the neutral steps are then the honest answer.
        let length = hue[1].hypot(hue[2]);
        if length <= f64::EPSILON {
            return neutral;
        }
        let direction = [hue[1] / length, hue[2] / length];
        std::array::from_fn(|tier| {
            // Offset from the neutral step's own `a`/`b` rather than replacing them. Warm
            // paper palettes (Bone China) already carry a yellow cast; replacing it moved a
            // yellow tab by only 0.018, while an offset always moves it by the full target.
            let [l, a, b] = oklab(neutral[tier]);
            let floor =
                Self::contrast(title_ink(self.fg, neutral[tier]), neutral[tier]) * CONTRAST_KEPT;
            let tint = |share: f64| {
                let l = l + lift[tier] * share;
                let chroma = in_gamut_chroma([l, a, b], direction, chroma[tier]);
                from_oklab([l, a + direction[0] * chroma, b + direction[1] * chroma])
            };
            // The lift is what costs title contrast, and how much depends on the palette's
            // `fg` and on the hue (a green fill gains more luminance per unit of OKLab `L`
            // than a blue one). One fixed lift either dulled Metalterm's tabs or pushed
            // Dune's cyan below the floor, so each step backs off only as far as it must.
            // Share 0 is the neutral lightness, which the chroma-only tint always cleared.
            LIFT_SHARES
                .iter()
                .map(|share| tint(*share))
                .find(|fill| Self::contrast(title_ink(self.fg, *fill), *fill) >= floor)
                .unwrap_or_else(|| tint(0.0))
        })
    }
}

/// The header draws titles as `fg` at 55 % alpha over the fill; this is that ink, opaque.
fn title_ink(fg: u32, fill: u32) -> u32 {
    let channel = |packed: u32, shift: u32| f64::from((packed >> shift) & 0xff);
    let mix = |shift: u32| {
        (channel(fg, shift) * 0.55 + channel(fill, shift) * 0.45).round() as u32 & 0xff
    };
    (mix(24) << 24) | (mix(16) << 16) | (mix(8) << 8) | 0xff
}

/// The largest offset up to `want` whose colour sRGB can show without clipping.
///
/// `from_oklab` clamps each channel, and a clamped channel bends the hue and lightness:
/// at a dark tab's lightness a full-strength yellow or blue offset clipped into a muddy
/// olive or a dimmer navy, so the stronger targets above would buy hue error rather than
/// colour. Shrinking chroma along the same direction keeps both the hue and the locked
/// lightness exact. Detected by round trip, which needs no second copy of the matrices:
/// an in-gamut colour comes back within sRGB quantisation, a clipped one does not.
fn in_gamut_chroma(base: [f64; 3], direction: [f64; 2], want: f64) -> f64 {
    let fits = |chroma: f64| {
        let lab = [
            base[0],
            base[1] + direction[0] * chroma,
            base[2] + direction[1] * chroma,
        ];
        let back = oklab(from_oklab(lab));
        (back[0] - lab[0]).abs() < 0.006
            && (back[1] - lab[1]).abs() < 0.006
            && (back[2] - lab[2]).abs() < 0.006
    };
    if fits(want) {
        return want;
    }
    let (mut low, mut high) = (0.0, want);
    for _ in 0..12 {
        let mid = (low + high) / 2.0;
        if fits(mid) { low = mid } else { high = mid }
    }
    low
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_values_round_trip_and_zero_means_none() {
        for colour in TabColour::ALL {
            assert_eq!(TabColour::from_byte(colour.to_byte()), Some(colour));
            assert_ne!(colour.to_byte(), 0);
        }
        assert_eq!(TabColour::from_byte(0), None);
        assert_eq!(TabColour::from_byte(8), None);
        assert_eq!(TabColour::from_byte(u8::MAX), None);
    }

    #[test]
    fn every_tint_is_visible_and_keeps_title_contrast() {
        for theme in crate::theme::THEMES {
            let neutral = [
                theme.tab_rest(),
                theme.tab_hover(),
                theme.tab_selected(),
                theme.tab_selected_hover(),
            ];
            for colour in TabColour::ALL {
                let tinted = theme.tab_tinted(colour);
                for (tier, (tint, plain)) in tinted.iter().zip(neutral).enumerate() {
                    // Visible means a real chroma shift, not merely a different u32: one
                    // rounding step of sRGB would pass `!=` while looking identical.
                    let ([_, ta, tb], [_, pa, pb]) = (oklab(*tint), oklab(plain));
                    let shift = (ta - pa).hypot(tb - pb);
                    // Floors sit just under the weakest gamut-limited presets (cyan on Abyss
                    // and Metalterm); they stop the tint from quietly fading back
                    // into the near-grey that made coloured tabs vanish on dark themes.
                    let floor = if tier >= 2 { 0.04 } else { 0.028 };
                    assert!(
                        shift >= floor,
                        "{} {:?} tier {tier}: chroma shift {shift:.4}",
                        theme.key,
                        colour,
                    );
                    let plain_contrast = Theme::contrast(title_ink(theme.fg, plain), plain);
                    let tint_contrast = Theme::contrast(title_ink(theme.fg, *tint), *tint);
                    // Colour may cost some legibility, never most of it: hold every tier
                    // to 80 % of what the plain tab already gives the same title.
                    assert!(
                        tint_contrast >= plain_contrast * 0.8,
                        "{} {:?} tier {tier}: {tint_contrast:.2} vs plain {plain_contrast:.2}",
                        theme.key,
                        colour,
                    );
                }
            }
        }
    }

    #[test]
    fn presets_stay_distinct_on_every_palette() {
        for theme in crate::theme::THEMES {
            let selected: Vec<u32> = TabColour::ALL
                .iter()
                .map(|colour| theme.tab_tinted(*colour)[2])
                .collect();
            for (index, a) in selected.iter().enumerate() {
                for b in &selected[index + 1..] {
                    assert_ne!(a, b, "{}: two presets collapsed", theme.key);
                }
            }
        }
    }
}
