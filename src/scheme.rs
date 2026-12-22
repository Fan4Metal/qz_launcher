//! The colour themes: each a ground, text in three strengths and an accent
//! of its own that suits them, after MetalMPV's and MetalAmp's. One of the
//! dark and one of the light ones are chosen (`Prefs::dark_theme`,
//! `light_theme`); which of the two shows is the mode's (`theme::Mode`).
//!
//! Quake's are `assets/theme.json` as it stands; the others are that file
//! with their colours put in (`Scheme::config`), so what is drawn as a wash
//! of white or black over the ground needs nothing here.

use gpui_kit::component::theme::{ThemeConfig, ThemeSet};
use serde_json::{Map, Value};

const THEME_JSON: &str = include_str!("../assets/theme.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// Quake Live's red on warm dark greys, the launcher's first look.
    Quake,
    /// Cyan on black.
    Black,
    /// Deep blue greys.
    Midnight,
    /// Neutral greys with amber.
    Graphite,
    /// Softer, lighter cool greys with periwinkle.
    Dimmed,
    /// Dark greys with a touch of violet.
    Plum,
    /// Deep green greys with mint.
    Forest,
    /// Warm dark browns with caramel.
    Espresso,
    /// Blue greys with turquoise.
    Lagoon,
    /// Soft violet greys with lilac.
    Lavender,
    /// Muted olive greys with spring green.
    Sage,
    /// Warm rose greys with coral.
    Coral,
    /// Quake Live's red on warm light greys.
    QuakeLight,
    /// Cool light greys with Windows' blue.
    Frost,
    /// Warm paper with burnt sienna.
    Sepia,
    /// Pale green with teal.
    Mint,
    /// Lilac with violet.
    Wisteria,
    /// Soft peach with terracotta.
    Peach,
    /// Natural off-white with olive.
    Linen,
    /// Pale blue with azure.
    Sky,
}

/// A theme's colours, `0xRRGGBB`.
#[derive(Clone, Copy, Debug)]
pub struct Colors {
    pub ground: u32,
    /// Menus, dialogs, fields.
    pub popover: u32,
    /// Text in three strengths.
    pub ink: u32,
    pub ink2: u32,
    pub ink3: u32,
    pub idle: u32,
    pub window_border: u32,
    /// The RCON console's ground, dark in the light themes too.
    pub console: u32,
    pub accent: u32,
    /// The accent's second colour, for the Play button's gradient.
    pub accent2: u32,
}

const QUAKE: Colors = Colors {
    ground: 0x161514,
    popover: 0x252321,
    ink: 0xf2efeb,
    ink2: 0xb1aaa2,
    ink3: 0x77716b,
    idle: 0x7d7770,
    window_border: 0x34312e,
    console: 0x171513,
    accent: 0xf0463a,
    accent2: 0xff6b4a,
};

const BLACK: Colors = Colors {
    ground: 0x080808,
    popover: 0x1a1a1a,
    ink: 0xededed,
    ink2: 0xa8a8a8,
    ink3: 0x747474,
    idle: 0x7a7a7a,
    window_border: 0x2c2c2c,
    console: 0x000000,
    accent: 0x22b8de,
    accent2: 0x5cd6f2,
};

const MIDNIGHT: Colors = Colors {
    ground: 0x121823,
    popover: 0x202a38,
    ink: 0xe6ebf3,
    ink2: 0xa3aebf,
    ink3: 0x6f7c90,
    idle: 0x76829a,
    window_border: 0x2f3a4a,
    console: 0x0d1219,
    accent: 0x3b82f6,
    accent2: 0x60a5fa,
};

const GRAPHITE: Colors = Colors {
    ground: 0x1c1e22,
    popover: 0x2b2e34,
    ink: 0xeceef1,
    ink2: 0xa9aeb7,
    ink3: 0x787e88,
    idle: 0x7f858f,
    window_border: 0x3a3e46,
    console: 0x14161a,
    accent: 0xf5a623,
    accent2: 0xffc656,
};

const DIMMED: Colors = Colors {
    ground: 0x2a2f36,
    popover: 0x3a404a,
    ink: 0xeceff3,
    ink2: 0xb4bbc5,
    ink3: 0x8b939e,
    idle: 0x9199a4,
    window_border: 0x4a515d,
    console: 0x20242a,
    accent: 0x7aa2f7,
    accent2: 0xa3bffa,
};

const PLUM: Colors = Colors {
    ground: 0x1d1823,
    popover: 0x2c2535,
    ink: 0xefeaf4,
    ink2: 0xb2a8be,
    ink3: 0x7d7289,
    idle: 0x857a91,
    window_border: 0x3b3246,
    console: 0x16121b,
    accent: 0xa855f7,
    accent2: 0xc77dff,
};

const FOREST: Colors = Colors {
    ground: 0x131c18,
    popover: 0x22302a,
    ink: 0xe8f1ec,
    ink2: 0xa3b4aa,
    ink3: 0x6d8076,
    idle: 0x75877d,
    window_border: 0x2f3f37,
    console: 0x0e1512,
    accent: 0x34d399,
    accent2: 0x6ee7b7,
};

const ESPRESSO: Colors = Colors {
    ground: 0x1e1915,
    popover: 0x302821,
    ink: 0xf3ebe1,
    ink2: 0xb9aa9a,
    ink3: 0x837567,
    idle: 0x8a7c6e,
    window_border: 0x40362d,
    console: 0x161210,
    accent: 0xd99a5b,
    accent2: 0xedbb7c,
};

const LAGOON: Colors = Colors {
    ground: 0x233239,
    popover: 0x33444c,
    ink: 0xe6f1f5,
    ink2: 0xa9bec8,
    ink3: 0x8096a1,
    idle: 0x879da8,
    window_border: 0x435761,
    console: 0x1b262d,
    accent: 0x4db5c8,
    accent2: 0x7ccedc,
};

const LAVENDER: Colors = Colors {
    ground: 0x322e40,
    popover: 0x433f52,
    ink: 0xf0edf7,
    ink2: 0xbdb7ce,
    ink3: 0x958fa7,
    idle: 0x9b95ad,
    window_border: 0x56506a,
    console: 0x262334,
    accent: 0xba9bf6,
    accent2: 0xd2b6ff,
};

const SAGE: Colors = Colors {
    ground: 0x2c322a,
    popover: 0x3d4439,
    ink: 0xeff1e8,
    ink2: 0xb4bfae,
    ink3: 0x8e9785,
    idle: 0x949d8b,
    window_border: 0x4e5748,
    console: 0x20261e,
    accent: 0x92b36d,
    accent2: 0xb2cf8a,
};

const CORAL: Colors = Colors {
    ground: 0x3a2d2e,
    popover: 0x4b3d3f,
    ink: 0xf8ece9,
    ink2: 0xc9b5b1,
    ink3: 0xa18d89,
    idle: 0xa7938f,
    window_border: 0x604e50,
    console: 0x2c2123,
    accent: 0xf68b7c,
    accent2: 0xffb193,
};

const QUAKE_LIGHT: Colors = Colors {
    ground: 0xf2f1ef,
    popover: 0xfbfaf9,
    ink: 0x1d1b19,
    ink2: 0x5e5852,
    ink3: 0x928b84,
    idle: 0x948e88,
    window_border: 0xd0cbc5,
    console: 0x171513,
    accent: 0xc0201a,
    accent2: 0xe23b2e,
};

const FROST: Colors = Colors {
    ground: 0xedf0f4,
    popover: 0xfafbfd,
    ink: 0x1a1e24,
    ink2: 0x535c68,
    ink3: 0x838c98,
    idle: 0x8a929d,
    window_border: 0xc9d0da,
    console: 0x14181d,
    accent: 0x0067c0,
    accent2: 0x2b8be0,
};

const SEPIA: Colors = Colors {
    ground: 0xefe6d5,
    popover: 0xfaf4e8,
    ink: 0x33291c,
    ink2: 0x66573f,
    ink3: 0x8c7b62,
    idle: 0x908268,
    window_border: 0xd2c4a8,
    console: 0x1d1812,
    accent: 0xb4532a,
    accent2: 0xd0713f,
};

const MINT: Colors = Colors {
    ground: 0xe1f1ea,
    popover: 0xf5fcf9,
    ink: 0x18332c,
    ink2: 0x425f56,
    ink3: 0x718c82,
    idle: 0x7d968c,
    window_border: 0xb4d4c7,
    console: 0x142420,
    accent: 0x007969,
    accent2: 0x159580,
};

const WISTERIA: Colors = Colors {
    ground: 0xeee9f8,
    popover: 0xfaf8ff,
    ink: 0x30253e,
    ink2: 0x605571,
    ink3: 0x8b809e,
    idle: 0x968ba7,
    window_border: 0xcfc2df,
    console: 0x211c2c,
    accent: 0x7042ae,
    accent2: 0x905bc9,
};

const PEACH: Colors = Colors {
    ground: 0xf9e9e1,
    popover: 0xfff8f5,
    ink: 0x3c2724,
    ink2: 0x70534b,
    ink3: 0x9e827a,
    idle: 0xa28981,
    window_border: 0xe6c6b8,
    console: 0x2a1c1a,
    accent: 0xb04333,
    accent2: 0xcc6243,
};

const LINEN: Colors = Colors {
    ground: 0xeff0e1,
    popover: 0xfbfcf3,
    ink: 0x29311f,
    ink2: 0x5a6149,
    ink3: 0x868c74,
    idle: 0x8e957e,
    window_border: 0xcdd2b6,
    console: 0x1d2319,
    accent: 0x607423,
    accent2: 0x7b9031,
};

const SKY: Colors = Colors {
    ground: 0xe2effa,
    popover: 0xf6fbff,
    ink: 0x1c3045,
    ink2: 0x465e77,
    ink3: 0x768ba3,
    idle: 0x8095ab,
    window_border: 0xb9d2e7,
    console: 0x14212f,
    accent: 0x0869a4,
    accent2: 0x2187c1,
};

impl Scheme {
    /// The dark ones, as the settings show them.
    pub const DARK: [Scheme; 12] = [
        Scheme::Quake,
        Scheme::Black,
        Scheme::Midnight,
        Scheme::Graphite,
        Scheme::Dimmed,
        Scheme::Plum,
        Scheme::Forest,
        Scheme::Espresso,
        Scheme::Lagoon,
        Scheme::Lavender,
        Scheme::Sage,
        Scheme::Coral,
    ];
    pub const LIGHT: [Scheme; 8] = [
        Scheme::QuakeLight,
        Scheme::Frost,
        Scheme::Sepia,
        Scheme::Mint,
        Scheme::Wisteria,
        Scheme::Peach,
        Scheme::Linen,
        Scheme::Sky,
    ];

    /// Those of a mode, its default first.
    pub fn of_mode(dark: bool) -> &'static [Scheme] {
        if dark { &Self::DARK } else { &Self::LIGHT }
    }

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            Scheme::Quake | Scheme::QuakeLight => "quake",
            Scheme::Black => "black",
            Scheme::Midnight => "midnight",
            Scheme::Graphite => "graphite",
            Scheme::Dimmed => "dimmed",
            Scheme::Plum => "plum",
            Scheme::Forest => "forest",
            Scheme::Espresso => "espresso",
            Scheme::Lagoon => "lagoon",
            Scheme::Lavender => "lavender",
            Scheme::Sage => "sage",
            Scheme::Coral => "coral",
            Scheme::Frost => "frost",
            Scheme::Sepia => "sepia",
            Scheme::Mint => "mint",
            Scheme::Wisteria => "wisteria",
            Scheme::Peach => "peach",
            Scheme::Linen => "linen",
            Scheme::Sky => "sky",
        }
    }

    /// The scheme called `name` among the mode's; an unknown name gives
    /// Quake's.
    pub fn from_name(name: &str, dark: bool) -> Self {
        let all = Self::of_mode(dark);
        all.iter()
            .copied()
            .find(|s| s.name() == name)
            .unwrap_or(all[0])
    }

    pub fn label(self) -> &'static str {
        match self {
            Scheme::Quake | Scheme::QuakeLight => "Quake",
            Scheme::Black => tr!("Black", "Чёрная"),
            Scheme::Midnight => tr!("Midnight", "Полночь"),
            Scheme::Graphite => tr!("Graphite", "Графит"),
            Scheme::Dimmed => tr!("Dimmed", "Приглушённая"),
            Scheme::Plum => tr!("Plum", "Слива"),
            Scheme::Forest => tr!("Forest", "Лес"),
            Scheme::Espresso => tr!("Espresso", "Эспрессо"),
            Scheme::Lagoon => tr!("Lagoon", "Лагуна"),
            Scheme::Lavender => tr!("Lavender", "Лаванда"),
            Scheme::Sage => tr!("Sage", "Шалфей"),
            Scheme::Coral => tr!("Coral", "Коралл"),
            Scheme::Frost => tr!("Frost", "Иней"),
            Scheme::Sepia => tr!("Sepia", "Сепия"),
            Scheme::Mint => tr!("Mint", "Мята"),
            Scheme::Wisteria => tr!("Wisteria", "Глициния"),
            Scheme::Peach => tr!("Peach", "Персик"),
            Scheme::Linen => tr!("Linen", "Лён"),
            Scheme::Sky => tr!("Sky", "Небо"),
        }
    }

    pub fn is_dark(self) -> bool {
        Self::DARK.contains(&self)
    }

    pub fn colors(self) -> &'static Colors {
        match self {
            Scheme::Quake => &QUAKE,
            Scheme::Black => &BLACK,
            Scheme::Midnight => &MIDNIGHT,
            Scheme::Graphite => &GRAPHITE,
            Scheme::Dimmed => &DIMMED,
            Scheme::Plum => &PLUM,
            Scheme::Forest => &FOREST,
            Scheme::Espresso => &ESPRESSO,
            Scheme::Lagoon => &LAGOON,
            Scheme::Lavender => &LAVENDER,
            Scheme::Sage => &SAGE,
            Scheme::Coral => &CORAL,
            Scheme::QuakeLight => &QUAKE_LIGHT,
            Scheme::Frost => &FROST,
            Scheme::Sepia => &SEPIA,
            Scheme::Mint => &MINT,
            Scheme::Wisteria => &WISTERIA,
            Scheme::Peach => &PEACH,
            Scheme::Linen => &LINEN,
            Scheme::Sky => &SKY,
        }
    }

    /// What is written on the accent: white, or on a light accent (amber,
    /// mint) a near black of its hue.
    pub fn on_accent(self) -> u32 {
        let accent = self.colors().accent;
        if contrast(accent, WHITE) >= 3.0 {
            WHITE
        } else {
            mix(accent, BLACK_INK, 0.86)
        }
    }

    /// GPUI Kit's theme in these colours.
    pub fn config(self) -> ThemeConfig {
        let mut set: Value = serde_json::from_str(THEME_JSON).expect("assets/theme.json");
        let mode = if self.is_dark() { "dark" } else { "light" };
        for theme in set["themes"].as_array_mut().into_iter().flatten() {
            if theme["mode"] == mode && !matches!(self, Scheme::Quake | Scheme::QuakeLight) {
                self.recolor(theme);
            }
        }
        let set: ThemeSet = serde_json::from_value(set).expect("assets/theme.json");
        set.themes
            .into_iter()
            .find(|t| t.mode.is_dark() == self.is_dark())
            .expect("a theme of each mode")
    }

    /// Puts the colours into `theme`, Quake's of the same mode.
    fn recolor(self, theme: &mut Value) {
        let c = self.colors();
        let dark = self.is_dark();
        theme["name"] = format!("QZ Launcher {}", self.name()).into();

        let colors = theme["colors"].as_object_mut().expect("colors");
        let hover = mix(c.accent, WHITE, 0.14);
        let active = mix(c.accent, BLACK_INK, 0.14);
        put(
            colors,
            c.ground,
            &[
                "background",
                "title_bar.background",
                "title_bar.border",
                "status_bar.background",
                "sidebar.background",
            ],
        );
        put(
            colors,
            c.ink,
            &[
                "foreground",
                "caret",
                "secondary.foreground",
                "accent.foreground",
                "popover.foreground",
            ],
        );
        put(colors, c.ink2, &["muted.foreground"]);
        put(colors, c.popover, &["popover.background"]);
        put(colors, c.window_border, &["window.border"]);
        put(
            colors,
            c.accent,
            &[
                "ring",
                "primary.background",
                "list.active.border",
                "progress.bar.background",
                "link",
            ],
        );
        put(colors, self.on_accent(), &["primary.foreground"]);
        put(colors, hover, &["primary.hover.background", "link.hover"]);
        put(
            colors,
            active,
            &["primary.active.background", "link.active"],
        );
        let (selection, row) = if dark { (0x40, 0x1f) } else { (0x33, 0x14) };
        for (key, alpha) in [
            ("selection.background", selection),
            ("list.active.background", row),
        ] {
            colors.insert(key.into(), format!("#{:06x}{alpha:02x}", c.accent).into());
        }
        // The dark theme draws these as washes of white; the light one has
        // solid greys.
        if !dark {
            let shade = |t| mix(c.ground, c.ink, t);
            put(colors, shade(0.09), &["border", "status_bar.border"]);
            put(colors, shade(0.15), &["input.border"]);
            put(colors, shade(0.05), &["muted.background"]);
            put(colors, shade(0.2), &["switch.background"]);
            put(colors, c.popover, &["secondary.background"]);
            let pressed = |t| mix(c.popover, c.ink, t);
            put(colors, pressed(0.03), &["secondary.hover.background"]);
            put(colors, pressed(0.07), &["secondary.active.background"]);
        }

        let highlight = theme["highlight"].as_object_mut().expect("highlight");
        if !dark {
            // An opaque gutter also masks code scrolled under the line numbers.
            put(
                highlight,
                mix(c.ground, c.ink, 0.07),
                &["editor.gutter.background"],
            );
        }
        put(
            highlight,
            mix(c.ink3, c.ground, 0.3),
            &["editor.line_number"],
        );
        put(highlight, c.ink2, &["editor.active_line_number"]);
        for key in ["comment", "punctuation.delimiter"] {
            highlight["syntax"][key]["color"] = css(mix(c.ink3, c.ink2, 0.2)).into();
        }
    }
}

const WHITE: u32 = 0xffffff;
const BLACK_INK: u32 = 0x000000;

fn css(c: u32) -> String {
    format!("#{c:06x}")
}

/// Sets `keys`, which the file must already have: a key misspelt here would
/// change nothing in silence.
fn put(map: &mut Map<String, Value>, color: u32, keys: &[&str]) {
    for key in keys {
        debug_assert!(map.contains_key(*key), "no {key} in assets/theme.json");
        map.insert((*key).into(), css(color).into());
    }
}

/// `a` moved towards `b` by `t`.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xff) as f32, ((b >> shift) & 0xff) as f32);
        ((x + (y - x) * t).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// The contrast ratio of two colours (WCAG).
fn contrast(a: u32, b: u32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The relative luminance (sRGB, 0 to 1).
fn luminance(c: u32) -> f32 {
    let channel = |shift: u32| {
        let v = ((c >> shift) & 0xff) as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

// Not `use super::*`: see CLAUDE.md on gpui_kit's `test` attribute.
#[cfg(test)]
mod tests {
    use super::{Scheme, contrast, css, mix};

    fn all() -> impl Iterator<Item = Scheme> {
        Scheme::DARK.into_iter().chain(Scheme::LIGHT)
    }

    #[test]
    fn names_are_read_back() {
        for s in all() {
            assert_eq!(Scheme::from_name(s.name(), s.is_dark()), s);
        }
        assert_eq!(Scheme::from_name("sepia", true), Scheme::Quake);
        assert_eq!(Scheme::from_name("", false), Scheme::QuakeLight);
    }

    /// Quake's colours stand in `theme.json` and here: they must agree, and
    /// the others must have reached the theme.
    #[test]
    fn configs_carry_the_colors() {
        for s in all() {
            let (c, config) = (s.colors(), s.config());
            assert_eq!(config.mode.is_dark(), s.is_dark(), "{s:?}");
            let json = serde_json::to_value(&config.colors).unwrap();
            for (key, color) in [
                ("background", c.ground),
                ("popover.background", c.popover),
                ("foreground", c.ink),
                ("window.border", c.window_border),
                ("primary.background", c.accent),
                ("primary.foreground", s.on_accent()),
            ] {
                assert_eq!(json[key], css(color), "{s:?}: {key}");
            }
        }
    }

    #[test]
    fn light_editors_separate_the_line_numbers_from_the_code() {
        for s in Scheme::LIGHT {
            let c = s.colors();
            let gutter = mix(c.ground, c.ink, 0.07);
            let style = s.config().highlight.unwrap();
            assert_eq!(
                style.editor_gutter_background,
                Some(gpui_kit::rgb(gutter).into()),
                "{s:?}"
            );
            assert!(contrast(gutter, c.ground) >= 1.1, "{s:?}");
            assert!(contrast(gutter, c.ink2) >= 4.5, "{s:?}");
        }
    }

    #[test]
    fn softer_dark_themes_match_dimmed_contrast() {
        let reference = Scheme::Dimmed.colors();
        for s in [
            Scheme::Lagoon,
            Scheme::Lavender,
            Scheme::Sage,
            Scheme::Coral,
        ] {
            let c = s.colors();
            assert!(s.is_dark());
            assert!(contrast(c.ground, reference.ground) < 1.05, "{s:?}");
            for (color, base) in [
                (c.ink, reference.ink),
                (c.ink2, reference.ink2),
                (c.ink3, reference.ink3),
                (c.accent, reference.accent),
            ] {
                let relative = contrast(color, c.ground) / contrast(base, reference.ground);
                assert!((0.9..=1.1).contains(&relative), "{s:?}: {relative}");
            }
        }
    }

    #[test]
    fn everything_can_be_read() {
        for s in all() {
            let c = s.colors();
            let check = |what: &str, a: u32, b: u32, least: f32| {
                let ratio = contrast(a, b);
                assert!(ratio >= least, "{s:?}: {what} {ratio:.2} < {least}");
            };
            check("text", c.ink, c.ground, 10.);
            check("text on a menu", c.ink, c.popover, 8.);
            check("second text", c.ink2, c.ground, 5.5);
            check("third text", c.ink3, c.ground, 2.9);
            check("accent", c.accent, c.ground, 3.5);
            check("text on the accent", s.on_accent(), c.accent, 3.);
            check("text on the gradient", s.on_accent(), c.accent2, 2.5);
            check("console", 0xf2efeb, c.console, 12.);
        }
    }
}
