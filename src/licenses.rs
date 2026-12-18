//! The licences, from About: the program's MIT License, the overview of the
//! third-party material (`THIRD_PARTY_LICENSES.md`), the GNU GPL v2 that
//! Quake Zero's help texts come under, and the notices of the Rust crates
//! (`licenses/THIRD_PARTY_NOTICES.txt`, written by `tools/notices.py`). The
//! parts are listed on the left; the text is shown in a read-only editor,
//! wrapped at the window's width, with the editor's search (`Ctrl+F`).

use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::{ActiveTheme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{Palette, sc};

const LICENSE: &str = include_str!("../LICENSE");
const OVERVIEW: &str = include_str!("../THIRD_PARTY_LICENSES.md");
const GPL: &str = include_str!("../licenses/GPL-2.0.txt");
const NOTICES: &str = include_str!("../licenses/THIRD_PARTY_NOTICES.txt");

/// The window's size at the font size of 14 (`sc`).
pub const WIDTH: f32 = 900.;
const HEIGHT: f32 = 580.;
const SIDEBAR_WIDTH: f32 = 220.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Program,
    Overview,
    Gpl,
    Libraries,
}

impl Part {
    const ALL: [Part; 4] = [Part::Program, Part::Overview, Part::Gpl, Part::Libraries];

    fn title(self) -> String {
        match self {
            Part::Program => format!("{}: MIT", crate::APP_NAME),
            Part::Overview => tr!("Third-party material", "Сторонние материалы").to_owned(),
            Part::Gpl => tr!("GNU GPL v2 (Quake Zero)", "GNU GPL v2 (Quake Zero)").to_owned(),
            Part::Libraries => tr!("Libraries and icons", "Библиотеки и иконки").to_owned(),
        }
    }

    fn text(self) -> &'static str {
        match self {
            Part::Program => LICENSE,
            Part::Overview => OVERVIEW,
            Part::Gpl => GPL,
            Part::Libraries => NOTICES,
        }
    }
}

pub struct LicensesView {
    part: Part,
    text: Entity<EditorState>,
}

impl LicensesView {
    pub fn new(part: Part, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(false)
                .folding(false)
                .soft_wrap(true)
        });
        text.update(cx, |state, cx| state.set_value(part.text(), window, cx));
        Self { part, text }
    }

    fn show(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        if part != self.part {
            self.part = part;
            self.text
                .update(cx, |state, cx| state.set_value(part.text(), window, cx));
            cx.notify();
        }
    }
}

impl Render for LicensesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        // Rounded as the dialog's corners, inside its border.
        let radius = (cx.theme().radius_lg - px(1.)).max(px(0.));
        let parts = Part::ALL.iter().map(|&p| {
            let selected = p == self.part;
            h_flex()
                .id(SharedString::from(format!("license-{p:?}")))
                .relative()
                .min_h(sc(34.))
                .px(sc(14.))
                .py(sc(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_sm()
                .text_color(if selected { palette.ink } else { palette.ink2 })
                .when(selected, |d| {
                    d.bg(palette.layer_strong)
                        .font_weight(FontWeight::MEDIUM)
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top(sc(9.))
                                .w(px(3.))
                                .h(sc(16.))
                                .rounded_full()
                                .bg(palette.accent),
                        )
                })
                .when(!selected, |d| {
                    d.hover(|d| d.bg(palette.hover).text_color(palette.ink))
                })
                .child(p.title())
                .on_click(cx.listener(move |this, _, window, cx| this.show(p, window, cx)))
        });

        h_flex()
            .w_full()
            .h(sc(HEIGHT))
            .items_start()
            .child(
                v_flex()
                    .w(sc(SIDEBAR_WIDTH))
                    .flex_none()
                    .h_full()
                    .rounded_l(radius)
                    .bg(palette.mono_bg)
                    .border_r_1()
                    .border_color(palette.stroke)
                    .child(
                        div()
                            .px(sc(20.))
                            .pt(sc(20.))
                            .pb(sc(16.))
                            .text_size(sc(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink)
                            .child(tr!("Licenses", "Лицензии")),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h_0()
                            .px(sc(10.))
                            .gap(px(2.))
                            .children(parts),
                    )
                    .child(
                        div()
                            .p(sc(16.))
                            .text_xs()
                            .text_color(palette.ink3)
                            .child(tr!(
                                "The same texts are in the program's folder. Ctrl+F searches the text.",
                                "Те же тексты лежат в папке программы. Ctrl+F — поиск по тексту."
                            )),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(sc(24.))
                    .pr(sc(20.))
                    .pt(sc(18.))
                    .pb(sc(20.))
                    .gap(sc(12.))
                    .child(
                        // Clear of the dialog's cross in the corner.
                        div()
                            .pr(sc(36.))
                            .text_size(sc(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink)
                            .child(self.part.title()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .rounded(px(8.))
                            .overflow_hidden()
                            .border_1()
                            .border_color(palette.stroke)
                            .child(
                                Editor::new(&self.text)
                                    .bordered(false)
                                    .size_full()
                                    .readonly(true),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui_kit's glob brings its own `test` attribute.
    use super::{GPL, LICENSE, NOTICES, OVERVIEW, Part};

    /// FNV-1a 64 of Cargo.lock without carriage returns and without the
    /// package's own version, as `tools/notices.py` computes it.
    fn lock_hash() -> String {
        let lock = include_str!("../Cargo.lock").replace('\r', "");
        let lines: Vec<&str> = lock.split('\n').collect();
        let kept: Vec<&str> = lines
            .iter()
            .enumerate()
            .filter(|(i, line)| {
                !(*i > 0
                    && lines[i - 1] == "name = \"qz_launcher\""
                    && line.starts_with("version = "))
            })
            .map(|(_, line)| *line)
            .collect();
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in kept.join("\n").bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!("{hash:016x}")
    }

    #[test]
    fn notices_follow_cargo_lock() {
        let hash = lock_hash();
        assert!(
            NOTICES.contains(&format!("Cargo.lock FNV-1a 64: {hash}")),
            "licenses/THIRD_PARTY_NOTICES.txt is older than Cargo.lock: run python tools/notices.py"
        );
    }

    #[test]
    fn the_overview_names_the_commit_of_the_help_texts() {
        // The first line of assets/cvars.txt: "… quakezero.git <commit> (GPL-2.0)."
        let table = include_str!("../assets/cvars.txt");
        let first = table.lines().next().unwrap();
        let commit = first
            .split(".git ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .expect("the commit in the first line of assets/cvars.txt");
        assert!(
            OVERVIEW.contains(&format!("`{commit}`")),
            "THIRD_PARTY_LICENSES.md does not name the commit {commit} of assets/cvars.txt"
        );
    }

    #[test]
    fn every_part_has_its_text() {
        assert!(LICENSE.contains("MIT License"));
        assert!(GPL.contains("GNU GENERAL PUBLIC LICENSE") && GPL.contains("Version 2"));
        assert!(OVERVIEW.contains("GNU General Public License"));
        assert!(NOTICES.contains("LICENSE-LUCIDE"));
        assert!(Part::ALL.iter().all(|p| !p.text().is_empty()));
    }
}
