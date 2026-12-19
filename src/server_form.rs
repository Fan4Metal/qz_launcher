//! The dialog of an own server: its address, RCON port and password. The
//! form is a view of its own inside the dialog, so that its error shows as
//! soon as Save is pressed.

use std::net::SocketAddrV4;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::my_servers::{MyServer, default_rcon_port};
use crate::servers::parse_addr;
use crate::theme::Palette;

/// The server as filled in; `was` is the address of the one edited.
pub struct Saved {
    pub was: Option<SocketAddrV4>,
    pub server: MyServer,
}

pub struct ServerForm {
    was: Option<SocketAddrV4>,
    name: String,
    address: Entity<InputState>,
    port: Entity<InputState>,
    password: Entity<InputState>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Saved> for ServerForm {}

impl ServerForm {
    /// `addr` fills the address of a new server; `edit` is the one changed.
    pub fn new(
        addr: Option<SocketAddrV4>,
        edit: Option<MyServer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut field = |value: String, placeholder: &'static str| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let address = field(
            edit.as_ref()
                .map(|s| s.addr)
                .or(addr)
                .map(|a| a.to_string())
                .unwrap_or_default(),
            "1.2.3.4:27960",
        );
        let port = field(
            edit.as_ref()
                .map(|s| s.rcon_port.to_string())
                .unwrap_or_default(),
            tr!(
                "The game's port + 1000, unless set apart",
                "Порт игры + 1000, если не задан другой"
            ),
        );
        let password = field(
            edit.as_ref()
                .map(|s| s.rcon_password.clone())
                .unwrap_or_default(),
            "zmq_rcon_password",
        );
        password.update(cx, |p, cx| p.set_masked(true, window, cx));
        let subscriptions = [&address, &port, &password]
            .map(|input| {
                cx.subscribe(input, |this, _, event: &InputEvent, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit(cx),
                    InputEvent::Change if this.error.take().is_some() => cx.notify(),
                    _ => {}
                })
            })
            .into();
        Self {
            was: edit.as_ref().map(|s| s.addr),
            name: edit.map(|s| s.name).unwrap_or_default(),
            address,
            port,
            password,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    /// Takes the focus to what is still to be filled in.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let input = if self.address.read(cx).value().is_empty() {
            &self.address
        } else {
            &self.password
        };
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Checks the fields; a good server is emitted, else the error shows.
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(addr) = parse_addr(&self.address.read(cx).value()) else {
            self.error = Some(
                tr!(
                    "The address is ip:port, as 1.2.3.4:27960",
                    "Адрес записывается как ip:порт, например 1.2.3.4:27960"
                )
                .into(),
            );
            cx.notify();
            return;
        };
        let port = self.port.read(cx).value().trim().to_owned();
        let port = if port.is_empty() {
            Some(default_rcon_port(addr.port()))
        } else {
            port.parse().ok().filter(|p| *p > 0)
        };
        let Some(rcon_port) = port else {
            self.error = Some(
                tr!(
                    "The port is a number from 1 to 65535",
                    "Порт — число от 1 до 65535"
                )
                .into(),
            );
            cx.notify();
            return;
        };
        cx.emit(Saved {
            was: self.was,
            server: MyServer {
                addr,
                rcon_port,
                rcon_password: self.password.read(cx).value().to_string(),
                name: self.name.clone(),
            },
        });
    }
}

impl Render for ServerForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let field = |label: &'static str, input: Input, note: Option<&'static str>| {
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.ink2)
                        .child(label),
                )
                .child(input)
                .children(note.map(|n| div().text_xs().text_color(palette.ink3).child(n)))
        };
        v_flex()
            .gap_3()
            .child(field(
                tr!("Server's address", "Адрес сервера"),
                Input::new(&self.address),
                None,
            ))
            .child(field(
                tr!("RCON port", "RCON-порт"),
                Input::new(&self.port),
                None,
            ))
            .child(field(
                tr!("RCON password", "RCON-пароль"),
                Input::new(&self.password).mask_toggle(),
                Some(tr!(
                    "Kept on this computer in my_servers.json, in plain text",
                    "Хранится на этом компьютере в my_servers.json открытым текстом"
                )),
            ))
            .when_some(self.error.clone(), |d, error| {
                d.child(div().text_sm().text_color(palette.bad).child(error))
            })
    }
}
