//! The sidebar opens folders. A server's context menu edits its membership
//! without changing the current tab.

use super::*;
use crate::settings::Page;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::tooltip::Tooltip;
use std::cell::Cell;
use std::rc::Rc;

enum FolderEdit {
    CreateFor(SocketAddrV4),
    Rename(usize),
}

#[derive(Clone)]
struct FolderDrag {
    folder: usize,
    addr: SocketAddrV4,
    row: usize,
    label: String,
}

impl Render for FolderDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        h_flex()
            .h(sc(ROW_HEIGHT))
            .max_w(sc(320.))
            .px_3()
            .gap_2()
            .bg(palette.layer_strong)
            .rounded(px(7.))
            .shadow_md()
            .border_1()
            .border_color(palette.accent)
            .text_color(palette.ink)
            .text_sm()
            .cursor(CursorStyle::ClosedHand)
            .child(Icon::new(IconName::GripVertical).size(sc(14.)))
            .child(div().truncate().child(self.label.clone()))
    }
}

/// The grip and the drag of a row in manual order. Under a column sort only
/// the grip's room is kept, so the cells stay in line with the header.
pub(super) fn drag_row(
    row_div: Stateful<Div>,
    folder: usize,
    manual: bool,
    row: usize,
    server: &Server,
    palette: &Palette,
    cx: &Context<QzApp>,
) -> Stateful<Div> {
    if !manual {
        return row_div.child(div().w(sc(16.)).flex_none());
    }
    let addr = server.addr;
    let label = server.plain_name();
    let accent = palette.accent;
    row_div
        .child(
            h_flex()
                .id(("folder-grip", row))
                .w(sc(16.))
                .flex_none()
                .justify_center()
                .text_color(palette.ink3)
                .cursor(CursorStyle::OpenHand)
                .tooltip(|window, cx| {
                    Tooltip::new(tr!("Drag to reorder", "Перетащите для изменения порядка"))
                        .build(window, cx)
                })
                .child(Icon::new(IconName::GripVertical).size(sc(14.))),
        )
        .on_drag(
            FolderDrag {
                folder,
                row,
                addr,
                label: if label.is_empty() {
                    addr.to_string()
                } else {
                    label
                },
            },
            |drag, _, _, cx| cx.new(|_| drag.clone()),
        )
        .drag_over::<FolderDrag>(move |style, drag, _, _| {
            if drag.folder != folder || drag.addr == addr {
                return style;
            }
            let style = style.border_color(accent);
            if drag.row < row {
                style.border_b_2()
            } else {
                style.border_t_2()
            }
        })
        .on_drop(cx.listener(move |this, drag: &FolderDrag, _, cx| {
            if drag.folder == folder {
                this.move_folder_server(folder, drag.addr, addr, cx);
            }
        }))
}

pub(super) fn folder_menu(
    mut menu: PopupMenu,
    weak: &WeakEntity<QzApp>,
    addr: SocketAddrV4,
    cx: &App,
) -> PopupMenu {
    let Some(app) = weak.upgrade() else {
        return menu;
    };
    let this = app.read(cx);
    let prefs = &this.prefs;
    menu = menu.scrollable(true).max_h(sc(380.));
    if let ServerTab::Folder(i) = prefs.active_server_tab()
        && prefs.server_sort().is_none()
        && let Some(row) = this
            .shown
            .iter()
            .position(|&ix| this.servers[ix].addr == addr)
    {
        for (target, icon, label) in [
            (
                row.checked_sub(1),
                IconName::ArrowUp,
                tr!("Move up", "Переместить выше"),
            ),
            (
                Some(row + 1),
                IconName::ArrowDown,
                tr!("Move down", "Переместить ниже"),
            ),
        ] {
            let Some(&ix) = target.and_then(|n| this.shown.get(n)) else {
                continue;
            };
            let to = this.servers[ix].addr;
            let app = weak.clone();
            menu = menu.item(
                PopupMenuItem::new(label)
                    .icon(icon)
                    .on_click(move |_, _, cx| {
                        app.update(cx, |this, cx| this.move_folder_server(i, addr, to, cx))
                            .ok();
                    }),
            );
        }
        if this.shown.len() > 1 {
            menu = menu.separator();
        }
    }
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
                        this.edit_folder(FolderEdit::CreateFor(addr), window, cx)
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
                        .update(cx, |this, cx| {
                            this.edit_folder(FolderEdit::Rename(i), window, cx)
                        })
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
    fn move_folder_server(
        &mut self,
        i: usize,
        from: SocketAddrV4,
        to: SocketAddrV4,
        cx: &mut Context<Self>,
    ) {
        if self.prefs.active_server_tab() != ServerTab::Folder(i) {
            return;
        }
        let visible = self.shown.iter().map(|&ix| self.servers[ix].addr).collect();
        if self.prefs.server_folders[i].move_server(visible, from, to) {
            self.prefs.save();
            self.rebuild_servers();
            if let Some(row) = self
                .shown
                .iter()
                .position(|&ix| self.servers[ix].addr == from)
            {
                self.server_scroll
                    .scroll_to_item(row, ScrollStrategy::Nearest);
            }
            cx.notify();
        }
    }

    fn open_server_folder(&mut self, i: usize, cx: &mut Context<Self>) {
        self.folder_scroll.scroll_to_item(i);
        self.set_page(Page::Servers, cx);
        self.set_tab(ServerTab::Folder(i), cx);
    }

    pub(crate) fn server_folders_toggle(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let open = self.prefs.server_folders_open;
        Button::new("server-folders-toggle")
            .ghost()
            .small()
            .icon(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .tooltip(if open {
                tr!("Collapse folders", "Свернуть папки")
            } else {
                tr!("Expand folders", "Развернуть папки")
            })
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.prefs.server_folders_open = !this.prefs.server_folders_open;
                if this.prefs.server_folders_open
                    && let ServerTab::Folder(i) = this.prefs.active_server_tab()
                {
                    this.folder_scroll.scroll_to_item(i);
                }
                this.prefs.save();
                cx.notify();
            }))
    }

    pub(crate) fn render_server_folders(
        &self,
        servers_visible: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let tab = self.prefs.active_server_tab();
        v_flex()
            .id("server-folders")
            .ml_5()
            .max_h(sc(128.))
            .overflow_y_scroll()
            .track_scroll(&self.folder_scroll)
            .children((0..self.prefs.server_folders.len()).map(|i| {
                self.server_folder_row(
                    i,
                    servers_visible && tab == ServerTab::Folder(i),
                    palette,
                    cx,
                )
            }))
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

    fn edit_folder(&self, edit: FolderEdit, window: &mut Window, cx: &mut Context<Self>) {
        let (index, addr) = match edit {
            FolderEdit::CreateFor(addr) => (None, Some(addr)),
            FolderEdit::Rename(i) => (Some(i), None),
        };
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
                            this.prefs.save();
                            cx.notify();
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
