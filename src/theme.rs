//! The look: a colour theme (`scheme.rs`) for the light and one for the dark
//! mode, Quake Live's red on warm greys by default. GPUI Kit's own colours
//! come from `Scheme::config`; what its theme has no field for (card layers,
//! strokes, the status and mode colours, Quake's colour codes) is here,
//! picked by the theme shown and its mode.

use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{App, Global, Hsla, Pixels, Rgba, Window, WindowAppearance, hsla, px, rgb, rgba};

use crate::rcon::Link;
use crate::rcon::commands::Kind;
use crate::rcon::text::Tone;
use crate::scheme::{Scheme, mix};
use crate::servers::Mode;

/// Light, dark or as Windows has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePref {
    /// The next one of the title bar's button: as in Windows → light → dark.
    pub fn next(self) -> Self {
        match self {
            ThemePref::System => ThemePref::Light,
            ThemePref::Light => ThemePref::Dark,
            ThemePref::Dark => ThemePref::System,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ThemePref::System => "system",
            ThemePref::Light => "light",
            ThemePref::Dark => "dark",
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name {
            "light" => ThemePref::Light,
            "dark" => ThemePref::Dark,
            _ => ThemePref::System,
        }
    }
}

/// What is chosen: the mode, and the colour theme of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub pref: ThemePref,
    pub light: Scheme,
    pub dark: Scheme,
}

/// The colour theme on the screen.
struct Shown(Scheme);

impl Global for Shown {}

/// The sizes the interface was drawn for; `sc` scales them to the font.
const BASE_FONT: f32 = 14.0;
/// The interface font size in points, chosen in the settings.
pub const FONT_SIZES: std::ops::RangeInclusive<u32> = 13..=18;
pub const DEFAULT_FONT: u32 = 15;
pub const CONSOLE_FONT_SIZES: std::ops::RangeInclusive<u32> = 12..=20;
pub const DEFAULT_CONSOLE_SIZE: u32 = 14;
static FONT: AtomicU32 = AtomicU32::new(DEFAULT_FONT);

pub fn font_size() -> u32 {
    FONT.load(Relaxed)
}

/// Sets the font size; `apply` puts it into the theme.
pub fn set_font_size(size: u32) {
    let size = size.clamp(*FONT_SIZES.start(), *FONT_SIZES.end());
    FONT.store(size, Relaxed);
}

/// A length of the layout (a column, a row), drawn for the 14-point font,
/// scaled to the font chosen.
pub fn sc(v: f32) -> Pixels {
    px(v * font_size() as f32 / BASE_FONT)
}

/// Applies `look`; the system's choice is read from the window.
pub fn apply(look: Look, window: &mut Window, cx: &mut App) {
    let dark = match look.pref {
        ThemePref::Light => false,
        ThemePref::Dark => true,
        ThemePref::System => matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    cx.set_global(Shown(if dark { look.dark } else { look.light }));
    let (light_theme, dark_theme) = (Rc::new(look.light.config()), Rc::new(look.dark.config()));
    Theme::update(cx, |theme| {
        theme.light_theme = light_theme;
        theme.dark_theme = dark_theme;
    });
    // Always: it also loads the themes for a mode that is already set.
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, Some(window), cx);
    // The theme's own size comes back with every change: the chosen one
    // goes over it (Root makes it the window's rem).
    let theme = Theme::global_mut(cx);
    theme.font_size = px(font_size() as f32);
    theme.mono_font_size = px(font_size() as f32 - 1.0);
    window.refresh();
}

fn hex(c: u32) -> Hsla {
    rgb(c).into()
}

fn hexa(c: u32) -> Hsla {
    let c: Rgba = rgba(c);
    c.into()
}

/// The colours GPUI Kit's theme lacks.
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// Text in three strengths.
    pub ink: Hsla,
    pub ink2: Hsla,
    pub ink3: Hsla,
    /// A card on the window's background, and a stronger one.
    pub layer: Hsla,
    pub layer_strong: Hsla,
    pub stroke: Hsla,
    pub hover: Hsla,
    pub accent: Hsla,
    /// The accent's second colour, for the Play button's gradient.
    pub accent2: Hsla,
    /// Text and icons on the accent.
    pub on_accent: Hsla,
    /// A neutral mark, neither good nor bad (a stable release).
    pub info: Hsla,
    pub good: Hsla,
    pub warn: Hsla,
    pub bad: Hsla,
    pub idle: Hsla,
    pub mono_bg: Hsla,
}

impl Palette {
    /// Of the theme on the screen.
    pub fn get(cx: &App) -> Self {
        Self::of(cx.global::<Shown>().0)
    }

    pub fn of(scheme: Scheme) -> Self {
        let c = scheme.colors();
        // The washes and the status colours are the mode's, the rest the
        // theme's.
        let dark = scheme.is_dark();
        let pick = |light, dark_one| if dark { dark_one } else { light };
        Palette {
            dark,
            ink: hex(c.ink),
            ink2: hex(c.ink2),
            ink3: hex(c.ink3),
            layer: hexa(pick(0xffffffa6, 0xffffff08)),
            layer_strong: hexa(pick(0xffffffe0, 0xffffff10)),
            stroke: hexa(pick(0x00000014, 0xffffff12)),
            hover: hexa(pick(0x0000000b, 0xffffff0b)),
            accent: hex(c.accent),
            accent2: hex(c.accent2),
            on_accent: hex(scheme.on_accent()),
            info: hex(pick(0x2560b8, 0x7aaaf7)),
            good: hex(pick(0x0f7b3a, 0x4fd18b)),
            warn: hex(pick(0xb26b00, 0xf4b446)),
            bad: hex(pick(0xc42b1c, 0xff6a5c)),
            idle: hex(c.idle),
            mono_bg: hexa(pick(0x0000000a, 0x00000040)),
        }
    }

    /// The consoles' colours: dark in every theme, as a terminal is; Quake's
    /// over a light one.
    pub fn console(cx: &App) -> Self {
        let shown = cx.global::<Shown>().0;
        Self::of(if shown.is_dark() {
            shown
        } else {
            Scheme::Quake
        })
    }

    /// The colour of an RCON connection.
    pub fn link(&self, link: &Link) -> Hsla {
        match link {
            Link::Offline => self.idle,
            Link::Connecting { .. } | Link::Lost => self.warn,
            Link::Connected => self.good,
            Link::Failed(_) => self.bad,
        }
    }

    /// A faint wash of `color` behind a pill.
    pub fn tint(&self, color: Hsla) -> Hsla {
        color.opacity(if self.dark { 0.16 } else { 0.12 })
    }

    /// The colour of a ping: green when near, amber, red when far.
    pub fn ping(&self, ping: Option<u32>) -> Hsla {
        match ping {
            None => self.idle,
            Some(0..=60) => self.good,
            Some(61..=120) => self.warn,
            Some(_) => self.bad,
        }
    }

    /// A colour per game mode, for its pill.
    pub fn mode(&self, mode: Mode) -> Hsla {
        let (light, dark) = match mode {
            Mode::ClanArena => (0xc2410c, 0xff8a50),
            Mode::Duel => (0x6a52ec, 0xa594ff),
            Mode::FreeForAll => (0x0a8bbd, 0x46cff4),
            Mode::TeamDeathmatch => (0x1f8f4e, 0x56d68f),
            Mode::CaptureTheFlag => (0xc42b6a, 0xff6fa8),
            Mode::FreezeTag => (0x1a7fd1, 0x6cb8ff),
            Mode::Race => (0xa16207, 0xf5c04a),
            Mode::InstaGib => (0x9333ea, 0xd08cff),
            _ => (0x6b6560, 0xa8a29b),
        };
        hex(if self.dark { dark } else { light })
    }
}

/// Quake's `^0`…`^7` and Quake Live's `^8`, `^9`, `^a`…`^z` (either case),
/// readable on the theme's background (`^0`, black, is lifted in the dark
/// theme; `^7`, `^y` and `^z`, white, are the text colour).
pub fn quake_color(code: char, palette: &Palette) -> Hsla {
    // A hue of the game's, in degrees, at a lightness that can be read.
    let hue = |degrees: f32| {
        let lightness = if palette.dark { 0.68 } else { 0.38 };
        hsla(degrees / 360., 0.75, lightness, 1.)
    };
    let n = match code.to_ascii_lowercase() {
        '8' => return hue(30.),
        '9' => return hue(240.),
        // The game's colour wheel: 24 steps from red.
        c @ 'a'..='x' => return hue((c as u32 - 'a' as u32) as f32 * 15.),
        c => c.to_digit(10).unwrap_or(7),
    };
    let c = match n {
        0 => {
            if palette.dark {
                0x8a8580
            } else {
                0x2a2826
            }
        }
        1 => {
            if palette.dark {
                0xff5c5c
            } else {
                0xd12a2a
            }
        }
        2 => {
            if palette.dark {
                0x5fd97a
            } else {
                0x1f8f3a
            }
        }
        3 => {
            if palette.dark {
                0xf5d35b
            } else {
                0xa07800
            }
        }
        4 => {
            if palette.dark {
                0x6a93f5
            } else {
                0x2a55c8
            }
        }
        5 => {
            if palette.dark {
                0x52d3e6
            } else {
                0x0a8aa0
            }
        }
        6 => {
            if palette.dark {
                0xd980e8
            } else {
                0xa23ab5
            }
        }
        _ => return palette.ink,
    };
    hex(c)
}

/// The console card's background and its selection.
pub fn console_bg(cx: &App) -> Hsla {
    hex(cx.global::<Shown>().0.colors().console)
}

/// A neutral grey: the text over it keeps Quake's colours, the red among them.
pub fn console_selection(cx: &App) -> Hsla {
    hex(mix(cx.global::<Shown>().0.colors().console, 0xffffff, 0.17))
}

/// The colour of a console's text, on `console_bg`; `palette` is
/// `Palette::console`.
pub fn tone_color(tone: Tone, palette: &Palette) -> Hsla {
    match tone {
        Tone::Plain => palette.ink,
        Tone::Quake(code) => quake_color(code, palette),
        Tone::Command => palette.info,
        Tone::Muted => palette.ink3,
        Tone::Good => palette.good,
        Tone::Warn => palette.warn,
        Tone::Bad => palette.bad,
    }
}

/// The colour of a suggestion's sign in the command line's list.
pub fn kind_color(kind: Kind, palette: &Palette) -> Hsla {
    match kind {
        Kind::Command => palette.info,
        Kind::Cvar => palette.warn,
        Kind::Value => palette.accent,
        Kind::Player => palette.good,
    }
}

/// The favourite mark: the Qz of the app's icon (a round ring and a z whose
/// foot runs out of it as the tail), bold for a favourite and thin for the
/// others.
pub fn q_mark(bold: bool) -> gpui_kit::component::Icon {
    // The icon's Qz scaled into 24 px. The mask cuts the gap between ring
    // and z: the z's outline, stroked wider.
    const BOLD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
<defs><mask id="m"><rect width="24" height="24" fill="#fff"/><path d="M7.6 12.9 L15.2 12.9 L12.4 16.3 L21.4 23 L14 19.6 L9.4 18 L11.4 14.6 L8.9 14.6 Z" fill="#000" stroke="#000" stroke-width="1.8" stroke-linejoin="round"/></mask></defs>
<path fill-rule="evenodd" mask="url(#m)" d="M2.6 10.3 a9.3 9.3 0 1 0 18.6 0 a9.3 9.3 0 1 0 -18.6 0 Z M5.7 10.3 a6.2 6.2 0 1 0 12.4 0 a6.2 6.2 0 1 0 -12.4 0 Z"/>
<path d="M7.6 12.9 L15.2 12.9 L12.4 16.3 L21.4 23 L14 19.6 L9.4 18 L11.4 14.6 L8.9 14.6 Z" fill="#000"/>
</svg>"##;
    const THIN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
<defs><mask id="m"><rect width="24" height="24" fill="#fff"/><path d="M7.6 12.9 L15.2 12.9 L12.4 16.3 L21.4 23 L14 19.6 L9.4 18 L11.4 14.6 L8.9 14.6 Z" fill="#000" stroke="#000" stroke-width="1.6" stroke-linejoin="round"/></mask></defs>
<path fill-rule="evenodd" mask="url(#m)" d="M2.9 10.3 a9 9 0 1 0 18 0 a9 9 0 1 0 -18 0 Z M5 10.3 a6.9 6.9 0 1 0 13.8 0 a6.9 6.9 0 1 0 -13.8 0 Z"/>
<path d="M7.6 12.9 L15.2 12.9 L12.4 16.3 L21.4 23 L14 19.6 L9.4 18 L11.4 14.6 L8.9 14.6 Z" fill="#000"/>
</svg>"##;
    gpui_kit::component::Icon::default().data(if bold { BOLD } else { THIN })
}

/// `text` in runs of one colour each, Quake's codes read: the text without
/// the codes, and `(byte range, colour)` for each coloured run.
pub fn quake_runs(text: &str, palette: &Palette) -> (String, Vec<(std::ops::Range<usize>, Hsla)>) {
    let (plain, runs) = crate::servers::color_runs(text);
    let runs = runs
        .into_iter()
        .map(|(range, code)| (range, quake_color(code, palette)))
        .collect();
    (plain, runs)
}
