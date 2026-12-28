//! The player's own servers on the Servers page and their RCON consoles: a
//! small one, folded or not, at the foot of the server's card, and a large
//! one in place of the list. Both show the same session (`rcon/`), one at a
//! time, so they share the command line.
//!
//! Lines are shown whole, one list item each, and wrapped by GPUI's text
//! layout; the list lays out only the items in sight and stays at the bottom
//! while it is there. A drag selects across lines (the rows painted in the
//! last frame are kept with their text layouts, for the hit test) and Ctrl+C
//! copies, as in a terminal.

mod bans;
mod favorites;
mod search;

use std::cell::RefCell;
use std::net::SocketAddrV4;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{
    Copy as InputCopy, Enter, Escape, IndentInline, Input, InputEvent, InputState, MoveDown, MoveUp,
};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarHandle, ScrollbarMode};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme, Disableable, Selectable, Sizable, WindowExt, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Msg, QzApp, ServerTab};
use crate::my_servers::{self, MyServer};
use crate::rcon::commands::{self, Completion};
use crate::rcon::orders::Order;
use crate::rcon::text::{Line, Player, Tone};
use crate::rcon::{self, Link, OutputOptions, Scrollback, Session};
use crate::server_form::{Saved, ServerForm};
use crate::servers::{Server, strip_colors};
use crate::servers_page::quake_text;
use crate::settings::Page;
use crate::theme::{self, Palette, sc};
use search::Matches;

/// The height of the card's console, at 14 px (see `theme::sc`).
const MINI_HEIGHT: f32 = 190.;
/// Its text against the large console's: the card is narrow, and smaller
/// text wraps less.
const MINI_FONT: f32 = 0.8;

/// Room for the floating search box above a revealed result.
const FIND_CLEARANCE: f32 = 48.;
/// A row of the consoles under the navigation, and how many show before
/// they scroll; the half one tells that there are more.
const SIDE_ROW: f32 = 32.;
const SIDE_ROWS: f32 = 5.5;

/// Check character advances instead of guessing fixed pitch from family names.
pub(crate) fn is_console_font(name: &str, cx: &App) -> bool {
    let text = cx.text_system();
    let id = text.resolve_font(&font(name.to_owned()));
    let size = px(16.);
    let Ok(width) = text.ch_advance(id, size) else {
        return false;
    };
    width > px(0.)
        && ['i', 'W', ' ', ':', '@'].into_iter().all(|ch| {
            text.advance(id, size, ch)
                .is_ok_and(|advance| advance.width == width)
        })
        // A symbol font can return the same missing glyph for every letter.
        && text.typographic_bounds(id, size, 'i').ok()
            != text.typographic_bounds(id, size, 'W').ok()
}

/// An own server with its connection and console.
pub struct Mine {
    pub config: MyServer,
    session: Session,
    /// Browsing old matches must not pull the monitor away from live output.
    view: View,
    mini: View,
}

impl Mine {
    pub fn is_connected(&self) -> bool {
        self.session.link == Link::Connected
    }

    /// Whether the player only watches, if the server told; `name` as A2S
    /// gives it.
    pub fn is_watching(&self, name: &str) -> Option<bool> {
        self.session.is_watching(strip_colors(name).trim())
    }

    fn new(config: MyServer) -> Self {
        Self {
            config,
            session: Session::default(),
            view: View::new(),
            mini: View::new(),
        }
    }
}

/// What a console's list shows of its scrollback.
struct View {
    list: ListState,
    /// The first line's sequence number and the lines, as last spliced.
    first: u64,
    len: usize,
    /// Sequence number after the last line seen at the bottom of this view.
    seen_end: u64,
}

impl View {
    fn new() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Bottom, px(400.)),
            first: 0,
            len: 0,
            seen_end: 0,
        }
    }

    fn at_end(&self) -> bool {
        self.list
            .is_scrolled_to_end()
            .unwrap_or_else(|| self.list.logical_scroll_top().item_ix == self.list.item_count())
    }

    /// None hides the jump button. Scrolling up through old history first
    /// shows a plain arrow, then counts only lines added since leaving the end.
    fn pending(&mut self) -> Option<usize> {
        let end = self.first + self.len as u64;
        if self.at_end() {
            self.seen_end = end;
            None
        } else {
            Some((end - self.seen_end.max(self.first)) as usize)
        }
    }

    /// Splices the list to the scrollback: lines evicted at the front,
    /// cleared, or added at the end.
    fn sync(&mut self, lines: &Scrollback) {
        let (first, len) = (lines.first_seq(), lines.len());
        if (first, len) == (self.first, self.len) {
            return;
        }
        if self.at_end() || len == 0 {
            self.seen_end = first + len as u64;
        }
        let gone = (first.saturating_sub(self.first)).min(self.len as u64) as usize;
        if gone > 0 {
            self.list.splice(0..gone, 0);
        }
        let kept = self.len - gone;
        if len > kept {
            self.list.splice(kept..kept, len - kept);
        } else if len < kept {
            self.list.reset(len);
        }
        self.first = first;
        self.len = len;
    }
}

/// GPUI counts only measured rows in the pixel range of a ListState.
/// Until every row has been measured, use logical rows for long histories
/// so the thumb can reach the very first line without laying out 10,000 rows.
#[derive(Clone)]
struct OutputScroll {
    list: ListState,
    row: Pixels,
}

impl OutputScroll {
    fn estimated_max(&self) -> Option<Pixels> {
        let max = self.row * self.list.item_count() as f32 - self.viewport_bounds().size.height;
        (max > px(0.) && self.list.is_scrolled_to_end().is_none()).then_some(max)
    }
}

impl ScrollbarHandle for OutputScroll {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.list.viewport_bounds()
    }

    fn content_size(&self) -> Size<Pixels> {
        if let Some(max) = self.estimated_max() {
            let viewport = self.viewport_bounds().size;
            size(viewport.width, viewport.height + max)
        } else {
            self.list.content_size()
        }
    }

    fn offset(&self) -> Point<Pixels> {
        if let Some(max) = self.estimated_max() {
            let top = self.list.logical_scroll_top();
            let y = self.row * top.item_ix as f32 + top.offset_in_item;
            point(px(0.), -y.clamp(px(0.), max))
        } else {
            self.list.offset()
        }
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        if let Some(max) = self.estimated_max() {
            let y = (-offset.y).max(px(0.));
            if y >= max - px(1.) {
                self.list.scroll_to_end();
            } else {
                let item_ix = (y / self.row) as usize;
                self.list.scroll_to(ListOffset {
                    item_ix,
                    offset_in_item: y - self.row * item_ix as f32,
                });
            }
        } else {
            self.list.set_offset(offset);
        }
    }

    fn start_drag(&self) {
        self.list.scrollbar_drag_started();
    }

    fn end_drag(&self) {
        self.list.scrollbar_drag_ended();
    }
}

/// A place in the console: a line's sequence number and a byte in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    seq: u64,
    offset: usize,
}

/// The console's selection; `anchor` where the drag began.
#[derive(Default)]
struct Selection {
    anchor: Option<Spot>,
    head: Option<Spot>,
    dragging: bool,
}

impl Selection {
    fn range(&self) -> Option<(Spot, Spot)> {
        let (a, h) = (self.anchor?, self.head?);
        (a != h).then(|| if a < h { (a, h) } else { (h, a) })
    }

    /// The part of line `seq` (of length `len`) that is selected.
    fn in_line(&self, seq: u64, len: usize) -> Option<Range<usize>> {
        let (start, end) = self.range()?;
        if seq < start.seq || seq > end.seq {
            return None;
        }
        let from = if seq == start.seq { start.offset } else { 0 };
        let to = if seq == end.seq { end.offset } else { len };
        (from < to).then_some(from.min(len)..to.min(len))
    }
}

/// A row painted in the last frame: its line, its bounds and its text.
struct PaintedRow {
    seq: u64,
    bounds: Bounds<Pixels>,
    layout: TextLayout,
}

/// The suggestions of the command line.
#[derive(Default)]
struct Completer {
    completion: Option<Completion>,
    chosen: usize,
}

struct FindBar {
    input: Entity<InputState>,
    _watch: Subscription,
    matches: Matches,
    reveal: bool,
}

pub struct Consoles {
    pub mine: Vec<Mine>,
    /// The chosen server's console is shown large, in place of the list.
    pub full: bool,
    /// What went wrong with the list at start, to be told.
    pub problem: Option<String>,
    next_generation: u64,
    command: Entity<InputState>,
    find: Option<FindBar>,
    completer: Completer,
    selection: Selection,
    painted: Rc<RefCell<Vec<PaintedRow>>>,
    focus: FocusHandle,
    /// Give the command line the focus in the next frame.
    focus_command: bool,
    /// Empty the command line in the next frame (another server).
    reset_command: bool,
    tick: Option<Task<()>>,
    form: Option<(Entity<ServerForm>, Subscription)>,
    /// The message being written to a player (`player_menu.rs`).
    pub message: Option<(Entity<InputState>, Subscription)>,
}

impl Consoles {
    pub fn new(window: &mut Window, cx: &mut Context<QzApp>) -> (Self, Subscription) {
        let command = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr!("Command, Tab completes", "Команда, Tab дополняет"))
        });
        let watch = cx.subscribe(&command, |this: &mut QzApp, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.command_changed(cx);
            }
        });
        let (list, problem) = my_servers::load();
        let consoles = Self {
            mine: list.into_iter().map(Mine::new).collect(),
            full: false,
            problem: problem.map(|e| {
                tr!(
                    format!("The list of your servers could not be read: {e}"),
                    format!("Не удалось прочитать список своих серверов: {e}")
                )
            }),
            next_generation: 0,
            command,
            find: None,
            completer: Completer::default(),
            selection: Selection::default(),
            painted: Rc::default(),
            focus: cx.focus_handle(),
            focus_command: false,
            reset_command: false,
            tick: None,
            form: None,
            message: None,
        };
        (consoles, watch)
    }

    /// Another server's card is shown: what was typed and selected goes.
    pub fn server_changed(&mut self) {
        self.find = None;
        self.selection = Selection::default();
        self.completer = Completer::default();
        self.reset_command = true;
    }

    /// The font has changed.
    pub fn remeasure(&self) {
        for mine in &self.mine {
            mine.view.list.remeasure();
            mine.mini.list.remeasure();
        }
    }

    fn sync_views(&mut self) {
        for mine in &mut self.mine {
            mine.view.sync(&mine.session.console);
        }
    }
}

/// The dot of a connection; it breathes while one is being made.
fn link_dot(id: impl Into<ElementId>, link: &Link, palette: &Palette) -> AnyElement {
    let dot = div()
        .flex_none()
        .size(px(7.))
        .rounded_full()
        .bg(palette.link(link));
    if matches!(link, Link::Connecting { .. } | Link::Lost) {
        dot.with_animation(
            id,
            Animation::new(Duration::from_millis(1400))
                .repeat()
                .with_easing(pulsating_between(0.35, 1.0)),
            |dot, delta| dot.opacity(delta),
        )
        .into_any_element()
    } else {
        dot.into_any_element()
    }
}

fn link_text(link: &Link) -> &'static str {
    match link {
        Link::Offline => tr!("not connected", "не подключена"),
        Link::Connecting { .. } => tr!("connecting…", "подключение…"),
        Link::Connected => tr!("connected", "подключена"),
        Link::Lost => tr!("waiting for the server…", "ждём сервер…"),
        Link::Failed(_) => tr!("failed", "ошибка"),
    }
}

impl QzApp {
    // The list of own servers.

    pub fn my_server(&self, addr: SocketAddrV4) -> Option<&Mine> {
        self.console.mine.iter().find(|m| m.config.addr == addr)
    }

    fn my_server_mut(&mut self, addr: SocketAddrV4) -> Option<&mut Mine> {
        self.console.mine.iter_mut().find(|m| m.config.addr == addr)
    }

    /// The own server whose card is shown.
    pub fn my_selected(&self) -> Option<&Mine> {
        self.my_server(self.selected_server?)
    }

    fn my_selected_mut(&mut self) -> Option<&mut Mine> {
        self.my_server_mut(self.selected_server?)
    }

    /// Rows for the own servers no one listed yet, under their last names.
    pub fn add_my_rows(&mut self) {
        for mine in &self.console.mine {
            let addr = mine.config.addr;
            if !self.servers.iter().any(|s| s.addr == addr) {
                let mut server = Server::placeholder(addr);
                server.name = mine.config.name.clone();
                self.servers.push(server);
            }
        }
    }

    /// Keeps the name an own server answered with.
    pub fn note_my_name(&mut self, addr: SocketAddrV4, name: &str) {
        if let Some(mine) = self.my_server_mut(addr)
            && !name.is_empty()
            && mine.config.name != name
        {
            mine.config.name = name.to_owned();
            self.save_my_servers();
        }
    }

    fn save_my_servers(&mut self) {
        let list = self.console.mine.iter().map(|m| m.config.clone()).collect();
        if let Err(e) = my_servers::save(list) {
            log::error!("cannot save the own servers: {e}");
            self.notify_error(tr!(
                format!("The list of your servers could not be saved: {e}"),
                format!("Не удалось сохранить список своих серверов: {e}")
            ));
        }
    }

    /// The dialog of an own server: the one at `addr` when it is one, else
    /// a new one with that address.
    pub fn open_server_form(
        &mut self,
        addr: Option<SocketAddrV4>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = addr
            .and_then(|a| self.my_server(a))
            .map(|m| m.config.clone());
        let title = if edit.is_some() {
            tr!("Edit the server", "Изменить сервер")
        } else {
            tr!("Add to my servers", "Добавить в мои серверы")
        };
        let form = cx.new(|cx| ServerForm::new(addr, edit, window, cx));
        let saved = cx.subscribe_in(&form, window, |this, _, event: &Saved, window, cx| {
            this.save_form(event, window, cx);
        });
        self.console.form = Some((form.clone(), saved));
        let view = form.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let save = view.clone();
            dialog
                .title(title)
                .width(sc(420.))
                .child(view.clone())
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("form-cancel")
                                .outline()
                                .label(tr!("Cancel", "Отмена"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("form-save")
                                .primary()
                                .label(tr!("Save", "Сохранить"))
                                .on_click(move |_, _, cx| save.update(cx, |f, cx| f.submit(cx))),
                        ),
                )
        });
        form.update(cx, |form, cx| form.focus(window, cx));
    }

    fn save_form(&mut self, saved: &Saved, window: &mut Window, cx: &mut Context<Self>) {
        let mut server = saved.server.clone();
        let addr = server.addr;
        if saved.was != Some(addr) {
            server.name = self
                .servers
                .iter()
                .find(|s| s.addr == addr)
                .map(|s| s.name.clone())
                .unwrap_or_default();
        }
        // The new one takes the place of the one edited, and of another with
        // the same address; their connections end with them.
        let at = self
            .console
            .mine
            .iter()
            .position(|m| Some(m.config.addr) == saved.was || m.config.addr == addr);
        self.console
            .mine
            .retain(|m| Some(m.config.addr) != saved.was && m.config.addr != addr);
        let at = at.unwrap_or(usize::MAX).min(self.console.mine.len());
        self.console.mine.insert(at, Mine::new(server));
        // The new session numbers its lines from 0 again: a selection of the
        // old one would cut them inside a character, which GPUI panics at.
        self.console.server_changed();
        self.console.form = None;
        self.save_my_servers();
        self.add_my_rows();
        window.close_dialog(cx);
        // With its tab hidden the list stays as it is.
        if self.prefs.show_my_servers {
            self.set_tab(ServerTab::Mine, cx);
        } else {
            self.rebuild_servers();
        }
        self.select_server(addr, cx);
    }

    fn ask_remove_mine(&mut self, addr: SocketAddrV4, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .title(tr!(
                    format!("Remove {addr} from your servers?"),
                    format!("Убрать {addr} из своих серверов?")
                ))
                .description(tr!(
                    "The launcher forgets its RCON password; the server itself is not touched.",
                    "Лаунчер забудет его RCON-пароль; сам сервер это не затронет."
                ))
                .confirm()
                .show_cancel(true)
                .ok_text(tr!("Remove", "Убрать"))
                .cancel_text(tr!("Cancel", "Отмена"))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    weak.update(cx, |app, cx| {
                        app.console.mine.retain(|m| m.config.addr != addr);
                        app.console.full = false;
                        app.console.find = None;
                        app.save_my_servers();
                        app.rebuild_servers();
                        cx.notify();
                    })
                    .ok();
                    true
                })
        });
    }

    // The connections.

    fn output_options(&self) -> OutputOptions {
        OutputOptions {
            hide_echo: self.prefs.console_hide_echo,
            clean: self.prefs.console_clean,
        }
    }

    /// Takes an event of an RCON client; `run_console_ticks` follows the
    /// batch.
    pub fn take_rcon(&mut self, addr: SocketAddrV4, generation: u64, event: rcon::Event) {
        let options = self.output_options();
        if let Some(mine) = self.my_server_mut(addr)
            && mine.session.generation() == Some(generation)
        {
            mine.session.apply(event, options, Instant::now());
        }
    }

    /// Gives `order` to the player called `name` there, connecting first if
    /// need be.
    pub fn order_player(
        &mut self,
        addr: SocketAddrV4,
        name: String,
        order: Order,
        cx: &mut Context<Self>,
    ) {
        // Show the plugin's reply even when the mini console is folded.
        let check = order == Order::CheckSilence;
        if check && !self.console.full && !self.prefs.mini_console {
            self.open_console(addr, cx);
        } else {
            self.rcon_connect(addr, cx);
        }
        let full = self.console.full;
        if let Some(mine) = self.my_server_mut(addr) {
            if check {
                let view = if full { &mine.view } else { &mine.mini };
                view.list.scroll_to_end();
            }
            mine.session.order(name, order, Instant::now());
        }
        self.run_console_ticks(cx);
    }

    /// Asks an own server again who is playing and who watches, when its
    /// console is connected.
    pub fn look_at_players(&mut self, addr: SocketAddrV4, cx: &mut Context<Self>) {
        if let Some(mine) = self.my_server_mut(addr) {
            mine.session.look_at_players(Instant::now());
            self.run_console_ticks(cx);
        }
    }

    /// Ends the quiet times after connecting that are over, carries out the
    /// orders whose list has come, waking when the next of these is due, and
    /// brings the lists in step with their lines.
    pub fn run_console_ticks(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let options = self.output_options();
        let next = self
            .console
            .mine
            .iter_mut()
            .filter_map(|m| m.session.tick(now, options))
            .min();
        let outcomes: Vec<_> = self
            .console
            .mine
            .iter_mut()
            .flat_map(|m| {
                let addr = m.config.addr;
                m.session
                    .take_outcomes()
                    .into_iter()
                    .map(move |o| (addr, o))
            })
            .collect();
        for (addr, outcome) in outcomes {
            self.report_order(addr, outcome, cx);
        }
        self.console.sync_views();
        self.console.tick = next.map(|at| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(at.saturating_duration_since(Instant::now()))
                    .await;
                this.update(cx, |app, cx| {
                    app.run_console_ticks(cx);
                    cx.notify();
                })
                .ok();
            })
        });
    }

    pub fn rcon_connect(&mut self, addr: SocketAddrV4, cx: &mut Context<Self>) {
        let generation = self.console.next_generation;
        self.console.next_generation += 1;
        let tx = self.tx.clone();
        let sink: rcon::Sink = Arc::new(move |event| {
            let _ = tx.try_send(Msg::Rcon(addr, generation, event));
        });
        let Some(mine) = self.my_server_mut(addr) else {
            return;
        };
        if !mine.session.link.is_active() {
            mine.session.connect(
                addr.ip().to_string(),
                mine.config.rcon_port,
                mine.config.rcon_password.clone(),
                sink,
                generation,
            );
            self.console.sync_views();
        }
        cx.notify();
    }

    fn rcon_disconnect(&mut self, addr: SocketAddrV4, cx: &mut Context<Self>) {
        if let Some(mine) = self.my_server_mut(addr) {
            mine.session.disconnect();
        }
        self.console.sync_views();
        cx.notify();
    }

    /// The large console of an own server, connected if it was not.
    pub(crate) fn open_console(&mut self, addr: SocketAddrV4, cx: &mut Context<Self>) {
        self.prefs.page = Page::Servers;
        if self.selected_server != Some(addr) {
            self.select_server(addr, cx);
        }
        self.console.full = true;
        self.console.focus_command = true;
        self.rcon_connect(addr, cx);
    }

    pub(crate) fn close_console(&mut self, cx: &mut Context<Self>) {
        self.console.find = None;
        self.console.full = false;
        cx.notify();
    }

    pub(crate) fn set_console_card(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.prefs.console_server_card = visible;
        self.prefs.save();
        cx.notify();
    }

    fn set_mini_console(&mut self, open: bool, cx: &mut Context<Self>) {
        self.prefs.mini_console = open;
        self.prefs.save();
        self.console.focus_command = open;
        cx.notify();
    }

    pub fn clear_console(&mut self, cx: &mut Context<Self>) {
        if let Some(mine) = self.my_selected_mut() {
            mine.session.console.clear();
        }
        self.console.selection = Selection::default();
        self.console.sync_views();
        cx.notify();
    }

    fn save_console_log(&self, addr: SocketAddrV4, cx: &mut Context<Self>) {
        let Some(mine) = self.my_server(addr) else {
            return;
        };
        if mine.session.console.is_empty() {
            return;
        }
        // The server can keep sending lines while the save dialog is open.
        let text = mine.session.console.log_text(self.prefs.console_timestamps);
        let date = crate::files::local_time_seconds(std::time::SystemTime::now())
            .replace(' ', "_")
            .replace(':', "-");
        let name = format!("rcon_{}_{}_{date}.txt", addr.ip(), addr.port());
        let dialog = cx.prompt_for_new_path(std::path::Path::new(""), Some(&name));
        cx.spawn(async move |this, cx| {
            let result = match dialog.await {
                Ok(Ok(None)) => return,
                Ok(Ok(Some(path))) => smol::fs::write(path, text)
                    .await
                    .map_err(anyhow::Error::from),
                Ok(Err(err)) => Err(err),
                Err(err) => Err(err.into()),
            };
            this.update(cx, |app, cx| {
                match result {
                    Ok(()) => app.notify_info(tr!("RCON log saved", "Журнал RCON сохранён")),
                    Err(err) => app.notify_error(tr!(
                        format!("Could not save the RCON log: {err}"),
                        format!("Не удалось сохранить журнал RCON: {err}")
                    )),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // Find in the large console. Its input never shares the command history.
    pub(crate) fn open_console_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bar = self.console.find.get_or_insert_with(|| {
            let input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(tr!("Find in console", "Поиск в консоли"))
            });
            let watch = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(bar) = &mut this.console.find
                {
                    bar.matches = Matches::new(&input.read(cx).value());
                    bar.reveal = true;
                    cx.notify();
                }
            });
            FindBar {
                input,
                _watch: watch,
                matches: Matches::default(),
                reveal: false,
            }
        });
        bar.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    fn close_find(&mut self, cx: &mut Context<Self>) {
        self.console.find = None;
        self.console.focus_command = true;
        cx.notify();
    }

    fn step_find(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(bar) = &mut self.console.find {
            bar.matches.step(back);
            bar.reveal = true;
            bar.input.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
        }
    }

    fn render_find(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let bar = self.console.find.as_mut()?;
        let mine = self
            .console
            .mine
            .iter()
            .find(|m| Some(m.config.addr) == self.selected_server)?;
        let lines = &mine.session.console;
        bar.matches.sync(lines);
        let (index, total) = bar.matches.counter();
        if bar.reveal
            && let Some(hit) = bar.matches.current()
        {
            bar.reveal = false;
            let list = &mine.view.list;
            let ix = (hit.seq - lines.first_seq()) as usize;
            list.scroll_to(ListOffset {
                item_ix: ix,
                offset_in_item: px(0.),
            });
            // Once GPUI has measured the nearby rows, show some context
            // above the hit and keep it clear of the floating search box.
            cx.on_next_frame(window, |this, _, cx| {
                let Some(hit) = this.console.find.as_ref().and_then(|b| b.matches.current()) else {
                    return;
                };
                let Some(mine) = this.my_selected() else {
                    return;
                };
                let rows = this.console.painted.borrow();
                let Some(row) = rows.iter().find(|r| r.seq == hit.seq) else {
                    return;
                };
                let list = &mine.view.list;
                let viewport = list.viewport_bounds();
                let Some(pos) = row.layout.position_for_index(hit.range.start) else {
                    return;
                };
                let y = pos.y - viewport.top();
                if y < sc(FIND_CLEARANCE) || y + row.layout.line_height() > viewport.size.height {
                    list.scroll_by(y - viewport.size.height * 0.35);
                    cx.notify();
                }
            });
        }
        let searching = !bar.input.read(cx).value().is_empty();
        Some(
            h_flex()
                .id("console-find-popup")
                .absolute()
                .top_1p5()
                .right_4()
                .w(sc(300.))
                .p_1p5()
                .gap_0p5()
                .rounded(px(7.))
                .bg(cx.theme().popover)
                .border_1()
                .border_color(cx.theme().border)
                .shadow_lg()
                .occlude()
                .capture_action(cx.listener(|this, action: &Enter, window, cx| {
                    this.step_find(action.shift, window, cx);
                    cx.stop_propagation();
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&bar.input).small().cleanable(true)),
                )
                .when(searching, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .px_1()
                            .text_xs()
                            .text_color(if total == 0 {
                                palette.bad
                            } else {
                                palette.ink2
                            })
                            .child(format!("{index}/{total}")),
                    )
                })
                .child(
                    Button::new("find-prev")
                        .xsmall()
                        .ghost()
                        .icon(IconName::ChevronUp)
                        .tooltip(tr!("Previous (Shift+Enter)", "Предыдущее (Shift+Enter)"))
                        .disabled(total == 0)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.step_find(true, window, cx)),
                        ),
                )
                .child(
                    Button::new("find-next")
                        .xsmall()
                        .ghost()
                        .icon(IconName::ChevronDown)
                        .tooltip(tr!("Next (Enter)", "Следующее (Enter)"))
                        .disabled(total == 0)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.step_find(false, window, cx)),
                        ),
                )
                .child(
                    Button::new("find-close")
                        .xsmall()
                        .ghost()
                        .icon(IconName::X)
                        .tooltip(tr!("Close search (Esc)", "Закрыть поиск (Esc)"))
                        .on_click(cx.listener(|this, _, _, cx| this.close_find(cx))),
                )
                .into_any_element(),
        )
    }

    // The output.

    fn console_text_size(&self) -> Pixels {
        let size = px(self.prefs.console_font_size as f32);
        if self.console.full {
            size
        } else {
            (size * MINI_FONT).round()
        }
    }

    fn console_row_height(&self) -> Pixels {
        (self.console_text_size() * 1.4).round()
    }

    fn command_height(&self) -> Pixels {
        sc(34.).max(self.console_row_height() + px(10.))
    }

    /// One line of the console: coloured runs, the selection behind them.
    fn render_console_row(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let size = self.console_text_size();
        let font = Font {
            // The Windows fonts for CJK names and symbols.
            fallbacks: Some(FontFallbacks::from_fonts(vec![
                "Microsoft YaHei UI".into(),
                "Malgun Gothic".into(),
                "Segoe UI Symbol".into(),
                "Segoe UI Emoji".into(),
            ])),
            ..font(self.prefs.console_font.clone())
        };
        let line_height = self.console_row_height();
        let found = self.my_selected().and_then(|m| {
            let lines = &m.session.console;
            let time = if self.console.full && self.prefs.console_timestamps {
                lines.timestamp(ix)
            } else {
                None
            };
            Some((lines.first_seq() + ix as u64, lines.line(ix)?, time))
        });
        let Some((seq, line, time)) = found else {
            return div().h(line_height).into_any_element();
        };
        let selected = self.console.selection.in_line(seq, line.text.len());
        let (palette, selection) = (Palette::console(cx), theme::console_selection(cx));
        let hits = self
            .console
            .find
            .iter()
            .flat_map(|bar| bar.matches.in_line(seq));
        let runs = cut_runs(line, selected.as_ref(), hits)
            .into_iter()
            .map(|(len, tone, mark)| TextRun {
                len,
                font: font.clone(),
                color: match mark {
                    Mark::Current => rgb(0x17130a).into(),
                    Mark::Match => rgb(0xffedb5).into(),
                    _ => theme::tone_color(tone, &palette),
                },
                background_color: match mark {
                    Mark::Selected => Some(selection),
                    Mark::Current => Some(rgb(0xffcf61).into()),
                    Mark::Match => Some(rgb(0x67501e).into()),
                    Mark::None => None,
                },
                underline: None,
                strikethrough: None,
            })
            .collect();
        let styled = StyledText::new(SharedString::from(line.text.clone())).with_runs(runs);
        let layout = styled.layout().clone();
        let painted = self.console.painted.clone();
        div()
            .relative()
            .w_full()
            .min_h(line_height)
            .text_size(size)
            .line_height(line_height)
            .when_some(time, |row, time| {
                // A fixed gutter keeps wrapped text aligned and the text
                // layout's byte offsets independent of the clock.
                let clock_size = (size * 0.9).round();
                let text = cx.text_system();
                let digit = text
                    .ch_advance(text.resolve_font(&font), clock_size)
                    .unwrap_or(clock_size * 0.6);
                row.pl(digit * 9.).child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .font_family(font.family.clone())
                        .text_size(clock_size)
                        .line_height(line_height)
                        .text_color(palette.ink3)
                        .child(time),
                )
            })
            .child(styled)
            .child(
                // `TextLayout::bounds` panics before its prepaint: the row's
                // bounds are taken here.
                canvas(
                    move |bounds, _, _| {
                        painted.borrow_mut().push(PaintedRow {
                            seq,
                            bounds,
                            layout,
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    /// The spot under the pointer: the row it is on, or the nearest row.
    fn console_spot(&self, position: Point<Pixels>) -> Option<Spot> {
        let rows = self.console.painted.borrow();
        let distance = |r: &PaintedRow| {
            if position.y < r.bounds.top() {
                r.bounds.top() - position.y
            } else if position.y > r.bounds.bottom() {
                position.y - r.bounds.bottom()
            } else {
                px(0.)
            }
        };
        let row = rows.iter().min_by(|a, b| {
            distance(a)
                .partial_cmp(&distance(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        let offset = if position.y < row.bounds.top() {
            0
        } else if position.y > row.bounds.bottom() {
            row.layout.len()
        } else {
            match row.layout.index_for_position(position) {
                Ok(i) | Err(i) => i,
            }
        };
        Some(Spot {
            seq: row.seq,
            offset,
        })
    }

    fn console_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.console.focus, cx);
        let spot = self.console_spot(event.position);
        let mut selection = Selection {
            anchor: spot,
            head: spot,
            dragging: true,
        };
        if event.click_count >= 2 {
            // A double click selects the line.
            let len = spot.and_then(|spot| {
                let lines = &self.my_selected()?.session.console;
                let ix = spot.seq.checked_sub(lines.first_seq())? as usize;
                Some(lines.line(ix)?.text.len())
            });
            if let (Some(spot), Some(len)) = (spot, len) {
                selection.anchor = Some(Spot { offset: 0, ..spot });
                selection.head = Some(Spot {
                    offset: len,
                    ..spot
                });
            }
            selection.dragging = false;
        }
        self.console.selection = selection;
        cx.notify();
    }

    fn console_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.console.selection.dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.console.selection.dragging = false;
            return;
        }
        let spot = self.console_spot(event.position);
        if spot.is_some() && spot != self.console.selection.head {
            self.console.selection.head = spot;
            cx.notify();
        }
    }

    /// Copies the selected text, lines joined by line ends; `false` when
    /// nothing is selected.
    fn copy_console(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self
            .my_selected()
            .and_then(|m| selected_text(&self.console.selection, &m.session.console))
            .filter(|t| !t.is_empty());
        let found = text.is_some();
        if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        found
    }

    /// The output of the chosen own server, dark in every theme.
    fn render_output(&mut self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.console.painted.borrow_mut().clear();
        let full = self.console.full;
        // Seen now.
        let mine = self.my_selected_mut()?;
        mine.session.unseen = false;
        let view = if full {
            &mut mine.view
        } else {
            mine.mini.sync(&mine.session.console);
            &mut mine.mini
        };
        let list_state = view.list.clone();
        let pending = if full {
            view.pending()
        } else {
            (list_state.is_scrolled_to_end() == Some(false)).then_some(0)
        };
        let empty = mine.session.console.is_empty();
        // The first few lines have too little preceding text to scroll
        // a result below the popup. Only inset those searches.
        let first = mine.session.console.first_seq();
        let inset = full
            && self
                .console
                .find
                .as_ref()
                .and_then(|bar| bar.matches.current())
                .is_some_and(|hit| hit.seq < first + 3);
        let scroll = OutputScroll {
            list: list_state.clone(),
            row: self.console_row_height(),
        };
        let to_end = list_state.clone();
        let markers = self
            .console
            .find
            .as_ref()
            .filter(|_| full)
            .map(|bar| bar.matches.markers(first).collect::<Vec<_>>())
            .unwrap_or_default();
        Some(
            div()
                .id("rcon-output")
                .key_context(crate::CONSOLE_CONTEXT)
                .track_focus(&self.console.focus)
                .on_action(cx.listener(|this, _: &crate::CopyConsole, _, cx| {
                    this.copy_console(cx);
                }))
                .relative()
                .w_full()
                .rounded(px(7.))
                .bg(theme::console_bg(cx))
                .border_1()
                .border_color(Palette::console(cx).stroke)
                .overflow_hidden()
                .cursor(CursorStyle::IBeam)
                .on_mouse_down(MouseButton::Left, cx.listener(Self::console_mouse_down))
                .on_mouse_move(cx.listener(Self::console_mouse_move))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, _| {
                        this.console.selection.dragging = false;
                    }),
                )
                .child(
                    list(
                        list_state,
                        cx.processor(|this, ix, _, cx| this.render_console_row(ix, cx)),
                    )
                    .size_full()
                    .px_2()
                    .when(full, |l| l.pr_4())
                    .py_1p5()
                    .when(inset, |l| l.pt(sc(FIND_CLEARANCE))),
                )
                .when(full, |d| {
                    let palette = Palette::console(cx);
                    d.child(Scrollbar::vertical(&scroll)
                        .mode(ScrollbarMode::Always)
                        .styles(|s| s
                            .thumb(|t| t.bg(palette.ink3))
                            .thumb_hover(|t| t.bg(palette.ink2))
                            .thumb_active(|t| t.bg(palette.ink))))
                    .when(!markers.is_empty(), |d| d.child(search::marker_strip(markers, scroll)))
                })
                .when(empty, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .p_3()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_center()
                            .text_color(Palette::console(cx).ink3)
                            // In a box of its own width, or it does not wrap.
                            .child(div().w_full().child(tr!(
                                "The server's answers show here. The first command connects by itself.",
                                "Здесь появятся ответы сервера. Первая команда подключится сама."
                            ))),
                    )
                })
                .when_some(pending, |d, count| {
                    d.child(
                        div().absolute().bottom_2().right_2().when(full, |d| d.right_5()).child(
                            Button::new("console-to-end")
                                .xsmall()
                                .primary()
                                .icon(IconName::ArrowDown)
                                .when(count > 0, |b| b.label(format!("+{count}")))
                                .tooltip(tr!("To the latest", "К последним"))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    to_end.scroll_to_end();
                                    cx.notify();
                                })),
                        ),
                    )
                }),
        )
    }

    // The command line.

    fn command_changed(&mut self, cx: &mut Context<Self>) {
        let line = self.console.command.read(cx).value().to_string();
        let completion = self.my_selected().and_then(|m| {
            let roster: Vec<&Player> = m.session.players();
            commands::complete(&line, &roster, crate::i18n::lang())
        });
        self.console.completer = Completer {
            completion,
            chosen: 0,
        };
        cx.notify();
    }

    fn set_command(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.console
            .command
            .update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        self.console.completer = Completer::default();
        cx.notify();
    }

    fn accept_suggestion(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.console.command.read(cx).value().to_string();
        let completion = self.console.completer.completion.take();
        if let Some(new) = completion.and_then(|c| c.apply(&line, i)) {
            self.set_command(&new, window, cx);
        }
        self.console
            .command
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn submit_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.console.command.read(cx).value().trim().to_string();
        if !line.is_empty() {
            self.send_command(&line, cx);
            self.set_command("", window, cx);
        }
    }

    /// Also used for quick launch, which leaves an unfinished draft intact.
    fn send_command(&mut self, line: &str, cx: &mut Context<Self>) {
        let Some(addr) = self.my_selected().map(|m| m.config.addr) else {
            return;
        };
        // Without a connection one is made, and the command waits for it.
        self.rcon_connect(addr, cx);
        let full = self.console.full;
        if let Some(mine) = self.my_server_mut(addr) {
            mine.session.send(line);
            mine.view.sync(&mine.session.console);
            if full {
                mine.view.list.scroll_to_end();
            } else {
                mine.mini.list.scroll_to_end();
            }
        }
        self.console.selection = Selection::default();
        cx.notify();
    }

    /// Up and Down: through the suggestions, else through the history.
    fn command_up_down(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let completer = &mut self.console.completer;
        if let Some(n) = completer.completion.as_ref().map(|c| c.items.len()) {
            completer.chosen = (completer.chosen + if back { n - 1 } else { 1 }) % n;
            cx.notify();
            return;
        }
        let Some(mine) = self.my_selected_mut() else {
            return;
        };
        if !mine.session.history_is_empty() {
            let text = mine.session.history_step(back).unwrap_or_default();
            self.set_command(&text, window, cx);
        }
    }

    /// The field of the command with the suggestions over it, which are
    /// `wide` as the console or stand out of the card to the left.
    fn render_command_line(
        &mut self,
        wide: bool,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        if std::mem::take(&mut self.console.reset_command) {
            self.set_command("", window, cx);
        }
        if std::mem::take(&mut self.console.focus_command) {
            self.console
                .command
                .update(cx, |input, cx| input.focus(window, cx));
        }
        let suggestions = self.render_suggestions(wide, palette, window, cx);
        let family = self.prefs.console_font.clone();
        div()
            .relative()
            .w_full()
            .child(
                h_flex()
                    .id("rcon-command")
                    .h(self.command_height())
                    .pl_2()
                    .pr_1()
                    .gap_1()
                    .rounded(px(7.))
                    .bg(palette.layer_strong)
                    .border_1()
                    .border_color(palette.stroke)
                    .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                        this.command_up_down(true, window, cx);
                        cx.stop_propagation();
                    }))
                    .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                        this.command_up_down(false, window, cx);
                        cx.stop_propagation();
                    }))
                    .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                        if this.console.completer.completion.is_some() {
                            let i = this.console.completer.chosen;
                            this.accept_suggestion(i, window, cx);
                        }
                        cx.stop_propagation();
                    }))
                    .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                        // The suggestions, then the text, then the large console.
                        if this.console.completer.completion.take().is_none() {
                            if !this.console.command.read(cx).value().is_empty() {
                                this.set_command("", window, cx);
                            } else if this.console.full {
                                this.close_console(cx);
                            }
                        }
                        cx.notify();
                        cx.stop_propagation();
                    }))
                    .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                        if this.console.completer.completion.is_some() {
                            let i = this.console.completer.chosen;
                            this.accept_suggestion(i, window, cx);
                        } else {
                            this.submit_command(window, cx);
                        }
                        cx.stop_propagation();
                    }))
                    .capture_action(cx.listener(|this, _: &InputCopy, _, cx| {
                        // The output's selection is copied when the field has none.
                        let none = this.console.command.read(cx).selected_range().is_empty();
                        if none && this.copy_console(cx) {
                            cx.stop_propagation();
                        } else {
                            cx.propagate();
                        }
                    }))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.accent)
                            .child("›"),
                    )
                    .child(
                        div().flex_1().min_w_0().font_family(family).child(
                            Input::new(&self.console.command)
                                .small()
                                .appearance(false)
                                .text_size(self.console_text_size())
                                .min_h(self.console_row_height() + px(6.)),
                        ),
                    )
                    .child(self.command_favorites(cx))
                    .child(
                        Button::new("rcon-send")
                            .xsmall()
                            .ghost()
                            .icon(IconName::SendHorizontal)
                            .tooltip(tr!("Send (Enter)", "Отправить (Enter)"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.submit_command(window, cx)),
                            ),
                    ),
            )
            // Over all the cards: painted in turn, their strokes showed through.
            .children(suggestions.map(|s| deferred(s).with_priority(1)))
    }

    /// The suggestions over the command line, while it has the focus.
    fn render_suggestions(
        &mut self,
        wide: bool,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let completion = self.console.completer.completion.as_ref()?;
        let focus = self.console.command.read(cx).focus_handle(cx);
        if !focus.is_focused(window) {
            return None;
        }
        let theme = cx.theme();
        let (popover, border) = (theme.popover, theme.border);
        let family = SharedString::from(self.prefs.console_font.clone());
        let text_size = self.console_text_size();
        let chosen = self.console.completer.chosen;
        let rows: Vec<AnyElement> = completion
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                h_flex()
                    .id(("suggestion", i))
                    .h(sc(26.).max(self.console_row_height() + px(4.)))
                    .px_2()
                    .gap_2()
                    .rounded(px(5.))
                    .when(i == chosen, |d| d.bg(palette.tint(palette.accent)))
                    .hover(|d| d.bg(palette.hover))
                    .cursor_pointer()
                    .child(
                        div()
                            .w(sc(12.).max(text_size))
                            .flex_none()
                            .font_family(family.clone())
                            .text_size(text_size)
                            .text_color(theme::kind_color(item.kind, palette))
                            .child(item.kind.sign().to_string()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_family(family.clone())
                            .text_size(text_size)
                            .text_color(palette.ink)
                            .child(item.name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(palette.ink3)
                            .truncate()
                            .child(item.hint.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.accept_suggestion(i, window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        Some(
            v_flex()
                .id("suggestions")
                .absolute()
                .bottom(self.command_height() + sc(6.))
                .w(sc(460.))
                .when(wide, |d| d.left_0())
                .when(!wide, |d| d.right_0())
                .p_1()
                .rounded(px(8.))
                .bg(popover)
                .border_1()
                .border_color(border)
                .shadow_lg()
                .occlude()
                .children(rows)
                .child(
                    div()
                        .px_2()
                        .pt_1()
                        .text_xs()
                        .text_color(palette.ink3)
                        .child(tr!(
                            "↑↓ choose · Tab or Enter put in · Esc hide",
                            "↑↓ выбор · Tab или Enter вставить · Esc скрыть"
                        )),
                ),
        )
    }

    /// The card under the navigation with the consoles that are connected
    /// or trying to be, to come back to from any page; none, no card.
    pub fn render_side_consoles(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = (self.prefs.page == Page::Servers && self.console.full)
            .then_some(self.selected_server)
            .flatten();
        let rows: Vec<AnyElement> = self
            .console
            .mine
            .iter()
            .filter(|m| m.session.link.is_active())
            .enumerate()
            .map(|(i, mine)| {
                let addr = mine.config.addr;
                let link = &mine.session.link;
                let group = SharedString::from(format!("side-console-{i}"));
                let tip = SharedString::from(format!("{addr} · {}", link_text(link)));
                h_flex()
                    .id(("side-console", i))
                    .group(group.clone())
                    .flex_none()
                    .h(sc(SIDE_ROW))
                    .pl_3()
                    .pr_1()
                    .gap_2()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_sm()
                    .when(shown == Some(addr), |d| d.bg(palette.layer_strong))
                    .hover(|d| d.bg(palette.hover))
                    .child(link_dot(("side-dot", i), link, palette))
                    .child(div().flex_1().min_w_0().truncate().child(
                        if mine.config.name.is_empty() {
                            StyledText::new(addr.to_string())
                        } else {
                            quake_text(&mine.config.name, palette)
                        },
                    ))
                    .child(
                        div()
                            .flex_none()
                            .invisible()
                            .group_hover(group, |d| d.visible())
                            .child(
                                Button::new(("side-disconnect", i))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::X)
                                    .tooltip(tr!("Disconnect the console", "Отключить консоль"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.rcon_disconnect(addr, cx);
                                    })),
                            ),
                    )
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_console(addr, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        if rows.is_empty() {
            return None;
        }
        Some(
            v_flex()
                .min_h_0()
                .p_1p5()
                .gap_0p5()
                .rounded(px(10.))
                .bg(palette.layer)
                .border_1()
                .border_color(palette.stroke)
                .child(
                    div()
                        .flex_none()
                        .px_3()
                        .pt_1()
                        .pb_0p5()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink2)
                        .child(tr!("CONSOLES", "КОНСОЛИ")),
                )
                .child(
                    v_flex()
                        .id("side-consoles")
                        .min_h_0()
                        .max_h(sc(SIDE_ROW * SIDE_ROWS))
                        .overflow_y_scroll()
                        .children(rows),
                )
                .into_any_element(),
        )
    }

    // The two consoles.

    /// The mark of an own server in its row, with the state of its
    /// connection; a click opens the large console.
    pub fn render_row_console(
        &self,
        row: usize,
        addr: SocketAddrV4,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let mine = self.my_server(addr)?;
        let link = &mine.session.link;
        Some(
            h_flex()
                .flex_none()
                .child(
                    Button::new(("row-console", row))
                        .ghost()
                        .xsmall()
                        .icon(IconName::SquareTerminal)
                        .text_color(palette.link(link))
                        .tooltip(tr!(
                            format!("RCON console: {}", link_text(link)),
                            format!("Консоль RCON: {}", link_text(link))
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_console(addr, cx);
                        })),
                )
                .when(mine.session.unseen, |d| {
                    d.child(div().size(px(6.)).rounded_full().bg(palette.accent))
                })
                .into_any_element(),
        )
    }

    /// The menu of an own server's console.
    fn console_menu(
        &self,
        id: &'static str,
        mine: &Mine,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let addr = mine.config.addr;
        let active = mine.session.link.is_active();
        let options = self.output_options();
        let full = self.console.full;
        let timestamps = self.prefs.console_timestamps;
        let empty = mine.session.console.is_empty();
        let weak = cx.entity().downgrade();
        Button::new(id)
            .ghost()
            .xsmall()
            .icon(IconName::Ellipsis)
            .dropdown_menu(move |menu, _, _| {
                let item = |label: &'static str,
                            run: fn(&mut QzApp, SocketAddrV4, &mut Window, &mut Context<QzApp>)| {
                    let weak = weak.clone();
                    PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        weak.update(cx, |app, cx| run(app, addr, window, cx)).ok();
                    })
                };
                menu.item(if active {
                    item(
                        tr!("Disconnect", "Отключиться"),
                        |a, addr, _, cx| a.rcon_disconnect(addr, cx),
                    )
                } else {
                    item(
                        tr!("Connect", "Подключиться"),
                        |a, addr, _, cx| a.rcon_connect(addr, cx),
                    )
                })
                .when(full, |menu| {
                    menu.item(
                        item(
                            tr!("Save log… (Ctrl+S)", "Сохранить журнал… (Ctrl+S)"),
                            |a, addr, _, cx| a.save_console_log(addr, cx),
                        )
                        .disabled(empty),
                    )
                })
                .item(item(
                    tr!("Clear the console (Ctrl+L)", "Очистить консоль (Ctrl+L)"),
                    |a, _, _, cx| a.clear_console(cx),
                ))
                .separator()
                .when(full, |menu| {
                    menu.item(
                        item(
                            tr!("Show timestamps", "Показывать время сообщений"),
                            |a, _, _, cx| {
                                a.prefs.console_timestamps = !a.prefs.console_timestamps;
                                a.prefs.save();
                                for mine in &a.console.mine {
                                    mine.view.list.remeasure();
                                }
                                cx.notify();
                            },
                        )
                        .checked(timestamps),
                    )
                })
                .item(
                    item(
                        tr!("Hide the echo of commands", "Скрывать эхо команд"),
                        |a, _, _, cx| {
                            a.prefs.console_hide_echo = !a.prefs.console_hide_echo;
                            a.prefs.save();
                            cx.notify();
                        },
                    )
                    .checked(options.hide_echo),
                )
                .item(
                    item(
                        tr!("Clean the output", "Очищать вывод"),
                        |a, _, _, cx| {
                            a.prefs.console_clean = !a.prefs.console_clean;
                            a.prefs.save();
                            cx.notify();
                        },
                    )
                    .checked(options.clean),
                )
                .separator()
                .item(
                    item(
                        tr!("Banned players…", "Забаненные игроки…"),
                        QzApp::open_bans,
                    )
                    .icon(IconName::Ban),
                )
                .item(item(
                    tr!("Address and password…", "Адрес и пароль…"),
                    |a, addr, window, cx| a.open_server_form(Some(addr), window, cx),
                ))
                .item(item(
                    tr!("Remove from my servers…", "Убрать из моих серверов…"),
                    |a, addr, window, cx| a.ask_remove_mine(addr, window, cx),
                ))
            })
    }

    /// The foot of an own server's card: the console's header, and the
    /// console under it when unfolded (not while the large one is shown).
    pub fn render_mini_console(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(mine) = self.my_selected() else {
            return div().into_any_element();
        };
        let addr = mine.config.addr;
        let link = mine.session.link.clone();
        let full = self.console.full;
        let open = self.prefs.mini_console && !full;
        // A low window leaves room for the card's details.
        let height = sc(MINI_HEIGHT).min(window.viewport_size().height * 0.25);
        let menu = self.console_menu("mini-menu", mine, cx);
        let header = h_flex()
            .gap_1()
            .child(
                h_flex()
                    .id("mini-fold")
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .when(!full, |d| {
                        d.cursor_pointer().on_click(
                            cx.listener(move |this, _, _, cx| this.set_mini_console(!open, cx)),
                        )
                    })
                    .child(link_dot("mini-dot", &link, palette))
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink2)
                            .child(tr!("CONSOLE", "КОНСОЛЬ")),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(palette.ink3)
                            .child(link_text(&link)),
                    ),
            )
            .when(!full, |d| {
                let active = link.is_active();
                d.child(
                    Button::new("mini-link")
                        .ghost()
                        .xsmall()
                        .icon(if active {
                            IconName::Unplug
                        } else {
                            IconName::Plug
                        })
                        .tooltip(if active {
                            tr!("Disconnect the console", "Отключить консоль")
                        } else {
                            tr!("Connect the console", "Подключить консоль")
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if active {
                                this.rcon_disconnect(addr, cx)
                            } else {
                                this.rcon_connect(addr, cx)
                            }
                        })),
                )
            })
            .child(menu)
            .when(!full, |d| {
                d.child(
                    Button::new("mini-full")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Maximize2)
                        .tooltip(tr!("Open the large console", "Открыть большую консоль"))
                        .on_click(cx.listener(move |this, _, _, cx| this.open_console(addr, cx))),
                )
                .child(
                    Button::new("mini-toggle")
                        .ghost()
                        .xsmall()
                        .icon(if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronUp
                        })
                        .tooltip(if open {
                            tr!("Fold", "Свернуть")
                        } else {
                            tr!("Unfold", "Развернуть")
                        })
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.set_mini_console(!open, cx)),
                        ),
                )
            });
        let output = open.then(|| self.render_output(cx)).flatten();
        let command = open.then(|| self.render_command_line(false, palette, window, cx));
        v_flex()
            .flex_none()
            .px_3()
            .py_2()
            .gap_2()
            .border_t_1()
            .border_color(palette.stroke)
            .child(header)
            .children(output.map(|o| o.h(height)))
            .children(command)
            .into_any_element()
    }

    /// The large console, in place of the list: the own servers to switch
    /// between on top, the output and the command line.
    pub fn render_full_console(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(mine) = self.my_selected() else {
            return div().into_any_element();
        };
        let selected = mine.config.addr;
        let active = mine.session.link.is_active();
        let card = self.prefs.console_server_card;
        let menu = self.console_menu("full-menu", mine, cx);
        let chips: Vec<AnyElement> = self
            .console
            .mine
            .iter()
            .enumerate()
            .map(|(i, mine)| {
                let addr = mine.config.addr;
                let on = addr == selected;
                h_flex()
                    .id(("console-chip", i))
                    .h(sc(26.))
                    // No wider than its line in a narrow window.
                    .max_w_full()
                    .px_2p5()
                    .gap_1p5()
                    .rounded_full()
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .border_1()
                    .when(on, |d| {
                        d.bg(palette.layer_strong).border_color(palette.accent)
                    })
                    .when(!on, |d| {
                        d.border_color(palette.stroke)
                            .hover(|d| d.bg(palette.hover))
                    })
                    .child(link_dot(("chip-dot", i), &mine.session.link, palette))
                    .child(div().min_w_0().max_w(sc(200.)).truncate().child(
                        if mine.config.name.is_empty() {
                            StyledText::new(addr.to_string())
                        } else {
                            quake_text(&mine.config.name, palette)
                        },
                    ))
                    .when(mine.session.unseen && !on, |d| {
                        d.child(div().size(px(6.)).rounded_full().bg(palette.accent))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.open_console(addr, cx)))
                    .into_any_element()
            })
            .collect();
        let find = self.render_find(palette, window, cx);
        let output = self.render_output(cx);
        let command = self.render_command_line(true, palette, window, cx);
        v_flex()
            .id("full-console")
            .key_context(crate::FULL_CONSOLE_CONTEXT)
            .capture_action(cx.listener(move |this, _: &crate::SaveConsoleLog, _, cx| {
                this.save_console_log(selected, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.console.find.is_some() {
                    this.close_find(cx);
                    cx.stop_propagation();
                } else {
                    cx.propagate();
                }
            }))
            .flex_1()
            .min_w_0()
            .h_full()
            .p_3()
            .gap_2p5()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke)
            .child(
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(
                        Button::new("console-back")
                            .small()
                            .ghost()
                            .icon(IconName::ArrowLeft)
                            .label(tr!("Servers", "Серверы"))
                            .tooltip(tr!(
                                "Back to the list (Esc in the empty command line)",
                                "К списку (Esc в пустой строке команды)"
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.close_console(cx))),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .flex_wrap()
                            .gap_1p5()
                            .children(chips),
                    )
                    .child(
                        Button::new("console-find")
                            .small()
                            .ghost()
                            .icon(IconName::Search)
                            .selected(find.is_some())
                            .tooltip(tr!("Find in console (Ctrl+F)", "Поиск в консоли (Ctrl+F)"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_console_find(window, cx)
                            })),
                    )
                    .child(
                        Button::new("console-server-card")
                            .small()
                            .ghost()
                            .icon(if card {
                                IconName::PanelRightClose
                            } else {
                                IconName::PanelRightOpen
                            })
                            .tooltip(if card {
                                tr!("Hide server card", "Скрыть карточку сервера")
                            } else {
                                tr!("Show server card", "Показать карточку сервера")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_console_card(!card, cx);
                            })),
                    )
                    .child(if active {
                        Button::new("console-link")
                            .small()
                            .outline()
                            .icon(IconName::Unplug)
                            .tooltip(tr!("Disconnect the console", "Отключить консоль"))
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.rcon_disconnect(selected, cx)
                                }),
                            )
                    } else {
                        Button::new("console-link")
                            .small()
                            .primary()
                            .icon(IconName::Plug)
                            .tooltip(tr!("Connect the console", "Подключить консоль"))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.rcon_connect(selected, cx)),
                            )
                    })
                    .child(menu),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .children(output.map(|o| o.size_full()))
                    .children(find),
            )
            .child(command)
            .into_any_element()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    None,
    Match,
    Current,
    Selected,
}

/// Walk the colour runs and non-overlapping hits together. A drag selection
/// takes precedence over search highlighting without changing copied text.
fn cut_runs<'a>(
    line: &Line,
    selected: Option<&Range<usize>>,
    hits: impl Iterator<Item = (&'a Range<usize>, bool)>,
) -> Vec<(usize, Tone, Mark)> {
    let mut runs = Vec::with_capacity(line.spans.len() + 2);
    let mut hits = hits.peekable();
    for (range, tone) in line.ranges() {
        let mut at = range.start;
        while at < range.end {
            while hits.next_if(|(hit, _)| hit.end <= at).is_some() {}
            let mut end = range.end;
            let mut mark = Mark::None;
            if let Some(&(hit, active)) = hits.peek() {
                if hit.start > at {
                    end = end.min(hit.start);
                } else {
                    end = end.min(hit.end);
                    mark = if active { Mark::Current } else { Mark::Match };
                }
            }
            if let Some(sel) = selected {
                if sel.start > at {
                    end = end.min(sel.start);
                } else if sel.contains(&at) {
                    end = end.min(sel.end);
                    mark = Mark::Selected;
                }
            }
            runs.push((end - at, tone, mark));
            at = end;
        }
    }
    runs
}

/// The selected part of `lines`, joined by line ends.
fn selected_text(selection: &Selection, lines: &Scrollback) -> Option<String> {
    let (start, end) = selection.range()?;
    let first = lines.first_seq();
    let mut out: Vec<&str> = Vec::new();
    for seq in start.seq.max(first)..=end.seq {
        let Some(line) = lines.line((seq - first) as usize) else {
            break;
        };
        let part = selection.in_line(seq, line.text.len()).unwrap_or(0..0);
        out.push(line.text.get(part).unwrap_or_default());
    }
    Some(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::{
        Line, Mark, OutputScroll, Scrollback, Selection, Spot, Tone, View, cut_runs, selected_text,
    };
    use gpui_kit::component::scroll::ScrollbarHandle;
    use gpui_kit::{ListOffset, point, px};

    #[test]
    fn pending_lines_follow_new_output_not_scroll_distance() {
        let mut lines = Scrollback::new(4);
        let mut view = View::new();
        let mut other = View::new();
        for text in ["first", "second", "third"] {
            lines.push(Line::from_quake(text));
        }
        view.sync(&lines);
        other.sync(&lines);
        view.list.scroll_to(ListOffset::default());
        assert_eq!(view.pending(), Some(0));
        for text in ["fourth", "fifth"] {
            lines.push(Line::from_quake(text));
        }
        view.sync(&lines);
        other.sync(&lines);
        assert_eq!(view.pending(), Some(2));
        assert_eq!(other.pending(), None);
        view.sync(&lines);
        assert_eq!(view.pending(), Some(2));
        view.list.scroll_to_end();
        assert_eq!(view.pending(), None);
        view.list.scroll_to(ListOffset::default());
        assert_eq!(view.pending(), Some(0));
        lines.push(Line::from_quake("sixth"));
        view.sync(&lines);
        assert_eq!(view.pending(), Some(1));
        lines.clear();
        view.sync(&lines);
        assert_eq!(view.pending(), None);
    }

    #[test]
    fn scrollbar_reaches_unmeasured_rows_without_moving_the_monitor() {
        let mut lines = Scrollback::new(10_000);
        for _ in 0..10_000 {
            lines.push(Line::from_quake("test"));
        }
        let mut full = View::new();
        let mut mini = View::new();
        full.sync(&lines);
        mini.sync(&lines);
        let scroll = OutputScroll {
            list: full.list.clone(),
            row: px(20.),
        };
        assert_eq!(full.pending(), None);
        scroll.set_offset(point(px(0.), px(-40_005.)));
        let top = scroll.list.logical_scroll_top();
        assert_eq!((top.item_ix, top.offset_in_item), (2000, px(5.)));
        assert_eq!(scroll.offset().y, px(-40_005.));
        assert_eq!(full.pending(), Some(0));
        assert_eq!(mini.list.logical_scroll_top().item_ix, lines.len());
        scroll.set_offset(point(px(0.), px(-200_000.)));
        assert_eq!(full.pending(), None);
    }

    fn select(from: (u64, usize), to: (u64, usize)) -> Selection {
        let spot = |(seq, offset)| Some(Spot { seq, offset });
        Selection {
            anchor: spot(from),
            head: spot(to),
            dragging: false,
        }
    }

    #[test]
    fn the_selection_is_copied_whole_lines_between_its_ends() {
        let mut lines = Scrollback::new(3);
        for text in ["gone", "first", "", "third"] {
            lines.push(Line::plain(Tone::Plain, text));
        }
        // Dragged upwards.
        let selection = select((3, 2), (1, 3));
        assert_eq!(selected_text(&selection, &lines).unwrap(), "st\n\nth");
        // Begun in a line that is gone.
        let selection = select((0, 1), (1, 5));
        assert_eq!(selected_text(&selection, &lines).unwrap(), "first");
        assert_eq!(selected_text(&select((1, 1), (1, 1)), &lines), None);
    }

    #[test]
    fn runs_are_cut_at_the_selection() {
        let line = Line::from_quake("ab^1cdef");
        let runs = cut_runs(&line, Some(&(1..4)), std::iter::empty());
        assert_eq!(
            runs,
            [
                (1, Tone::Plain, Mark::None),
                (1, Tone::Plain, Mark::Selected),
                (2, Tone::Quake('1'), Mark::Selected),
                (2, Tone::Quake('1'), Mark::None),
            ]
        );
    }

    #[test]
    fn hits_cross_colours_and_selection_wins() {
        let line = Line::from_quake("ab^1cdef");
        let hits = [(&(1..4), true), (&(4..6), false)];
        assert_eq!(
            cut_runs(&line, Some(&(3..5)), hits.into_iter()),
            [
                (1, Tone::Plain, Mark::None),
                (1, Tone::Plain, Mark::Current),
                (1, Tone::Quake('1'), Mark::Current),
                (1, Tone::Quake('1'), Mark::Selected),
                (1, Tone::Quake('1'), Mark::Selected),
                (1, Tone::Quake('1'), Mark::Match),
            ]
        );
    }
}
