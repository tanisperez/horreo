//! The side bar: the favorites, the disks, the servers and, fixed at the bottom, the trash.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::SmbAddress;
use horreo_core::crumbs::name_of;
use horreo_fs::places::{UserFolder, Volume};
use rust_i18n::t;
use telaio_ui::components::ScrollbarOverlay;

use crate::actions::ConnectToServer;
use crate::state::format;
use crate::state::place::{Place, share_name};
use crate::theme::PaletteExt;
use crate::theme::metrics::{RADIUS_SM, SIDEBAR_ICON, SIDEBAR_ROW_HEIGHT};

use super::item_icon::user_folder_icon;
use super::root::AppView;

/// The name of a standard folder in the language of the app, whatever its folder is called.
pub(super) fn user_folder_name(folder: UserFolder) -> String {
    match folder {
        UserFolder::Home => t!("place.home"),
        UserFolder::Desktop => t!("place.desktop"),
        UserFolder::Documents => t!("place.documents"),
        UserFolder::Downloads => t!("place.downloads"),
        UserFolder::Pictures => t!("place.pictures"),
        UserFolder::Music => t!("place.music"),
        UserFolder::Videos => t!("place.videos"),
    }
    .into_owned()
}

/// The name of a disk: its label, or `System` for the one of the system. Windows adds the letter.
pub(super) fn volume_name(volume: &Volume) -> String {
    let mount = volume.mount_point.to_string_lossy();
    let letter = mount.trim_end_matches('\\');
    let label = match (&volume.label, volume.system) {
        (Some(label), _) => label.clone(),
        (None, true) => t!("place.system").into_owned(),
        (None, false) if cfg!(windows) => t!("place.disk").into_owned(),
        (None, false) => name_of(&volume.mount_point),
    };
    match cfg!(windows) {
        true => format!("{label} ({letter})"),
        false => label,
    }
}

impl AppView {
    /// The icon of a place in the title bar, the tabs and the status bar.
    pub(super) fn place_icon(&self, place: &Place) -> IconName {
        match place {
            Place::Trash => IconName::Trash,
            Place::Server(_) => IconName::Server,
            Place::Folder(path) => {
                if let Some(icon) = self.glyph(path) {
                    icon
                } else if let Some(volume) = self.volume_at(path) {
                    volume_icon(volume)
                } else if share_name(path).is_some() {
                    IconName::Server
                } else {
                    IconName::Folder
                }
            }
        }
    }

    pub(super) fn volume_at(&self, path: &Path) -> Option<&Volume> {
        self.volumes
            .iter()
            .find(|volume| volume.mount_point == path)
    }

    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let place = self.tab().state.place().clone();
        let is = |path: &Path| place.folder() == Some(path);
        let mut rows: Vec<AnyElement> = vec![section(t!("sidebar.favorites"), cx)];
        for (folder, path) in &self.user_folders {
            rows.push(self.side_row(
                format!("user-{folder:?}"),
                user_folder_icon(*folder),
                user_folder_name(*folder),
                is(path),
                None,
                Place::Folder(path.clone()),
                cx,
            ));
        }
        for path in &self.settings.favorites {
            rows.push(self.side_row(
                format!("favorite-{}", path.display()),
                IconName::Folder,
                name_of(path),
                is(path),
                None,
                Place::Folder(path.clone()),
                cx,
            ));
        }
        rows.push(section(
            match cfg!(windows) {
                true => t!("sidebar.computer"),
                false => t!("sidebar.locations"),
            },
            cx,
        ));
        for volume in &self.volumes {
            let free = div()
                .flex_none()
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(px(11.0))
                .text_color(palette.fg_muted)
                .child(format::bytes(volume.available));
            rows.push(self.side_row(
                format!("volume-{}", volume.mount_point.display()),
                volume_icon(volume),
                volume_name(volume),
                is(&volume.mount_point),
                Some(free.into_any_element()),
                Place::Folder(volume.mount_point.clone()),
                cx,
            ));
        }
        rows.push(section(t!("sidebar.network"), cx));
        for server in &self.settings.servers {
            if let Ok(address) = SmbAddress::parse(server) {
                let current = matches!(&place, Place::Server(open) if open.host == address.host);
                rows.push(self.side_row(
                    format!("server-{server}"),
                    IconName::Server,
                    address.server(),
                    current,
                    None,
                    Place::Server(address),
                    cx,
                ));
            }
        }
        rows.push(
            side_row_frame(
                "connect",
                IconName::Plus,
                t!("action.connect").into(),
                false,
                cx,
            )
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ConnectToServer), cx))
            .into_any_element(),
        );
        v_flex()
            .flex_none()
            .w(px(self.sidebar_width))
            .h_full()
            .bg(palette.chrome)
            .border_r_1()
            .border_color(palette.border)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("sidebar")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.sidebar_scroll)
                            .px(px(8.0))
                            .pb(px(8.0))
                            .gap(px(1.0))
                            .children(rows),
                    )
                    .child(ScrollbarOverlay::new(&self.sidebar_scroll)),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(8.0))
                    .pt(px(6.0))
                    .pb(px(8.0))
                    .child(self.side_row(
                        "trash".to_string(),
                        IconName::Trash,
                        t!("place.trash").into_owned(),
                        place == Place::Trash,
                        None,
                        Place::Trash,
                        cx,
                    )),
            )
    }

    /// A row that goes to a place, or opens it in a new tab with Ctrl or the middle button.
    #[allow(clippy::too_many_arguments)]
    fn side_row(
        &self,
        id: String,
        icon: IconName,
        label: String,
        selected: bool,
        trailing: Option<AnyElement>,
        place: Place,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let middle = place.clone();
        let row = side_row_frame(id, icon, label.into(), selected, cx).children(trailing);
        let row = match place.folder() {
            Some(folder) => self.drop_target(row, folder, cx),
            None => row,
        };
        row.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            match event.modifiers().secondary(cx) {
                true => this.open_tab(place.clone(), cx),
                false => this.go(place.clone(), cx),
            }
            this.focus.focus(window, cx);
        }))
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _, _, cx| this.open_tab(middle.clone(), cx)),
        )
        .into_any_element()
    }
}

pub(super) fn volume_icon(volume: &Volume) -> IconName {
    match volume.removable {
        true => IconName::Usb,
        false => IconName::HardDrive,
    }
}

fn section(label: impl Into<SharedString>, cx: &App) -> AnyElement {
    div()
        .flex_none()
        .px(px(8.0))
        .pt(px(12.0))
        .pb(px(5.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.palette().fg_muted)
        .child(label.into())
        .into_any_element()
}

fn side_row_frame(
    id: impl Into<SharedString>,
    icon: IconName,
    label: SharedString,
    selected: bool,
    cx: &App,
) -> Stateful<Div> {
    let palette = cx.palette();
    let (hover, pressed) = (palette.hover, palette.pressed);
    h_flex()
        .id(ElementId::Name(id.into()))
        .flex_none()
        .w_full()
        .h(px(SIDEBAR_ROW_HEIGHT))
        .px(px(8.0))
        .gap(px(8.0))
        .items_center()
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .map(|row| match selected {
            true => row
                .bg(palette.accent_subtle)
                .text_color(palette.accent_text),
            false => row
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed)),
        })
        .child(
            Icon::new(icon)
                .flex_none()
                .with_size(px(SIDEBAR_ICON))
                .text_color(if selected {
                    palette.accent_text
                } else {
                    palette.fg_muted
                }),
        )
        .child(div().flex_1().min_w_0().truncate().child(label))
}
