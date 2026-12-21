//! The toolbar selects a folder. The same list in a server's context menu
//! edits its membership without changing the current tab.

use super::*;
use gpui_kit::component::button::ButtonVariant;
use std::cell::Cell;
use std::rc::Rc;

pub(super) fn folder_menu(
    mut menu: PopupMenu,
    weak: &WeakEntity<QzApp>,
    addr: Option<SocketAddrV4>,
    cx: &App,
) -> PopupMenu {
    let Some(app) = weak.upgrade() else {
        return menu;
    };
    let prefs = &app.read(cx).prefs;
    let tab = prefs.active_server_tab();
    menu = menu.scrollable(true).max_h(sc(380.));
    for (i, folder) in prefs.server_folders.iter().enumerate() {
        let target = ServerTab::Folder(i);
        let checked = match addr {
            Some(addr) => folder.servers.contains(&addr),
            None => tab == target,
        };
        let app = weak.clone();
        menu = menu.item(
            PopupMenuItem::new(format!("{}  ·  {}", folder.name, folder.servers.len()))
                .checked(checked)
                .on_click(move |_, _, cx| {
                    app.update(cx, |this, cx| match addr {
                        Some(addr) => this.toggle_folder_server(i, addr, cx),
                        None => this.set_tab(target, cx),
                    })
                    .ok();
                }),
        );
    }
    if !prefs.server_folders.is_empty() {
        menu = menu.separator();
    }
    let create = weak.clone();
    menu = menu.item(
        PopupMenuItem::new(tr!("New folder…", "Новая папка…"))
            .icon(IconName::Plus)
            .on_click(move |_, window, cx| {
                create
                    .update(cx, |this, cx| this.edit_folder(None, addr, window, cx))
                    .ok();
            }),
    );
    if let (None, ServerTab::Folder(i)) = (addr, tab) {
        let rename = weak.clone();
        let delete = weak.clone();
        menu = menu
            .item(
                PopupMenuItem::new(tr!("Rename folder…", "Переименовать папку…")).on_click(
                    move |_, window, cx| {
                        rename
                            .update(cx, |this, cx| this.edit_folder(Some(i), None, window, cx))
                            .ok();
                    },
                ),
            )
            .item(
                PopupMenuItem::new(tr!("Delete folder…", "Удалить папку…")).on_click(
                    move |_, window, cx| {
                        delete
                            .update(cx, |this, cx| this.confirm_delete_folder(i, window, cx))
                            .ok();
                    },
                ),
            );
    }
    menu
}

impl QzApp {
    pub(super) fn folder_button(
        &self,
        tab: ServerTab,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let weak = cx.entity().downgrade();
        let button = Button::new("tab-folders").small().icon(IconName::Folder);
        let button = if let ServerTab::Folder(i) = tab {
            let folder = &self.prefs.server_folders[i];
            button
                .primary()
                .dropdown_caret(true)
                .child(div().max_w(sc(128.)).truncate().child(folder.name.clone()))
                .child(folder.servers.len().to_string())
                .tooltip(folder.name.clone())
        } else {
            button
                .ghost()
                .when(!self.servers_compact, |b| {
                    b.label(tr!("Folders", "Папки")).dropdown_caret(true)
                })
                .tooltip(tr!("Server folders", "Папки серверов"))
        };
        button.dropdown_menu(move |menu, _, cx| folder_menu(menu, &weak, None, cx))
    }

    fn toggle_folder_server(&mut self, i: usize, addr: SocketAddrV4, cx: &mut Context<Self>) {
        let folder = &mut self.prefs.server_folders[i];
        let added = folder.toggle(addr);
        let name = &folder.name;
        let message = if added {
            tr!(
                format!("Added to “{name}”"),
                format!("Сервер добавлен в «{name}»")
            )
        } else {
            tr!(
                format!("Removed from “{name}”"),
                format!("Сервер убран из «{name}»")
            )
        };
        self.notify_info(message);
        self.prefs.save();
        self.rebuild_servers();
        cx.notify();
    }

    fn edit_folder(
        &self,
        index: Option<usize>,
        addr: Option<SocketAddrV4>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = index
            .map(|i| self.prefs.server_folders[i].name.clone())
            .unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(name)
                .placeholder(tr!("Folder name", "Название папки"))
        });
        let field = input.clone();
        let weak = cx.entity().downgrade();
        let error = Rc::new(Cell::new(None));
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let (field, weak, error) = (field.clone(), weak.clone(), error.clone());
            let palette = Palette::get(cx);
            alert
                .width(sc(380.))
                .title(if index.is_some() {
                    tr!("Rename folder", "Переименовать папку")
                } else {
                    tr!("New folder", "Новая папка")
                })
                .child(
                    v_flex()
                        .gap_2()
                        .when_some(addr, |d, addr| {
                            d.child(div().text_sm().text_color(palette.ink2).child(tr!(
                                format!("Add {addr} to this folder"),
                                format!("Добавить в папку сервер {addr}")
                            )))
                        })
                        .child(Input::new(&field))
                        .when_some(error.get(), |d, message: &'static str| {
                            d.child(div().text_sm().text_color(palette.bad).child(message))
                        }),
                )
                .confirm()
                .show_cancel(true)
                .ok_text(if index.is_some() {
                    tr!("Save", "Сохранить")
                } else {
                    tr!("Create", "Создать")
                })
                .cancel_text(tr!("Cancel", "Отмена"))
                .on_ok(move |_, window, cx| {
                    let name = field.read(cx).value();
                    let result = weak.update(cx, |this, cx| {
                        let i = this.prefs.name_server_folder(index, &name)?;
                        if let Some(addr) = addr {
                            this.toggle_folder_server(i, addr, cx);
                        } else {
                            this.set_tab(ServerTab::Folder(i), cx);
                        }
                        Ok::<_, &'static str>(())
                    });
                    if let Ok(Err(message)) = result {
                        error.set(Some(message));
                        field.update(cx, |input, cx| input.focus(window, cx));
                        window.refresh();
                        return false;
                    }
                    true
                })
        });
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn confirm_delete_folder(&self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.prefs.server_folders[i].name.clone();
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .title(tr!(
                    format!("Delete “{name}”?"),
                    format!("Удалить папку «{name}»?")
                ))
                .description(tr!(
                    "Servers will stay in other folders, Favourites and My servers.",
                    "Серверы останутся в других папках, в «Избранном» и в «Моих серверах»."
                ))
                .confirm()
                .show_cancel(true)
                .ok_text(tr!("Delete", "Удалить"))
                .cancel_text(tr!("Cancel", "Отмена"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    weak.update(cx, |this, cx| {
                        this.prefs.delete_server_folder(i);
                        this.prefs.save();
                        this.rebuild_servers();
                        cx.notify();
                    })
                    .ok();
                    true
                })
        });
    }
}
