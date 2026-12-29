//! The players the user marked with a star, by their nicknames: the servers
//! tell no more of a player (A2S). They are marked in a server's card or in a
//! match report, kept in `Prefs::friends`, and told of when they join a
//! watched server (`servers_page/alerts.rs`).

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::QzApp;
use crate::servers::strip_colors;
use crate::theme::Palette;

/// A nickname as it is kept: without colours.
fn plain(name: &str) -> String {
    strip_colors(name).trim().to_owned()
}

/// Whether `name` is one of `friends`, whatever its colours and case.
pub fn is_friend(friends: &[String], name: &str) -> bool {
    let name = plain(name).to_lowercase();
    friends.iter().any(|f| f.to_lowercase() == name)
}

/// Adds the player or takes them out; whether they are a friend now.
fn toggle(friends: &mut Vec<String>, name: &str) -> bool {
    if is_friend(friends, name) {
        let name = plain(name).to_lowercase();
        friends.retain(|f| f.to_lowercase() != name);
        return false;
    }
    let name = plain(name);
    let added = !name.is_empty();
    if added {
        friends.push(name);
    }
    added
}

impl QzApp {
    pub fn toggle_friend(&mut self, name: &str, cx: &mut Context<Self>) {
        let name = plain(name);
        if toggle(&mut self.prefs.friends, &name) {
            self.notify_info(if self.prefs.server_watches.is_empty() {
                tr!(
                    format!(
                        "{name} is a friend now. To be told when they join a server, watch it: the bell on its card"
                    ),
                    format!(
                        "{name} теперь в знакомых. Чтобы узнавать о входе на сервер, включите его отслеживание: колокольчик в карточке"
                    )
                )
            } else {
                tr!(
                    format!("{name} is a friend now: you will be told when they join a watched server"),
                    format!(
                        "{name} теперь в знакомых: лаунчер сообщит о входе на отслеживаемый сервер"
                    )
                )
            });
        }
        self.prefs.save();
        cx.notify();
    }

    /// The star of a player.
    pub fn friend_button(
        &self,
        id: impl Into<ElementId>,
        name: &str,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Button {
        let friend = is_friend(&self.prefs.friends, name);
        let name = name.to_owned();
        Button::new(id)
            .ghost()
            .xsmall()
            .icon(IconName::Star)
            .when(friend, |b| b.text_color(palette.warn))
            .tooltip(if friend {
                tr!("Remove from friends", "Убрать из знакомых")
            } else {
                tr!(
                    "Add to friends: tell when they join a watched server",
                    "Добавить в знакомые: сообщать о входе на отслеживаемый сервер"
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_friend(&name, cx);
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{is_friend, toggle};

    #[test]
    fn a_friend_is_known_by_the_nickname_without_colours() {
        let mut friends = Vec::new();
        assert!(toggle(&mut friends, " ^1Ole^7gator "));
        assert_eq!(friends, ["Olegator"]);
        assert!(is_friend(&friends, "^4OLEGATOR"));
        assert!(!is_friend(&friends, "Olegator2") && !is_friend(&friends, ""));
        assert!(!toggle(&mut friends, "olegator"));
        assert!(friends.is_empty());
        // A nickname of colours alone is none.
        assert!(!toggle(&mut friends, "^1 ") && friends.is_empty());
    }
}
