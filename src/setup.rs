//! The first setup: shown in place of the pages while Quake Zero is not
//! installed, as the launcher is of little use without it. One screen with
//! everything a new installation asks: the folder, whether Quake Live's
//! configs and demos are taken, the language and the look; then the
//! installation's progress. It can be left for the launcher at any time (the
//! servers are there without the game, Quake Live can be started), also
//! while the game is being installed; the game's card leads back to it.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Load, Msg, QzApp, big_button};
use crate::game::{self, Install};
use crate::import::Available;
use crate::releases::{self, Release};
use crate::settings::GameClient;
use crate::settings_view::{hint, language_picker, mode_picker, row, schemes, section};
use crate::theme::{Palette, sc};
use crate::update::Job;

/// Quake Live as the setup found it.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeLive {
    pub dir: PathBuf,
    pub files: Available,
}

pub struct Setup {
    /// Left for the launcher.
    hidden: bool,
    /// The installation was begun here: the screen stays until it is over,
    /// not until the game's program is in its place.
    pub installing: bool,
    /// None while it is looked for.
    quake_live: Option<Option<QuakeLive>>,
    looking: bool,
    /// Whether Quake Live's configs and demos are taken into a new
    /// installation.
    pub import: bool,
}

impl Setup {
    pub fn new() -> Self {
        Self {
            hidden: false,
            installing: false,
            quake_live: None,
            looking: false,
            import: true,
        }
    }
}

impl QzApp {
    /// Whether there is no Quake Zero to start, nor one to restore.
    pub fn lacks_game(&self) -> bool {
        if self.setup.installing && self.update.is_some() {
            return true;
        }
        let known = self.installed_version.as_deref();
        match &self.install {
            None => true,
            Some(i) => !i.has_game() && !known.is_some_and(releases::installable),
        }
    }

    /// Whether the setup is on the screen in place of the pages.
    pub fn shows_setup(&self) -> bool {
        self.prefs.game_client == GameClient::QuakeZero && !self.setup.hidden && self.lacks_game()
    }

    pub fn open_setup(&mut self, cx: &mut Context<Self>) {
        self.setup.hidden = false;
        self.prepare_setup(cx);
        cx.notify();
    }

    pub fn leave_setup(&mut self, cx: &mut Context<Self>) {
        self.setup.hidden = true;
        cx.notify();
    }

    /// Asks for what the setup shows, when it is shown.
    pub fn prepare_setup(&mut self, cx: &mut Context<Self>) {
        if self.finding || !self.shows_setup() {
            return;
        }
        self.need_releases(cx);
        if !matches!(self.setup.quake_live, Some(Some(_))) {
            self.look_for_quake_live(cx);
        }
    }

    pub fn look_for_quake_live(&mut self, cx: &mut Context<Self>) {
        if self.setup.looking {
            return;
        }
        self.setup.looking = true;
        self.setup.quake_live = None;
        self.work(|tx| {
            let found = crate::game_data::quake_live().map(|dir| QuakeLive {
                files: crate::import::available(&dir),
                dir,
            });
            let _ = tx.send_blocking(Msg::QuakeLive(found));
        });
        cx.notify();
    }

    pub fn take_quake_live(&mut self, found: Option<QuakeLive>) {
        self.setup.looking = false;
        self.setup.quake_live = Some(found);
    }

    /// The folder the game goes into: the one chosen, else the one offered.
    fn setup_dir(&self) -> Option<PathBuf> {
        let chosen = self.install.as_ref().map(|i| i.dir.clone());
        chosen.or_else(|| self.new_dir.clone())
    }

    /// The version to install (`available_update` offers none before there is
    /// a folder to update).
    fn newest(&self) -> Option<&Release> {
        releases::update_for(&self.releases, None, self.prefs.experimental)
    }

    /// Whether there is no version to install because their list was not
    /// received (one received before is in the cache).
    fn lacks_list(&self) -> bool {
        self.newest().is_none() && matches!(self.releases_state, Load::Failed(_))
    }

    /// Installs the newest version into the setup's folder.
    fn install_new(&mut self, cx: &mut Context<Self>) {
        if self.game_dir_is_held(cx) {
            return;
        }
        let version = self.newest().map(|r| r.version().to_owned());
        let (Some(dir), Some(version)) = (self.setup_dir(), version) else {
            return;
        };
        // Installed there meanwhile by the official launcher.
        if let Some(install) = Install::at(&dir).filter(Install::has_game) {
            self.set_install(install, cx);
            return;
        }
        if self.install.is_none() {
            self.set_new_dir(dir, cx);
        }
        self.start_update(version, cx);
    }

    pub fn render_setup(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let busy = self.update.is_some();
        let app = cx.entity().downgrade();
        let look = self.prefs.look();
        let game = vec![
            self.render_setup_version(palette, cx),
            self.render_setup_folder(palette, busy, cx),
        ];
        let live = self.render_setup_quake_live(palette, busy, cx);
        let shown_look = if palette.dark {
            schemes(&app, palette, tr!("Dark theme", "Тёмная тема"), look.dark)
        } else {
            schemes(
                &app,
                palette,
                tr!("Light theme", "Светлая тема"),
                look.light,
            )
        };
        let look = vec![
            row(
                palette,
                tr!("Language", "Язык"),
                None,
                language_picker(&app, self.prefs.lang()),
            ),
            row(
                palette,
                tr!("Mode", "Режим"),
                None,
                mode_picker(&app, palette, self.prefs.theme()),
            ),
            shown_look,
        ];
        let width = sc(640.);

        v_flex()
            .size_full()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke)
            .child(
                div().flex_1().min_h_0().child(
                    v_flex()
                        .size_full()
                        .items_center()
                        .px_5()
                        .pt(sc(20.))
                        .pb(sc(16.))
                        .overflow_y_scrollbar()
                        .child(
                            v_flex()
                                .w_full()
                                .max_w(width)
                                .child(
                                    h_flex()
                                        .gap_4()
                                        .child(img(self.icon.clone()).size(sc(52.)))
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_size(sc(20.))
                                                        .font_weight(FontWeight::BOLD)
                                                        .child(tr!(
                                                            "Quake Zero setup",
                                                            "Установка Quake Zero"
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .text_color(palette.ink2)
                                                        .child(tr!(
                                                            "The launcher downloads the game and connects the data of Quake Live to it",
                                                            "Лаунчер скачает игру и подключит к ней данные Quake Live"
                                                        )),
                                                ),
                                        ),
                                )
                                .child(section(palette, tr!("Game", "Игра"), game))
                                .child(section(palette, "Quake Live", live))
                                .child(section(palette, tr!("Look", "Оформление"), look)),
                        ),
                ),
            )
            .child(
                v_flex()
                    .flex_none()
                    .items_center()
                    .px_5()
                    .py(sc(14.))
                    .border_t_1()
                    .border_color(palette.stroke)
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(width)
                            .gap_3()
                            .children(if self.lacks_list() {
                                self.render_list_failure(palette, cx)
                            } else {
                                self.render_failure(palette, cx)
                            })
                            .children(self.render_progress(palette, cx))
                            .child(self.render_setup_buttons(palette, busy, cx)),
                    ),
            )
    }

    fn render_setup_buttons(&self, palette: &Palette, busy: bool, cx: &mut Context<Self>) -> Div {
        // The failure has its own button to try again.
        let failed =
            self.lacks_list() || matches!(&self.update_failed, Some((Job::Install { .. }, _)));
        let ready = self.setup_dir().is_some() && self.newest().is_some();
        h_flex()
            .w_full()
            .justify_between()
            .child(
                Button::new("leave-setup")
                    .ghost()
                    .label(tr!("Go to the launcher", "Перейти в лаунчер"))
                    .tooltip(tr!(
                        "The servers can be looked at without the game; the setup opens again from the game's card",
                        "Серверы можно смотреть и без игры; вернуться к установке можно с карточки игры"
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.leave_setup(cx))),
            )
            .when(!busy && !failed, |d| {
                d.child(
                    big_button(
                        "install-new",
                        IconName::Download,
                        tr!("INSTALL", "УСТАНОВИТЬ"),
                        ready,
                        palette,
                    )
                    .w(sc(260.))
                    .when(ready, |d| {
                        d.on_click(cx.listener(|this, _, _, cx| this.install_new(cx)))
                    }),
                )
            })
    }

    fn render_setup_version(&self, palette: &Palette, cx: &mut Context<Self>) -> Div {
        let title = tr!("Version", "Версия");
        if let Some(release) = self.newest() {
            let text = tr!("the newest, about 34 MB", "новейшая, около 34 МБ");
            let version = div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(release.version().to_owned());
            return row(palette, title, Some(hint(palette, text)), version);
        }
        match &self.releases_state {
            Load::Idle | Load::Loading => row(
                palette,
                title,
                Some(hint(
                    palette,
                    tr!("Asking for the versions…", "Запрашиваем список версий…"),
                )),
                Spinner::new().small(),
            ),
            // Why, and what to do, is told above the buttons.
            Load::Failed(_) => row(
                palette,
                title,
                Some(hint(palette, tr!("unknown", "неизвестна"))),
                gpui_kit::component::Icon::new(IconName::CircleX)
                    .size(sc(18.))
                    .text_color(palette.bad),
            ),
            Load::Ready => row(
                palette,
                title,
                Some(hint(
                    palette,
                    tr!(
                        "There is no stable version to install now",
                        "Стабильной версии для установки сейчас нет"
                    ),
                )),
                Button::new("setup-experimental")
                    .small()
                    .outline()
                    .label(tr!("Take an experimental one", "Взять экспериментальную"))
                    .disabled(self.prefs.experimental)
                    .on_click(cx.listener(|this, _, _, cx| this.set_experimental(true, cx))),
            ),
        }
    }

    fn render_setup_folder(&self, palette: &Palette, busy: bool, cx: &mut Context<Self>) -> Div {
        let dir = match self.setup_dir() {
            Some(dir) => dir.display().to_string(),
            None if self.finding => tr!("Looking for the game…", "Ищем игру…").into(),
            None => tr!("not chosen", "не выбрана").into(),
        };
        let texts = v_flex()
            .gap_0p5()
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_xs()
                    .text_color(palette.ink)
                    .child(dir),
            )
            .child(hint(
                palette,
                tr!(
                    "If you have Quake Zero already, choose its folder",
                    "Если Quake Zero у вас уже есть, выберите её папку"
                ),
            ))
            .into_any_element();
        row(
            palette,
            tr!("Folder", "Папка"),
            Some(texts),
            Button::new("setup-dir")
                .small()
                .outline()
                .icon(IconName::FolderOpen)
                .label(tr!("Choose…", "Выбрать…"))
                .disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.choose_game_dir(cx))),
        )
    }

    fn render_setup_quake_live(
        &self,
        palette: &Palette,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let title = tr!("Game data (pak00.pk3)", "Данные игры (pak00.pk3)");
        let live = match &self.setup.quake_live {
            None => {
                return vec![row(
                    palette,
                    title,
                    Some(hint(
                        palette,
                        tr!("Looking for Quake Live…", "Поиск Quake Live…"),
                    )),
                    Spinner::new().small(),
                )];
            }
            Some(None) => {
                return vec![row(
                    palette,
                    title,
                    Some(
                        div()
                            .text_xs()
                            .text_color(palette.warn)
                            .child(tr!(
                                "Quake Live was not found in Steam, and Quake Zero does not start without its data. Install Quake Live, or choose pak00.pk3 on the game's card after the installation",
                                "Quake Live не найдена в Steam, а без её данных Quake Zero не запустится. Установите Quake Live или после установки выберите pak00.pk3 на карточке игры"
                            ))
                            .into_any_element(),
                    ),
                    Button::new("setup-quake-live")
                        .small()
                        .outline()
                        .icon(IconName::RefreshCw)
                        .label(tr!("Check again", "Проверить снова"))
                        .on_click(cx.listener(|this, _, _, cx| this.look_for_quake_live(cx))),
                )];
            }
            Some(Some(live)) => live,
        };
        let dir = live.dir.display();
        let there = self.install.as_ref().is_some_and(Install::has_data);
        let linked = self
            .setup_dir()
            .is_some_and(|to| game::drive(&to) == game::drive(&live.dir));
        let mut rows = vec![row(
            palette,
            title,
            Some(hint(
                palette,
                if there {
                    tr!("Already in the folder", "Уже лежат в папке").to_owned()
                } else if linked {
                    tr!(
                        format!("From {dir}, takes no space"),
                        format!("Из {dir}, без лишнего места на диске")
                    )
                } else {
                    tr!(
                        format!("Copied from {dir}, about 1 GB: it is on another drive"),
                        format!("Копия из {dir}, около 1 ГБ: игра на другом диске")
                    )
                },
            )),
            gpui_kit::component::Icon::new(IconName::CircleCheck)
                .size(sc(18.))
                .text_color(palette.good),
        )];
        // A folder with configs in it keeps them.
        let files = &live.files;
        if files.count() > 0 && (busy || self.configs.is_empty()) {
            let (configs, huds, demos) = (files.configs, files.huds, files.demos);
            let size = crate::files::human_size(files.bytes);
            rows.push(row(
                palette,
                tr!("Take my configs and demos", "Забрать мои конфиги и демки"),
                Some(hint(
                    palette,
                    tr!(
                        format!("Configs: {configs}, HUD files: {huds}, demos: {demos} ({size})"),
                        format!("Конфигов: {configs}, файлов HUD: {huds}, демок: {demos} ({size})")
                    ),
                )),
                Switch::new("setup-import")
                    .checked(self.setup.import)
                    .disabled(busy)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.setup.import = *on;
                        cx.notify();
                    })),
            ));
        }
        rows
    }
}
