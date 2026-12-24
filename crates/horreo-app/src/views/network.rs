//! The network: the dialog that connects to a server, the shares of a server, and what to install
//! when this computer cannot open them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::{Entry, EntryKind, Scheme, ServerAddress};
use horreo_net::{ConnectError, Credentials, Found, HostKey, Support};
use rust_i18n::t;
use telaio_ui::components::{
    GhostButton, InlineMessage, InlineMessageKind, ModalPlacement, PrimaryButton, ScrollbarOverlay,
    SecondaryButton, SegmentedControl, SegmentedItem, copy_path, framed_dialog, labelled_checkbox,
    labelled_radio, modal_body, modal_footer, modal_header_with_icon, text_field,
};

use crate::state::place::Place;
use crate::theme::PaletteExt;
use crate::theme::metrics::{CONNECT_LIST_HEIGHT, CONNECT_WIDTH, RADIUS_MD};

use super::root::AppView;

/// The dialog that connects.
struct Connect {
    address: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    domain: Entity<InputState>,
    scheme: Scheme,
    guest: bool,
    /// Over SSH: with the keys of the user instead of a password.
    by_key: bool,
    /// The key of a server nobody trusts yet: the dialog asks about it.
    unknown: Option<Box<HostKey>>,
    save: bool,
    show_in_sidebar: bool,
    /// The servers that announce themselves, `None` while looking for them.
    found: Option<Vec<Found>>,
    scroll: ScrollHandle,
    busy: bool,
    error: Option<SharedString>,
    app: WeakEntity<AppView>,
    _typed: Subscription,
}

/// Where a connection leads.
enum Opened {
    /// A share, or a computer over SSH.
    Folder(PathBuf),
    Server(ServerAddress),
}

/// The shares of a server as folders. Their path is the address: opening one connects it.
pub(super) fn share_entries(shares: Vec<Found>) -> Vec<Arc<Entry>> {
    shares
        .into_iter()
        .map(|share| {
            Arc::new(Entry {
                name: share.name,
                path: PathBuf::from(share.address.url()),
                kind: EntryKind::Folder,
                size: None,
                modified: None,
                hidden: false,
                symlink: false,
            })
        })
        .collect()
}

/// What to tell about a connection that failed.
pub(super) fn connect_error(error: &ConnectError, address: &ServerAddress) -> String {
    match error {
        ConnectError::Unsupported => t!("network.unsupported").into_owned(),
        ConnectError::Denied => t!("network.denied").into_owned(),
        ConnectError::KeyDenied => t!("network.key_denied", server = address.server()).into_owned(),
        ConnectError::UnknownHost(_) => {
            t!("network.unknown_detail", server = address.server()).into_owned()
        }
        ConnectError::HostChanged => {
            t!("network.host_changed", server = address.server()).into_owned()
        }
        ConnectError::Failed(message) => message.clone(),
    }
}

/// Whether the user can solve it in the dialog that connects.
pub(super) fn asks_the_user(error: &ConnectError) -> bool {
    matches!(
        error,
        ConnectError::Denied | ConnectError::KeyDenied | ConnectError::UnknownHost(_)
    )
}

/// What the credentials of a server are kept under: each user of a computer has its own.
fn account(address: &ServerAddress) -> String {
    match address.scheme {
        Scheme::Smb => address.host.to_lowercase(),
        Scheme::Sftp => address.mount().url(),
    }
}

impl AppView {
    /// The user of a server that was typed in this session, for its other shares.
    pub(super) fn credentials(&self, address: &ServerAddress) -> Option<Credentials> {
        self.credentials.get(&account(address)).cloned()
    }

    pub(super) fn refresh_connected(&mut self, cx: &mut Context<Self>) {
        let read = cx.background_spawn(async { horreo_net::connected() });
        cx.spawn(async move |this, cx| {
            let connected = read.await;
            let _ = this.update(cx, |view, cx| {
                if view.connected != connected {
                    view.connected = connected;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Connects a share and goes to it, asking for a user when the server wants one.
    pub(super) fn open_share(
        &mut self,
        address: ServerAddress,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if horreo_net::support(address.scheme) != Support::Ready {
            self.open_missing_gvfs(window, cx);
            return;
        }
        let credentials = self.credentials(&address);
        let wanted = address.clone();
        let connect =
            cx.background_spawn(async move { horreo_net::connect(&wanted, credentials.as_ref()) });
        cx.spawn_in(window, async move |this, cx| {
            let result = connect.await;
            let _ = this.update_in(cx, |view, window, cx| match result {
                Ok(path) => {
                    view.refresh_connected(cx);
                    view.go(Place::Folder(path), cx);
                }
                Err(ConnectError::Denied) => view.open_connect(Some(address), None, window, cx),
                Err(error) => Self::notify_error(connect_error(&error, &address), window, cx),
            });
        })
        .detach();
    }

    /// Disconnects every share of a server.
    pub(super) fn disconnect_server(
        &mut self,
        address: &ServerAddress,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.credentials.remove(&account(address));
        let shares: Vec<ServerAddress> = self
            .connected
            .iter()
            .filter(|share| share.same_server(address))
            .cloned()
            .collect();
        let work = cx.background_spawn(async move {
            shares
                .iter()
                .filter_map(|share| {
                    let error = horreo_net::disconnect(share).err()?;
                    Some(connect_error(&error, share))
                })
                .next_back()
        });
        cx.spawn_in(window, async move |this, cx| {
            let failed = work.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.refresh_connected(cx);
                // The tab may have been in it.
                view.list_place(cx);
                if let Some(error) = failed {
                    Self::notify_error(error, window, cx);
                }
            });
        })
        .detach();
    }

    /// Takes out a removable disk.
    pub(super) fn eject(
        &mut self,
        mount_point: PathBuf,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A tab inside it would keep it busy.
        for index in 0..self.tabs.len() {
            let inside = self.tabs[index]
                .state
                .place()
                .folder()
                .is_some_and(|folder| folder.starts_with(&mount_point));
            if inside && index == self.active {
                self.go(Self::home(), cx);
            }
        }
        let work = cx.background_spawn(async move { horreo_desktop::eject::eject(&mount_point) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.refresh_volumes(cx);
                match result {
                    Ok(()) => window.push_notification(
                        Notification::success(t!("eject.done", name = name)),
                        cx,
                    ),
                    Err(error) => Self::notify_error(
                        t!("eject.failed", name = name, error = error.to_string()).into_owned(),
                        window,
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    /// Opens the dialog, with an address and the reason when a connection failed.
    pub(super) fn open_connect(
        &mut self,
        address: Option<ServerAddress>,
        error: Option<ConnectError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scheme = address
            .as_ref()
            .map_or(Scheme::Smb, |address| address.scheme);
        if horreo_net::support(scheme) != Support::Ready
            // The user may want the other kind.
            && (address.is_some() || horreo_net::support(Scheme::Sftp) != Support::Ready)
        {
            self.open_missing_gvfs(window, cx);
            return;
        }
        let app = cx.weak_entity();
        let connect = cx.new(|cx| Connect::new(address, error, app, window, cx));
        let content = connect.clone();
        let (focused, entered) = (connect.clone(), connect.clone());
        window.open_dialog(cx, move |dialog, window, _| {
            let (content, entered) = (content.clone(), entered.clone());
            // Enter connects from any field, and never closes the dialog by itself.
            let dialog = dialog.on_ok(move |_, window, cx| {
                entered.update(cx, |connect, cx| connect.entered(window, cx));
                false
            });
            framed_dialog(
                dialog.overlay_closable(false),
                CONNECT_WIDTH,
                None,
                ModalPlacement::DEFAULT,
                window,
                move |_, _| content.clone().into_any_element(),
            )
        });
        focused.update(cx, |connect, cx| {
            let field = match connect.address.read(cx).value().is_empty() {
                true => connect.address.clone(),
                false => connect.user.clone(),
            };
            field.update(cx, |field, cx| field.focus(window, cx));
        });
    }

    /// Says what to install to open shared folders on Linux.
    pub(super) fn open_missing_gvfs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let packages: [(&str, &str); 3] = [
            ("Arch, CachyOS", "sudo pacman -S gvfs gvfs-smb"),
            ("Debian, Ubuntu", "sudo apt install gvfs-backends gvfs-fuse"),
            ("Fedora", "sudo dnf install gvfs-smb gvfs-fuse"),
        ];
        window.open_dialog(cx, move |dialog, window, _| {
            framed_dialog(
                dialog.on_ok(|_, _, _| true),
                CONNECT_WIDTH,
                None,
                ModalPlacement::DEFAULT,
                window,
                move |_, cx| {
                    let palette = cx.palette();
                    let mono = cx.theme().mono_font_family.clone();
                    let (hover, pressed) = (palette.hover, palette.pressed);
                    v_flex()
                        .child(modal_header_with_icon(
                            IconName::Server,
                            palette.accent_text,
                            t!("network.missing"),
                            cx,
                        ))
                        .child(
                            modal_body()
                                .child(
                                    div()
                                        .text_color(palette.fg_muted)
                                        .child(t!("network.missing_detail")),
                                )
                                .children(packages.iter().enumerate().map(
                                    |(index, (system, command))| {
                                        let copied = command.to_string();
                                        v_flex()
                                            .gap(px(5.0))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(palette.fg_muted)
                                                    .child(*system),
                                            )
                                            .child(
                                                h_flex()
                                                    .id(("install", index))
                                                    .cursor_pointer()
                                                    .justify_between()
                                                    .px(px(10.0))
                                                    .py(px(8.0))
                                                    .rounded(px(RADIUS_MD))
                                                    .border_1()
                                                    .border_color(palette.border)
                                                    .bg(palette.surface)
                                                    .hover(move |style| style.bg(hover))
                                                    .active(move |style| style.bg(pressed))
                                                    .font_family(mono.clone())
                                                    .text_size(px(12.0))
                                                    .child(*command)
                                                    .child(
                                                        Icon::new(IconName::Copy)
                                                            .with_size(px(13.0))
                                                            .text_color(palette.fg_muted),
                                                    )
                                                    .on_click(move |_, window, cx| {
                                                        copy_path(copied.clone(), window, cx)
                                                    }),
                                            )
                                    },
                                )),
                        )
                        .child(
                            modal_footer(cx).child(
                                PrimaryButton::new("missing-close", t!("common.close"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            ),
                        )
                        .into_any_element()
                },
            )
        });
    }
}

impl Connect {
    fn new(
        address: Option<ServerAddress>,
        error: Option<ConnectError>,
        app: WeakEntity<AppView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let user = address
            .as_ref()
            .and_then(|address| address.user.clone())
            .unwrap_or_default();
        let scheme = address
            .as_ref()
            .map_or(Scheme::Smb, |address| address.scheme);
        // A password was tried, or asked for.
        let by_key = error != Some(ConnectError::Denied);
        let (unknown, error) = match (error, &address) {
            (Some(ConnectError::UnknownHost(key)), _) => (Some(key), None),
            (Some(error), Some(address)) => (None, Some(connect_error(&error, address))),
            _ => (None, None),
        };
        let text = address.map(|address| address.url()).unwrap_or_default();
        let mut field = |placeholder: &str, value: String, masked: bool| {
            let placeholder = placeholder.to_string();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
                    .masked(masked)
            })
        };
        let address = field(example(scheme), text, false);
        let user = field("", user, false);
        let password = field("", String::new(), true);
        let domain = field("WORKGROUP", String::new(), false);
        // An address says by itself which kind of server it is.
        let typed = cx.subscribe_in(&address, window, |connect, input, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                let scheme = text
                    .split_once("://")
                    .and_then(|(scheme, _)| Scheme::parse(scheme));
                if let Some(scheme) = scheme {
                    connect.set_scheme(scheme, window, cx);
                }
            }
        });
        let look = cx.background_spawn(async { horreo_net::servers() });
        cx.spawn(async move |this, cx| {
            let found = look.await;
            let _ = this.update(cx, |connect, cx| {
                connect.found = Some(found);
                cx.notify();
            });
        })
        .detach();
        Self {
            address,
            user,
            password,
            domain,
            scheme,
            guest: false,
            by_key,
            unknown,
            save: horreo_net::can_save(),
            show_in_sidebar: true,
            found: None,
            scroll: ScrollHandle::new(),
            busy: false,
            error: error.map(SharedString::from),
            app,
            _typed: typed,
        }
    }

    fn set_scheme(&mut self, scheme: Scheme, window: &mut Window, cx: &mut Context<Self>) {
        if self.scheme == scheme || (scheme == Scheme::Sftp && !horreo_net::SSH) {
            return;
        }
        self.scheme = scheme;
        self.error = None;
        self.address.update(cx, |input, cx| {
            input.set_placeholder(example(scheme), window, cx);
        });
        cx.notify();
    }

    /// The user chose the kind of server: an address already typed follows.
    fn choose_scheme(&mut self, scheme: Scheme, window: &mut Window, cx: &mut Context<Self>) {
        self.set_scheme(scheme, window, cx);
        let text = self.address.read(cx).value().to_string();
        if let Some((_, rest)) = text.split_once("://") {
            let text = format!("{}://{rest}", scheme.name());
            self.address
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    /// Enter. It never trusts a server: that takes its own button.
    fn entered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.unknown.is_none() {
            self.start(window, cx);
        }
    }

    /// The address typed, in the kind of server that is chosen.
    fn typed_address(&self, cx: &App) -> Option<ServerAddress> {
        let typed = self.address.read(cx).value().trim().to_string();
        let mut address = match self.scheme {
            Scheme::Sftp if !typed.is_empty() && !typed.contains("://") => {
                ServerAddress::parse(&format!("sftp://{typed}"))
            }
            _ => ServerAddress::parse(&typed),
        }
        .ok()
        .filter(|address| address.scheme == self.scheme)?;
        let name = self.user.read(cx).value().trim().to_string();
        if address.scheme == Scheme::Sftp && !name.is_empty() {
            address.user = Some(name);
        }
        Some(address)
    }

    /// Remembers the server whose fingerprint is shown, and connects.
    fn trust(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(address), Some(key)) = (self.typed_address(cx), self.unknown.clone()) else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let work = cx.background_spawn(async move {
            horreo_net::trust(&address, &key).map_err(|error| connect_error(&error, &address))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |connect, window, cx| {
                connect.busy = false;
                connect.unknown = None;
                match result {
                    Ok(()) => connect.start(window, cx),
                    Err(error) => connect.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(mut address) = self.typed_address(cx) else {
            self.error = Some(t!("network.bad_address", example = example(self.scheme)).into());
            cx.notify();
            return;
        };
        if horreo_net::support(address.scheme) != Support::Ready {
            window.close_dialog(cx);
            let _ = self
                .app
                .update(cx, |view, cx| view.open_missing_gvfs(window, cx));
            return;
        }
        let ssh = address.scheme == Scheme::Sftp;
        if ssh && !self.by_key && address.user.is_none() {
            // As `ssh` does: the user of this computer.
            address.user = std::env::var("USER").ok();
        }
        let name = match ssh {
            true => address.user.clone().unwrap_or_default(),
            false => self.user.read(cx).value().trim().to_string(),
        };
        let credentials = match (ssh, self.guest, name.is_empty()) {
            (true, ..) if self.by_key => None,
            (false, true, _) => Some(Credentials::Guest),
            // The user of the desktop, or a password already saved.
            (_, _, true) => None,
            _ => Some(Credentials::User {
                name,
                domain: match ssh {
                    true => String::new(),
                    false => self.domain.read(cx).value().trim().to_string(),
                },
                password: self.password.read(cx).value().to_string(),
                save: self.save,
            }),
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let (wanted, used) = (address.clone(), credentials.clone());
        let work = cx.background_spawn(async move {
            match (wanted.scheme, &wanted.share) {
                (Scheme::Sftp, _) | (_, Some(_)) => {
                    horreo_net::connect(&wanted, used.as_ref()).map(Opened::Folder)
                }
                // Listing the shares is what tells whether the user is good.
                (Scheme::Smb, None) => {
                    horreo_net::shares(&wanted, used.as_ref()).map(|_| Opened::Server(wanted))
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |connect, window, cx| {
                connect.busy = false;
                cx.notify();
                let opened = match result {
                    Ok(opened) => opened,
                    Err(ConnectError::UnknownHost(key)) => {
                        connect.unknown = Some(key);
                        return;
                    }
                    Err(error) => {
                        connect.error = Some(connect_error(&error, &address).into());
                        return;
                    }
                };
                let sidebar = connect.show_in_sidebar;
                window.close_dialog(cx);
                let _ = connect.app.update(cx, |view, cx| {
                    if let Some(credentials) = credentials {
                        view.credentials.insert(account(&address), credentials);
                    }
                    if sidebar {
                        view.keep_server(&address, cx);
                    }
                    view.refresh_connected(cx);
                    match opened {
                        Opened::Folder(path) => view.go(Place::Folder(path), cx),
                        Opened::Server(server) => view.go(Place::Server(server), cx),
                    }
                });
            });
        })
        .detach();
    }

    fn render_found(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette();
        let quiet = |text: String| {
            div()
                .text_size(px(12.0))
                .text_color(palette.fg_muted)
                .child(text)
                .into_any_element()
        };
        let found = match &self.found {
            None => return quiet(t!("network.looking").into_owned()),
            Some(found) if found.is_empty() => {
                return quiet(t!("network.none_found").into_owned());
            }
            Some(found) => found,
        };
        let typed = self.address.read(cx).value().to_string();
        let (hover, pressed) = (palette.hover, palette.pressed);
        let rows = found.iter().enumerate().map(|(index, server)| {
            let url = server.address.url();
            let selected = typed.trim_end_matches('/') == url.trim_end_matches('/');
            h_flex()
                .id(("server", index))
                .flex_none()
                .cursor_pointer()
                .gap(px(10.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(RADIUS_MD))
                .map(|row| match selected {
                    true => row
                        .bg(palette.accent_subtle)
                        .text_color(palette.accent_text),
                    false => row
                        .hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(pressed)),
                })
                .child(Icon::new(IconName::Server).with_size(px(15.0)))
                .child(
                    v_flex().child(server.name.clone()).child(
                        div()
                            .text_size(px(11.5))
                            .text_color(palette.fg_muted)
                            .child(server.address.server()),
                    ),
                )
                .on_click(cx.listener(move |connect, _, window, cx| {
                    let url = url.clone();
                    connect
                        .address
                        .update(cx, |input, cx| input.set_value(url, window, cx));
                    cx.notify();
                }))
        });
        div()
            .relative()
            .child(
                v_flex()
                    .id("found-servers")
                    .max_h(px(CONNECT_LIST_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .child(ScrollbarOverlay::new(&self.scroll))
            .into_any_element()
    }
}

/// An address of a kind of server.
fn example(scheme: Scheme) -> &'static str {
    match scheme {
        Scheme::Smb => "smb://nas.local/photos",
        Scheme::Sftp => "sftp://raspberry.local",
    }
}

impl Connect {
    /// Asks whether to trust a server over SSH, with its fingerprint to compare.
    fn render_unknown(&self, key: &HostKey, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette();
        let server = self
            .typed_address(cx)
            .map(|address| address.server())
            .unwrap_or_default();
        let quiet = |text: String| {
            div()
                .text_size(px(12.0))
                .text_color(palette.fg_muted)
                .child(text)
        };
        let body = modal_body()
            .child(t!("network.unknown_detail", server = server).into_owned())
            .child(
                v_flex()
                    .gap(px(6.0))
                    .px(px(12.0))
                    .py(px(11.0))
                    .rounded(px(RADIUS_MD))
                    .bg(palette.surface)
                    .border_1()
                    .border_color(palette.border_strong)
                    .child(quiet(
                        t!("network.fingerprint", kind = key.kind).into_owned(),
                    ))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(key.fingerprint.clone()),
                    ),
            )
            .child(quiet(t!("network.trust_detail").into_owned()));
        v_flex()
            .child(modal_header_with_icon(
                IconName::Server,
                palette.accent_text,
                t!("network.unknown"),
                cx,
            ))
            .child(body)
            .child(
                modal_footer(cx)
                    .child(
                        // An Enter too many must not trust a server.
                        SecondaryButton::new("trust-cancel", t!("common.cancel"))
                            .autofocus()
                            .on_click(cx.listener(|connect, _, _, cx| {
                                connect.unknown = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        PrimaryButton::new("trust", t!("network.trust"))
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(|connect, _, window, cx| connect.trust(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for Connect {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(key) = self.unknown.clone() {
            return self.render_unknown(&key, cx);
        }
        let ssh = self.scheme == Scheme::Sftp;
        let palette = cx.palette();
        let label = |text: String| {
            div()
                .text_size(px(12.0))
                .text_color(palette.fg_muted)
                .child(text)
        };
        let field = |text: String, state: &Entity<InputState>, cx: &App| {
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(6.0))
                .child(label(text))
                .child(text_field(state, cx))
        };
        // The second one is the guest, or the password over SSH.
        let radio = |id: &'static str, second: bool, text: String, cx: &mut Context<Self>| {
            let weak = cx.weak_entity();
            let chosen = if ssh { !self.by_key } else { self.guest };
            labelled_radio(id, chosen == second, text, &palette).on_change(move |_, _, cx| {
                let _ = weak.update(cx, |connect, cx| {
                    match ssh {
                        true => connect.by_key = !second,
                        false => connect.guest = second,
                    }
                    cx.notify();
                });
            })
        };
        let (first, second) = match ssh {
            true => (t!("network.key"), t!("network.password")),
            false => (t!("network.user"), t!("network.guest")),
        };
        let who = h_flex()
            .gap(px(20.0))
            .child(radio("as-user", false, first.into_owned(), cx))
            .child(radio("as-guest", true, second.into_owned(), cx));
        let with_password = if ssh { !self.by_key } else { !self.guest };
        let (save, sidebar) = (cx.weak_entity(), cx.weak_entity());
        let mut body = modal_body();
        if horreo_net::SSH {
            let weak = cx.weak_entity();
            let kinds = [
                (Scheme::Smb, t!("network.kind_smb")),
                (Scheme::Sftp, t!("network.kind_ssh")),
            ];
            body = body.child(h_flex().child(kinds.into_iter().fold(
                SegmentedControl::new("server-kind"),
                |control, (scheme, text)| {
                    let weak = weak.clone();
                    control.item(
                        SegmentedItem::new(text)
                            .selected(self.scheme == scheme)
                            .on_click(move |window, cx| {
                                let _ = weak.update(cx, |connect, cx| {
                                    connect.choose_scheme(scheme, window, cx)
                                });
                            }),
                    )
                },
            )));
        }
        body = body.child(field(t!("network.address").into_owned(), &self.address, cx));
        if !ssh {
            body = body.child(
                v_flex()
                    .gap(px(6.0))
                    .child(label(t!("network.found").into_owned()))
                    .child(self.render_found(cx)),
            );
        }
        body = body.child(who);
        if ssh {
            let user = field(t!("network.name").into_owned(), &self.user, cx);
            body =
                match self.by_key {
                    true => body.child(
                        v_flex()
                            .gap(px(8.0))
                            .child(h_flex().child(user))
                            .child(label(t!("network.key_detail").into_owned())),
                    ),
                    false => body.child(h_flex().items_start().gap(px(12.0)).child(user).child(
                        field(t!("network.password").into_owned(), &self.password, cx),
                    )),
                };
        } else if !self.guest {
            body = body.child(
                h_flex()
                    .items_start()
                    .gap(px(12.0))
                    .child(field(t!("network.name").into_owned(), &self.user, cx))
                    .child(field(
                        t!("network.password").into_owned(),
                        &self.password,
                        cx,
                    ))
                    .child(field(t!("network.domain").into_owned(), &self.domain, cx)),
            );
        }
        let mut options = v_flex().gap(px(8.0));
        if with_password && horreo_net::can_save() {
            options = options.child(
                labelled_checkbox("save-password", self.save, t!("network.save"), &palette)
                    .on_change(move |on, _, cx| {
                        let on = *on;
                        let _ = save.update(cx, |connect, cx| {
                            connect.save = on;
                            cx.notify();
                        });
                    }),
            );
        }
        options = options.child(
            labelled_checkbox(
                "show-in-sidebar",
                self.show_in_sidebar,
                t!("network.sidebar"),
                &palette,
            )
            .on_change(move |on, _, cx| {
                let on = *on;
                let _ = sidebar.update(cx, |connect, cx| {
                    connect.show_in_sidebar = on;
                    cx.notify();
                });
            }),
        );
        body = body.child(options);
        if let Some(error) = &self.error {
            body = body.child(InlineMessage::new(InlineMessageKind::Danger, error.clone()));
        }
        v_flex()
            .child(modal_header_with_icon(
                IconName::Server,
                palette.accent_text,
                t!("network.title"),
                cx,
            ))
            .child(body)
            .child(
                modal_footer(cx)
                    .child(
                        GhostButton::new("connect-cancel", t!("common.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        PrimaryButton::new(
                            "connect-start",
                            match self.busy {
                                true => t!("network.connecting"),
                                false => t!("network.connect"),
                            },
                        )
                        .disabled(self.busy)
                        .on_click(cx.listener(|connect, _, window, cx| connect.start(window, cx))),
                    ),
            )
            .into_any_element()
    }
}

impl AppView {
    /// Adds a server to the side bar, without its share nor its folder. Over SSH the user stays:
    /// it is part of what to connect to.
    fn keep_server(&mut self, address: &ServerAddress, cx: &mut Context<Self>) {
        let server = ServerAddress {
            user: match address.scheme {
                Scheme::Smb => None,
                Scheme::Sftp => address.user.clone(),
            },
            share: None,
            path: String::new(),
            ..address.clone()
        }
        .url();
        if !self.settings.servers.contains(&server) {
            self.settings.servers.push(server);
            self.save_settings(cx);
        }
    }

    /// The address of a share listed in [`Place::Server`].
    pub(super) fn listed_share(path: &Path) -> Option<ServerAddress> {
        ServerAddress::parse(path.to_str()?).ok()
    }
}
