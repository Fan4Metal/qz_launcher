//! The sidebar opens folders. A server's context menu edits its membership
//! without changing the current tab.

use super::*;
use crate::settings::Page;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::tooltip::Tooltip;
use std::cell::Cell;
use std::rc::Rc;

pub(super) fn folder_menu(
    mut menu: PopupMenu,
    weak: &WeakEntity<QzApp>,
    addr: SocketAddrV4,
    cx: &App,
) -> PopupMenu {
    let Some(app) = weak.upgrade() else {
        return menu;
    };
    let prefs = &app.read(cx).prefs;
    menu = menu.scrollable(true).max_h(sc(380.));
    for (i, folder) in prefs.server_folders.iter().enumerate() {
        let app = weak.clone();
        menu = menu.item(
            PopupMenuItem::new(format!("{}  ·  {}", folder.name, folder.servers.len()))
                .checked(folder.servers.contains(&addr))
                .on_click(move |_, _, cx| {
                    app.update(cx, |this, cx| this.toggle_folder_server(i, addr, cx))
                        .ok();
                }),
        );
    }
    if !prefs.server_folders.is_empty() {
        menu = menu.separator();
    }
    let create = weak.clone();
    menu.item(
        PopupMenuItem::new(tr!("New folder…", "Новая папка…"))
            .icon(IconName::Plus)
            .on_click(move |_, window, cx| {
                create
                    .update(cx, |this, cx| {
                        this.edit_folder(None, Some(addr), window, cx)
                    })
                    .ok();
            }),
    )
}

fn folder_actions(
    i: usize,
    weak: WeakEntity<QzApp>,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + Clone {
    move |menu, _, _| {
        let rename = weak.clone();
        let delete = weak.clone();
        menu.item(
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
        )
    }
}

impl QzApp {
    fn open_server_folder(&mut self, i: usize, cx: &mut Context<Self>) {
        self.folder_scroll.scroll_to_item(i);
        self.set_page(Page::Servers, cx);
        self.set_tab(ServerTab::Folder(i), cx);
    }

    pub(crate) fn render_server_folders(
        &self,
        servers_visible: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let folders = &self.prefs.server_folders;
        let open = self.prefs.server_folders_open;
        let active = match self.prefs.active_server_tab() {
            ServerTab::Folder(i) if servers_visible => Some(i),
            _ => None,
        };
        let collapsed = active.filter(|_| !open);
        let title = collapsed
            .map(|i| folders[i].name.clone())
            .unwrap_or_else(|| tr!("Folders", "Папки").to_owned());
        let icon = if folders.is_empty() {
            IconName::Folder
        } else if open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        let heading = h_flex()
            .id("server-folders-heading")
            .h(sc(30.))
            .pl_2()
            .pr_1()
            .gap_1p5()
            .rounded(px(7.))
            .cursor_pointer()
            .text_sm()
            .text_color(palette.ink2)
            .when(collapsed.is_some(), |d| {
                d.text_color(palette.accent)
                    .bg(palette.tint(palette.accent))
            })
            .hover(|d| d.bg(palette.hover))
            .child(Icon::new(icon).size(sc(14.)))
            .child(div().flex_1().min_w_0().truncate().child(title.clone()))
            .child(
                Button::new("add-server-folder")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Plus)
                    .tooltip(tr!("New folder…", "Новая папка…"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.edit_folder(None, None, window, cx);
                    })),
            )
            .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.prefs.server_folders.is_empty() {
                    this.edit_folder(None, None, window, cx);
                } else {
                    if let Some(i) = collapsed {
                        this.folder_scroll.scroll_to_item(i);
                    }
                    this.prefs.server_folders_open = !this.prefs.server_folders_open;
                    this.prefs.save();
                    cx.notify();
                }
            }));

        v_flex()
            .ml_5()
            .child(heading)
            .when(open && !folders.is_empty(), |d| {
                d.child(
                    v_flex()
                        .id("server-folders")
                        .max_h(sc(128.))
                        .overflow_y_scroll()
                        .track_scroll(&self.folder_scroll)
                        .children(
                            (0..folders.len())
                                .map(|i| self.server_folder_row(i, active == Some(i), palette, cx)),
                        ),
                )
            })
    }

    fn server_folder_row(
        &self,
        i: usize,
        selected: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let folder = &self.prefs.server_folders[i];
        let menu = folder_actions(i, cx.entity().downgrade());
        let name = folder.name.clone();
        let group = SharedString::from(format!("server-folder-{i}"));
        h_flex()
            .id(("server-folder", i))
            .group(group.clone())
            .flex_none()
            .h(sc(32.))
            .pl_4()
            .pr_1()
            .gap_1p5()
            .rounded(px(7.))
            .cursor_pointer()
            .text_sm()
            .text_color(palette.ink2)
            .when(selected, |d| {
                d.bg(palette.tint(palette.accent))
                    .text_color(palette.accent)
            })
            .hover(|d| d.bg(palette.hover))
            .child(
                Icon::new(if selected {
                    IconName::FolderOpen
                } else {
                    IconName::Folder
                })
                .size(sc(14.)),
            )
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .child(div().text_xs().child(folder.servers.len().to_string()))
            .child(
                div().invisible().group_hover(group, |d| d.visible()).child(
                    Button::new(("folder-actions", i))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Ellipsis)
                        .dropdown_menu_with_anchor(Anchor::TopRight, menu.clone()),
                ),
            )
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.open_server_folder(i, cx)))
            .context_menu(menu)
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
                        if index.is_some() {
                            this.prefs.save();
                            cx.notify();
                        } else if let Some(addr) = addr {
                            this.toggle_folder_server(i, addr, cx);
                        } else {
                            this.prefs.server_folders_open = true;
                            this.open_server_folder(i, cx);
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
