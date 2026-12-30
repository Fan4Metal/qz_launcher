//! The Updates page: the installed version and the update offered (stable
//! or, with "Experimental versions", previews too), the list of releases,
//! and the selected release's notes with a button to install it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::progress::Progress as ProgressBar;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Icon, Selectable, Sizable, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Load, Msg, QzApp, UpdateTask};
use crate::failure::Failure;
use crate::game_data::Outcome;
use crate::import::Imported;
use crate::releases::{self, Release};
use crate::settings::Page;
use crate::theme::{Palette, sc};
use crate::update::{self, Job, Progress};

impl QzApp {
    /// Asks for the releases where they are needed, unless this run has them:
    /// the check at start may be off (`Prefs::check_game_updates`), or have
    /// failed before the network was there.
    pub fn need_releases(&mut self, cx: &mut Context<Self>) {
        if matches!(self.releases_state, Load::Idle | Load::Failed(_)) {
            self.refresh_releases(cx);
        }
    }

    pub fn refresh_releases(&mut self, cx: &mut Context<Self>) {
        if self.releases_state == Load::Loading {
            return;
        }
        self.releases_state = Load::Loading;
        // The installed version read again first: the game may have been
        // updated since by its own launcher.
        let install = self.install.clone();
        self.work(move |tx| {
            if let Some(install) = install {
                let version = install.version();
                let _ = tx.send_blocking(Msg::InstalledVersion(install.dir, version));
            }
            let _ = tx.send_blocking(Msg::Releases(releases::fetch_list()));
        });
        if let Some(tag) = self.selected_release.clone() {
            self.load_notes(&tag);
        }
        cx.notify();
    }

    pub fn take_releases(&mut self, result: Result<Vec<Release>, Failure>, cx: &mut Context<Self>) {
        match result {
            Ok(list) => {
                releases::save_cached_list(&list);
                self.releases = list;
                self.releases_state = Load::Ready;
                let keep = self
                    .selected_release
                    .as_ref()
                    .is_some_and(|t| self.releases.iter().any(|r| &r.tag == t));
                if !keep {
                    // The update offered, else the newest.
                    let tag = self
                        .available_update()
                        .or(self.releases.first())
                        .map(|r| r.tag.clone());
                    self.selected_release = tag;
                }
                if let Some(tag) = self.selected_release.clone() {
                    self.load_notes(&tag);
                }
            }
            Err(e) => self.releases_state = Load::Failed(e),
        }
        cx.notify();
    }

    /// The update to offer, if any.
    pub fn available_update(&self) -> Option<&Release> {
        self.install.as_ref()?;
        releases::update_for(
            &self.releases,
            self.installed_version.as_deref(),
            self.prefs.experimental,
        )
    }

    /// The notes of `tag` in the interface's language: from the cache at once,
    /// and asked for (they may have changed or been translated since).
    pub fn load_notes(&mut self, tag: &str) {
        let lang = crate::i18n::lang();
        let key = (tag.to_owned(), lang);
        if !self.notes.contains_key(&key)
            && let Some(text) = releases::load_cached_notes(tag, lang)
        {
            self.notes.insert(key.clone(), Ok(text));
        }
        if self.notes_loading.contains(&key) {
            return;
        }
        let Some(release) = self.releases.iter().find(|r| r.tag == tag).cloned() else {
            return;
        };
        self.notes_loading.insert(key);
        let tag = tag.to_owned();
        self.work(move |tx| {
            let notes = releases::fetch_notes(&release, lang);
            let _ = tx.send_blocking(Msg::Notes(tag, lang, notes));
        });
    }

    fn select_release(&mut self, tag: String, cx: &mut Context<Self>) {
        self.load_notes(&tag);
        self.selected_release = Some(tag);
        cx.notify();
    }

    pub fn set_experimental(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.experimental = on;
        self.prefs.save();
        cx.notify();
    }

    pub fn start_update(&mut self, version: String, cx: &mut Context<Self>) {
        self.install_version(version, false, cx);
    }

    /// `anyway`: also when the version's signature does not match, which the
    /// user has been told.
    fn install_version(&mut self, version: String, anyway: bool, cx: &mut Context<Self>) {
        if self.update.is_some() {
            return;
        }
        if self.install.is_none() {
            self.notify_error(tr!(
                "Choose the game's folder first",
                "Сначала выберите папку игры"
            ));
            cx.notify();
            return;
        }
        if self.game_runs(cx) {
            return;
        }
        // As chosen in the setup.
        let import = self.setup.import;
        let job = Job::Install {
            version,
            anyway,
            import,
        };
        self.start_job(job, true, cx);
    }

    /// The installed version, when it can be installed over itself, which
    /// brings damaged and missing files back.
    pub fn restorable(&self) -> Option<String> {
        self.installed_version
            .clone()
            .filter(|v| self.install.is_some() && self.update.is_none() && releases::installable(v))
    }

    /// Asks before `version`, the one installed, is installed again: a file
    /// the user has changed by hand looks no different from a damaged one.
    pub fn confirm_restore(
        app: WeakEntity<Self>,
        version: String,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (app, version) = (app.clone(), version.clone());
            alert
                .title(tr!(
                    format!("Restore Quake Zero {version}?"),
                    format!("Восстановить Quake Zero {version}?")
                ))
                .description(tr!(
                    "The files of this version are downloaded again (about 34 MB) and replace those in the game's folder, also the ones changed by hand, such as a font in pak01.pk3. Configs, demos and pak00.pk3 stay as they are.",
                    "Файлы этой версии будут скачаны заново (около 34 МБ) и заменят те, что в папке игры, в том числе изменённые вручную, например шрифт в pak01.pk3. Конфиги, демки и pak00.pk3 останутся как есть."
                ))
                .confirm()
                .show_cancel(true)
                .ok_text(tr!("Restore", "Восстановить"))
                .cancel_text(tr!("Cancel", "Отмена"))
                .on_ok(move |_, _, cx| {
                    app.update(cx, |app, cx| {
                        // Where its progress, or its failure, is shown.
                        app.set_page(Page::Updates, cx);
                        app.start_update(version.clone(), cx);
                    })
                    .ok();
                    true
                })
        });
    }

    /// Whether the game runs, which is told: its files cannot be changed.
    fn game_runs(&mut self, cx: &mut Context<Self>) -> bool {
        let runs = self.install.as_ref().is_some_and(|i| i.running());
        if runs {
            self.notify_error(tr!("Close the game first", "Сначала закройте игру"));
            cx.notify();
        }
        runs
    }

    /// Connects Quake Live's `pak00.pk3`, missing in the game's folder: by
    /// itself when the folder is found, or `asked` for on the game's card.
    pub fn connect_data(&mut self, asked: bool, cx: &mut Context<Self>) {
        self.start_job(Job::Data { chosen: None }, asked, cx);
    }

    /// "Choose a file…" of the game's card: `pak00.pk3` from anywhere, for a
    /// Quake Live that is not in a Steam library here.
    pub fn choose_data(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("Choose", "Выбрать").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let chosen = paths.pop();
            this.update(cx, |app, cx| {
                // Begun while the dialog was open.
                if app.update.is_some() {
                    app.notify_error(tr!(
                        "Wait for the update to finish",
                        "Дождитесь окончания обновления"
                    ));
                    cx.notify();
                    return;
                }
                app.start_job(Job::Data { chosen }, true, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Takes the player's configs and demos of Quake Live, asked for in the
    /// menu of the game's card.
    pub fn import_quake_live(&mut self, replace: bool, cx: &mut Context<Self>) {
        // The game writes its configs as it quits; an edited one is not to
        // change under the editor.
        if self.game_dir_is_held(cx) || self.game_runs(cx) {
            return;
        }
        self.start_job(Job::Import { replace }, true, cx);
    }

    pub fn confirm_import(app: WeakEntity<Self>, window: &mut Window, cx: &mut App) {
        window.open_alert_dialog(cx, move |alert, _, _| {
            let app = app.clone();
            alert
                .title(tr!(
                    "Replace the configs with those of Quake Live?",
                    "Заменить конфиги на конфиги Quake Live?"
                ))
                .description(tr!(
                    "Configs of the same name (qzconfig.cfg, autoexec.cfg and others) are replaced; their present text stays in the history on the Configs page. Missing configs and demos are added.",
                    "Конфиги с теми же именами (qzconfig.cfg, autoexec.cfg и другие) будут заменены; их нынешний текст останется в истории на странице «Конфиги». Недостающие конфиги и демки будут добавлены."
                ))
                .confirm()
                .show_cancel(true)
                .ok_text(tr!("Replace", "Заменить"))
                .cancel_text(tr!("Cancel", "Отмена"))
                .on_ok(move |_, _, cx| {
                    app.update(cx, |app, cx| app.import_quake_live(true, cx)).ok();
                    true
                })
        });
    }

    /// Starts `job` in the game's folder, unless another one is under way.
    fn start_job(&mut self, job: Job, asked: bool, cx: &mut Context<Self>) {
        let Some(install) = self.install.clone().filter(|_| self.update.is_none()) else {
            return;
        };
        if matches!(job, Job::Install { .. }) {
            self.setup.installing = self.lacks_game();
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.update_failed = None;
        self.update = Some(UpdateTask {
            job: job.clone(),
            asked,
            progress: match job {
                Job::Install { .. } => Progress::Preparing,
                Job::Data { .. } => Progress::Data { done: 0, total: 0 },
                Job::Import { .. } => Progress::Importing { done: 0, total: 0 },
            },
            cancel: cancel.clone(),
        });
        self.work(move |tx| {
            update::start(&install, job, cancel, |p| {
                let _ = tx.send_blocking(Msg::Update(p));
            });
        });
        cx.notify();
    }

    /// Tells what was taken from Quake Live; that there was nothing, only
    /// when the user `asked` for it.
    fn tell_import(&mut self, imported: &Option<Imported>, asked: bool) {
        match imported {
            Some(i) if i.configs + i.huds + i.demos > 0 => {
                let (configs, huds, demos) = (i.configs, i.huds, i.demos);
                self.notify_info(tr!(
                    format!("Taken from Quake Live: configs: {configs}, HUD files: {huds}, demos: {demos}"),
                    format!("Из Quake Live взято: конфигов — {configs}, файлов HUD — {huds}, демок — {demos}")
                ));
            }
            Some(_) if asked => self.notify_info(tr!(
                "Nothing new in Quake Live: its configs and demos are here already",
                "В Quake Live нет ничего нового: её конфиги и демки здесь уже есть"
            )),
            None if asked => self.notify_error(tr!(
                "No configs or demos of Quake Live were found in the Steam libraries",
                "Конфиги и демки Quake Live не найдены в библиотеках Steam"
            )),
            _ => {}
        }
    }
    /// Tells what became of Quake Live's data; that it was not found, only
    /// when the user `asked`: the game's card shows it anyway.
    fn tell_data(&mut self, data: &Outcome, job: &Job, asked: bool) {
        match data {
            Outcome::Linked | Outcome::Copied => self.notify_info(tr!(
                "pak00.pk3 of Quake Live is connected",
                "pak00.pk3 из Quake Live подключён"
            )),
            Outcome::NotFound if asked => self.notify_error(tr!(
                "Quake Live was not found in the Steam libraries: install it in Steam, or choose its pak00.pk3 yourself (Choose a file…)",
                "Quake Live не найдена в библиотеках Steam: установите её в Steam или укажите её pak00.pk3 сами («Выбрать файл…»)"
            )),
            Outcome::Failed(e) => {
                let chosen = match job {
                    Job::Data { chosen } => chosen.clone(),
                    _ => None,
                };
                self.fail(Job::Data { chosen }, e.clone());
            }
            Outcome::Cancelled => self.notify_info(tr!(
                "Copying pak00.pk3 was cancelled",
                "Копирование pak00.pk3 отменено"
            )),
            Outcome::Present | Outcome::NotFound => {}
        }
    }

    /// Shows why an installation failed on the Updates page or in the setup,
    /// and in the corner of the window when another page is open.
    fn fail(&mut self, job: Job, failure: Failure) {
        if self.prefs.page != Page::Updates && !self.shows_setup() {
            let (what, cause) = (&failure.what, &failure.cause);
            self.notify_error(tr!(
                format!("{what}: {cause}. See the Updates page for the details"),
                format!("{what}: {cause}. Подробности — на странице «Обновления»")
            ));
        }
        self.update_failed = Some((job, failure));
    }

    fn retry_update(&mut self, cx: &mut Context<Self>) {
        match self.update_failed.as_ref().map(|(job, _)| job.clone()) {
            Some(Job::Install {
                version, anyway, ..
            }) => self.install_version(version, anyway, cx),
            Some(job @ Job::Data { .. }) => self.start_job(job, true, cx),
            Some(Job::Import { replace }) => self.import_quake_live(replace, cx),
            None => {}
        }
    }

    /// The last failure, with what can be done about it.
    pub fn render_failure(&self, palette: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (job, failure) = self.update_failed.as_ref()?;
        let mut actions = vec![
            Button::new("retry-update")
                .small()
                .primary()
                .icon(IconName::RefreshCw)
                .label(tr!("Try again", "Повторить"))
                .on_click(cx.listener(|this, _, _, cx| this.retry_update(cx))),
        ];
        if let Job::Install { version, .. } = job
            && failure.distrusted
        {
            let version = version.clone();
            actions.push(
                Button::new("install-anyway")
                    .small()
                    .outline()
                    .icon(IconName::TriangleAlert)
                    .label(tr!("Install anyway", "Всё равно установить"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.install_version(version.clone(), true, cx);
                    })),
            );
        }
        let close = Button::new("close-failure")
            .small()
            .ghost()
            .label(tr!("Close", "Закрыть"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.update_failed = None;
                cx.notify();
            }));
        Some(Self::failure_box(
            failure,
            actions,
            Some(close),
            palette,
            cx,
        ))
    }

    /// Why the list of versions was not received, for the setup, which can
    /// do nothing without it.
    pub fn render_list_failure(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Load::Failed(failure) = &self.releases_state else {
            return None;
        };
        let retry = Button::new("retry-releases")
            .small()
            .primary()
            .icon(IconName::RefreshCw)
            .label(tr!("Try again", "Повторить"))
            .on_click(cx.listener(|this, _, _, cx| this.refresh_releases(cx)));
        Some(Self::failure_box(failure, vec![retry], None, palette, cx))
    }

    /// A failure: what, why, what to try, the technical details, and the
    /// buttons, `actions` before **Copy** and `close` after it.
    fn failure_box(
        failure: &Failure,
        actions: Vec<Button>,
        close: Option<Button>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let report = failure.report();
        v_flex()
            .flex_none()
            .w_full()
            .p_4()
            .gap_2()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.bad)
            .child(
                h_flex()
                    .gap_2()
                    .text_color(palette.bad)
                    .child(Icon::new(IconName::CircleX).size(px(18.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(failure.what.clone()),
                    ),
            )
            .child(div().text_sm().child(tr!(
                format!("Cause: {}", failure.cause),
                format!("Причина: {}", failure.cause)
            )))
            .children(
                failure
                    .hint
                    .clone()
                    .map(|hint| div().text_sm().text_color(palette.ink2).child(hint)),
            )
            .child(
                v_flex().text_xs().text_color(palette.ink3).children(
                    failure
                        .details
                        .iter()
                        .map(|line| div().w_full().child(line.clone())),
                ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .children(actions)
                    .child(
                        Button::new("copy-failure")
                            .small()
                            .outline()
                            .icon(IconName::Copy)
                            .label(tr!("Copy", "Скопировать"))
                            .tooltip(tr!(
                                "Copy the message with its details",
                                "Скопировать сообщение с подробностями"
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(report.clone()));
                                this.notify_info(tr!("Copied", "Скопировано"));
                                cx.notify();
                            })),
                    )
                    .children(close),
            )
            .into_any_element()
    }

    fn cancel_update(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = &self.update {
            task.cancel.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    pub fn take_progress(&mut self, progress: Progress, cx: &mut Context<Self>) {
        match &progress {
            Progress::Done(finished) => {
                let Some(task) = self.update.take() else {
                    return;
                };
                self.setup.installing = false;
                if let Some(version) = &finished.version {
                    let before = self.installed_version.replace(version.clone());
                    self.notify_info(if before.as_ref() == Some(version) {
                        tr!(
                            format!("Quake Zero {version} is restored"),
                            format!("Quake Zero {version} восстановлена")
                        )
                    } else {
                        tr!(
                            format!("Quake Zero {version} is installed"),
                            format!("Quake Zero {version} установлена")
                        )
                    });
                }
                match &finished.imported {
                    Some(Ok(imported)) => {
                        // A new installation without anything to take is
                        // nothing to tell.
                        let asked = matches!(task.job, Job::Import { .. });
                        self.tell_import(imported, asked);
                    }
                    Some(Err(e)) => {
                        let replace = task.job == Job::Import { replace: true };
                        self.fail(Job::Import { replace }, e.clone());
                    }
                    None => {}
                }
                if finished.version.is_some() || finished.imported.is_some() {
                    self.scan_files();
                }
                if let Some(data) = &finished.data {
                    self.tell_data(data, &task.job, task.asked);
                }
            }
            Progress::Failed(e) => {
                self.setup.installing = false;
                if let Some(task) = self.update.take() {
                    self.fail(task.job, e.clone());
                }
            }
            Progress::Cancelled => {
                self.update = None;
                let first = std::mem::take(&mut self.setup.installing);
                self.notify_info(if first {
                    tr!("The installation was cancelled", "Установка отменена")
                } else {
                    tr!("The update was cancelled", "Обновление отменено")
                });
            }
            _ => {
                if let Some(task) = &mut self.update {
                    task.progress = progress;
                }
            }
        }
        cx.notify();
    }

    // Rendering.

    pub fn render_updates(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        h_flex()
            .size_full()
            .gap_3()
            .child(self.render_release_list(palette, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap_3()
                    .children(self.render_failure(palette, cx))
                    .child(self.render_release_notes(palette, cx)),
            )
    }

    /// The update task's progress: a bar and what is being done.
    pub fn render_progress(&self, palette: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let task = self.update.as_ref()?;
        let text = match &task.progress {
            Progress::Preparing => tr!("Preparing…", "Подготовка…").to_owned(),
            Progress::Downloading { done, total } => tr!(
                format!(
                    "Downloading {} of {}",
                    crate::files::human_size(*done),
                    crate::files::human_size(*total)
                ),
                format!(
                    "Загрузка: {} из {}",
                    crate::files::human_size(*done),
                    crate::files::human_size(*total)
                )
            ),
            Progress::Verifying => tr!("Checking the file…", "Проверка файла…").to_owned(),
            Progress::Installing { done, total } => tr!(
                format!("Installing: file {done} of {total}"),
                format!("Установка: файл {done} из {total}")
            ),
            Progress::Data { total: 0, .. } | Progress::Importing { total: 0, .. } => {
                tr!("Looking for Quake Live…", "Поиск Quake Live…").to_owned()
            }
            Progress::Importing { done, total } => tr!(
                format!("Configs and demos: {done} of {total}"),
                format!("Конфиги и демки: {done} из {total}")
            ),
            Progress::Data { done, total } => tr!(
                format!(
                    "Copying pak00.pk3: {} of {}",
                    crate::files::human_size(*done),
                    crate::files::human_size(*total)
                ),
                format!(
                    "Копирование pak00.pk3: {} из {}",
                    crate::files::human_size(*done),
                    crate::files::human_size(*total)
                )
            ),
            _ => String::new(),
        };
        let can_cancel = matches!(
            task.progress,
            Progress::Preparing
                | Progress::Downloading { .. }
                | Progress::Data { .. }
                | Progress::Importing { .. }
        );
        let fraction = task.progress.fraction();
        Some(
            v_flex()
                .gap_1p5()
                .child(
                    h_flex()
                        .justify_between()
                        .text_xs()
                        .text_color(palette.ink2)
                        .child(match &task.job {
                            Job::Install { version: v, .. } => {
                                tr!(format!("Installing {v}"), format!("Установка {v}"))
                            }
                            Job::Data { .. } => {
                                tr!("Data of Quake Live", "Данные Quake Live").to_owned()
                            }
                            Job::Import { .. } => tr!(
                                "Configs and demos of Quake Live",
                                "Конфиги и демки Quake Live"
                            )
                            .to_owned(),
                        })
                        .child(
                            fraction
                                .map(|f| format!("{:.0} %", f * 100.0))
                                .unwrap_or_default(),
                        ),
                )
                .child(match fraction {
                    Some(f) => ProgressBar::new("update-progress")
                        .value(f * 100.0)
                        .into_any_element(),
                    None => ProgressBar::new("update-progress")
                        .loading(true)
                        .into_any_element(),
                })
                .child(
                    h_flex()
                        .justify_between()
                        .text_xs()
                        .text_color(palette.ink3)
                        .child(text)
                        .when(can_cancel, |d| {
                            d.child(
                                Button::new("cancel-update")
                                    .ghost()
                                    .xsmall()
                                    .label(tr!("Cancel", "Отменить"))
                                    .on_click(cx.listener(|this, _, _, cx| this.cancel_update(cx))),
                            )
                        }),
                )
                .into_any_element(),
        )
    }

    fn render_release_list(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let installed = self.installed_version.clone();
        let offered = self.available_update().map(|r| r.version().to_owned());
        let has_game = !self.lacks_game();
        let loading = self.releases_state == Load::Loading;
        let progress = self.render_progress(palette, cx);
        let busy = self.update.is_some();

        let summary: AnyElement = match (&offered, has_game) {
            (_, false) if self.finding => div()
                .text_sm()
                .text_color(palette.ink2)
                .child(tr!("Looking for the game…", "Ищем игру…"))
                .into_any_element(),
            (_, false) => div()
                .text_sm()
                .text_color(palette.ink2)
                .child(tr!(
                    "Quake Zero is not installed: the card under the pages opens its setup",
                    "Quake Zero не установлена: её установку открывает карточка под страницами"
                ))
                .into_any_element(),
            (Some(v), true) => v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Icon::new(IconName::Sparkles)
                                .size(px(16.))
                                .text_color(palette.accent),
                        )
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(tr!(
                            format!("Version {v} is available"),
                            format!("Доступна версия {v}")
                        ))),
                )
                .when(!busy, |d| {
                    let version = v.clone();
                    d.child(
                        Button::new("install-offered")
                            .primary()
                            .icon(IconName::Download)
                            .label(if installed.is_some() {
                                tr!("Update", "Обновить")
                            } else {
                                tr!("Install", "Установить")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.start_update(version.clone(), cx)
                            })),
                    )
                })
                .into_any_element(),
            // Nothing to offer to a folder without the game: no release
            // passes the filter (there is no stable 4.x yet).
            (None, true) if installed.is_none() && !self.releases.is_empty() => div()
                .text_sm()
                .text_color(palette.ink2)
                .child(if self.prefs.experimental {
                    tr!(
                        "No version can be installed from here yet",
                        "Пока нет версии, которую можно установить отсюда"
                    )
                } else {
                    tr!(
                        "There is no stable version to install yet: turn on experimental versions, or choose one in the list",
                        "Стабильной версии для установки пока нет: включите экспериментальные версии или выберите версию в списке"
                    )
                })
                .into_any_element(),
            (None, true) => h_flex()
                .gap_2()
                .text_sm()
                .text_color(palette.good)
                .child(Icon::new(IconName::CircleCheck).size(px(16.)))
                .child(if self.releases.is_empty() {
                    tr!("No release list yet", "Списка выпусков пока нет")
                } else {
                    tr!(
                        "The newest version is installed",
                        "Установлена новейшая версия"
                    )
                })
                .into_any_element(),
        };

        let rows: Vec<AnyElement> = self
            .releases
            .iter()
            .map(|r| {
                let tag = r.tag.clone();
                let selected = self.selected_release.as_ref() == Some(&r.tag);
                let is_installed = installed.as_deref() == Some(r.version());
                let badge = |text: &'static str, color: Hsla| {
                    div()
                        .px_1p5()
                        .rounded(px(4.))
                        .bg(palette.tint(color))
                        .text_color(color)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .child(text)
                };
                let dimmed = self
                    .notes_find
                    .as_ref()
                    .is_some_and(|find| find.is_without(&r.tag));
                h_flex()
                    .id(SharedString::from(format!("rel-{}", r.tag)))
                    .relative()
                    .when(dimmed, |d| d.opacity(0.45))
                    .h(sc(44.))
                    .px_3()
                    .gap_2()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(palette.layer_strong))
                    .when(!selected, |d| d.hover(|d| d.bg(palette.hover)))
                    .when(selected, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(13.))
                                .w(px(3.))
                                .h(px(18.))
                                .rounded_full()
                                .bg(palette.accent),
                        )
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(r.version().to_owned()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(palette.ink3)
                                    .child(r.date().to_owned()),
                            ),
                    )
                    .when(is_installed, |d| {
                        d.child(badge(tr!("installed", "установлена"), palette.good))
                    })
                    .when(r.prerelease, |d| {
                        d.child(badge(tr!("preview", "превью"), palette.warn))
                    })
                    .when(!r.prerelease, |d| {
                        d.child(badge(tr!("stable", "стабильная"), palette.info))
                    })
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.select_release(tag.clone(), cx)),
                    )
                    .into_any_element()
            })
            .collect();

        let failed = match &self.releases_state {
            Load::Failed(e) => Some(e.clone()),
            _ => None,
        };

        v_flex()
            .w(sc(320.))
            .flex_none()
            .h_full()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke)
            .child(
                v_flex()
                    .p_4()
                    .gap_3()
                    .border_b_1()
                    .border_color(palette.stroke)
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                v_flex()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(palette.ink3)
                                            .child(tr!("Installed", "Установлена")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(installed.clone().unwrap_or_else(|| "—".into())),
                                    ),
                            )
                            .child(
                                Button::new("check-updates")
                                    .ghost()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .loading(loading)
                                    .tooltip(tr!(
                                        "Check for updates (F5)",
                                        "Проверить обновления (F5)"
                                    ))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.refresh_releases(cx)),
                                    ),
                            ),
                    )
                    .child(
                        Switch::new("experimental")
                            .checked(self.prefs.experimental)
                            .label(tr!("Experimental versions", "Экспериментальные версии"))
                            .tooltip(tr!(
                                "Offer previews as updates",
                                "Предлагать превью-версии как обновления"
                            ))
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.set_experimental(*checked, cx)
                            })),
                    )
                    .child(summary)
                    .children(progress)
                    .when_some(failed, |d, e| {
                        let cause = e.cause;
                        d.child(
                            v_flex()
                                .gap_1()
                                .text_xs()
                                .child(div().text_color(palette.bad).child(tr!(
                                    format!("The list could not be refreshed: {cause}"),
                                    format!("Не удалось обновить список: {cause}")
                                )))
                                .children(
                                    e.hint
                                        .map(|hint| div().text_color(palette.ink3).child(hint)),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .id("release-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_1p5()
                    .child(v_flex().gap_0p5().children(rows))
                    .when(self.releases.is_empty() && loading, |d| {
                        d.child(
                            h_flex()
                                .p_3()
                                .gap_2()
                                .text_sm()
                                .text_color(palette.ink3)
                                .child(Spinner::new().xsmall())
                                .child(tr!("Loading the releases…", "Загрузка выпусков…")),
                        )
                    }),
            )
    }

    fn render_release_notes(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let release = self
            .selected_release
            .as_ref()
            .and_then(|t| self.releases.iter().find(|r| &r.tag == t))
            .cloned();
        let card = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke);
        let Some(release) = release else {
            return card
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(palette.ink3)
                .child(tr!("Choose a release on the left", "Выберите выпуск слева"));
        };
        let lang = crate::i18n::lang();
        let key = (release.tag.clone(), lang);
        let notes = self.notes.get(&key).cloned();
        let loading = self.notes_loading.contains(&key);
        let installed = self.installed_version.as_deref() == Some(release.version());
        let can_install =
            release.installable() && !installed && self.update.is_none() && self.install.is_some();
        let older = self
            .installed_version
            .as_deref()
            .is_some_and(|v| releases::compare(release.version(), v).is_lt());
        let version = release.version().to_owned();
        let restorable = self.restorable().filter(|_| installed);
        let page = release.page();

        let state = match &notes {
            Some(Ok(text)) => Some(self.notes_state(&key, text, cx)),
            _ => {
                self.drop_notes_state();
                None
            }
        };
        let find = self.render_notes_find(palette, cx);
        let body: AnyElement = match notes {
            Some(Ok(_)) => div()
                .flex_1()
                .min_h_0()
                .px_5()
                .pb_4()
                .children(state.map(|state| {
                    TextView::new(&state)
                        .scrollable(true)
                        .selectable(true)
                        .size_full()
                }))
                .into_any_element(),
            Some(Err(e)) => div()
                .px_5()
                .text_sm()
                .text_color(palette.bad)
                .child(tr!(
                    format!("The notes could not be loaded: {e}"),
                    format!("Не удалось загрузить заметки: {e}")
                ))
                .into_any_element(),
            None if loading => h_flex()
                .px_5()
                .gap_2()
                .text_sm()
                .text_color(palette.ink3)
                .child(Spinner::new().xsmall())
                .child(tr!("Loading the notes…", "Загрузка заметок…"))
                .into_any_element(),
            None => div().into_any_element(),
        };

        card.child(
            h_flex()
                .relative()
                .flex_wrap()
                .p_5()
                .pb_3()
                .gap_3()
                .items_start()
                .justify_between()
                .child(
                    v_flex()
                        .max_w_full()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(22.))
                                .font_weight(FontWeight::BOLD)
                                .child(format!("Quake Zero {}", release.version())),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(palette.ink3)
                                .child(if release.prerelease {
                                    tr!(
                                        format!("{} · experimental version", release.date()),
                                        format!("{} · экспериментальная версия", release.date())
                                    )
                                } else {
                                    tr!(
                                        format!("{} · stable version", release.date()),
                                        format!("{} · стабильная версия", release.date())
                                    )
                                }),
                        ),
                )
                .child(
                    h_flex()
                        .max_w_full()
                        .flex_wrap()
                        .gap_2()
                        .when(can_install, |d| {
                            d.child(
                                Button::new("install-this")
                                    .when(older, |b| b.outline())
                                    .when(!older, |b| b.primary())
                                    .icon(IconName::Download)
                                    .label(if older {
                                        tr!("Install this older version", "Установить эту (старше)")
                                    } else {
                                        tr!("Install this version", "Установить эту версию")
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.start_update(version.clone(), cx)
                                    })),
                            )
                        })
                        .children(restorable.map(|version| {
                            Button::new("restore-this")
                                .outline()
                                .icon(IconName::Wrench)
                                .label(tr!("Restore…", "Восстановить…"))
                                .tooltip(tr!(
                                    "Installs this version again, when the game's files are damaged or missing",
                                    "Ставит эту версию заново, если файлы игры повреждены или пропали"
                                ))
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    let app = cx.entity().downgrade();
                                    Self::confirm_restore(app, version.clone(), window, cx);
                                }))
                        }))
                        .child(
                            Button::new("find-in-notes")
                                .ghost()
                                .icon(IconName::Search)
                                .selected(find.is_some())
                                .tooltip(tr!(
                                    "Find in the notes (Ctrl+F)",
                                    "Поиск в заметках (Ctrl+F)"
                                ))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_notes_find(window, cx)
                                })),
                        )
                        .child(
                            Button::new("open-release")
                                .ghost()
                                .icon(IconName::ExternalLink)
                                .tooltip(tr!("Open on GitHub", "Открыть на GitHub"))
                                .on_click(move |_, _, cx| cx.open_url(&page)),
                        ),
                )
                // In the free room under the buttons: the notes stay in
                // place, and no match is hidden under the box.
                .children(find.map(|find| {
                    find.absolute()
                        .right_5()
                        .bottom(px(3.))
                        .max_w(relative(0.9))
                        .shadow_md()
                })),
        )
        .when(!release.installable(), |d| {
            d.child(div().px_5().pb_2().text_xs().text_color(palette.ink3).child(tr!(
                "Versions before 4.0 were called ioquakelive and are laid out otherwise: this launcher installs 4.0 and later",
                "Версии до 4.0 назывались ioquakelive и устроены иначе: лаунчер ставит 4.0 и новее"
            )))
        })
        .child(div().mx_5().mb_3().h(px(1.)).bg(palette.stroke))
        .child(body)
    }
}
