//! The Settings modal (`Ctrl+,`). Every control applies its change at once and saves it.

use gpui_kit::assets::IconName;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::crumbs::name_of;
use horreo_core::{Scheme, ServerAddress};
use horreo_desktop::terminals::{self, Terminal};
use horreo_desktop::{DesktopError, State, folders, shortcut};
use horreo_net::Support;
use rust_i18n::t;
use telaio_ui::components::{
    GhostButton, IconButton, LabeledRow, NumberStepper, SearchableSelect, SecondaryButton,
    SectionHeading, SegmentedControl, SegmentedItem, SelectHandle, SelectOption,
    SettingsCategory as NavCategory, SettingsLayout, ThemeCard, ThemePicker, on_pick, pick,
    select_state, set_options, settings_dialog, switch_halo,
};
use telaio_ui::fonts::font_options;

use crate::state::locale::{self, LanguageChoice};
use crate::state::settings::{
    self, Settings, SettingsCategory, ThemeChoice, UI_FONT_SIZE_RANGE, UI_FONT_SIZE_STEP, ViewMode,
};
use crate::theme::{self, PaletteExt};

use super::logo::logo;
use super::root::AppView;
use super::title_bar::view_icon;

const ABOUT_ICON: f32 = 48.0;
const SELECT_WIDTH: f32 = 200.0;
const TERMINAL_WIDTH: f32 = 240.0;
const BUNDLED_FONT: &str = "Geist";
/// The option of the terminal of the system. The settings keep an empty text for it.
const AUTOMATIC: &str = "automatic";

/// What the modal needs while it is open.
#[derive(Default)]
pub struct SettingsPage {
    category: SettingsCategory,
    scroll: ScrollHandle,
    selects: Option<Selects>,
    /// Win+E or Meta+E, and the application of the folders. `None` until the system answers.
    shortcut: Option<State>,
    /// The shortcut changes when the user signs in again, on Windows.
    shortcut_waits: bool,
    folders: Option<State>,
    /// The installed terminals and the name of the one of the system.
    terminals: (Vec<Terminal>, Option<String>),
}

struct Selects {
    language: SelectHandle,
    font: SelectHandle,
    terminal: SelectHandle,
    installed: Vec<String>,
    _picked: [Subscription; 3],
}

/// One of the integrations with the desktop.
#[derive(Clone, Copy)]
enum Integration {
    Shortcut,
    Folders,
}

impl AppView {
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        self.settings_page.scroll.set_offset(Point::default());
        self.settings_page.selects = Some(self.new_selects(window, cx));
        self.read_integrations(cx);
        self.read_terminals(window, cx);
        let weak = cx.weak_entity();
        window.open_dialog(cx, move |dialog, window, _| {
            let weak = weak.clone();
            settings_dialog(dialog, window, move |_, cx| {
                weak.upgrade().map_or_else(
                    || div().into_any_element(),
                    |view| view.update(cx, |view, cx| view.render_settings(cx)),
                )
            })
        });
    }

    fn new_selects(&self, window: &mut Window, cx: &mut Context<Self>) -> Selects {
        let installed = cx.text_system().all_font_names();
        let language = select_state(
            languages(),
            Some(language_key(self.settings.language)),
            false,
            window,
            cx,
        );
        let font = select_state(
            fonts(&installed, &self.settings.ui_font),
            Some(&self.settings.ui_font),
            true,
            window,
            cx,
        );
        let terminal = select_state(
            self.terminal_options(),
            Some(self.terminal_key()),
            false,
            window,
            cx,
        );
        let terminal_picked = on_pick(&terminal, window, cx, |view, id, _, cx| {
            view.settings.terminal = match id {
                AUTOMATIC => String::new(),
                id => id.to_string(),
            };
            view.save_settings(cx);
        });
        let language_picked = on_pick(&language, window, cx, |view, key, window, cx| {
            if let Some(choice) = LanguageChoice::parse(key) {
                view.set_language(choice, window, cx);
            }
        });
        let font_picked = on_pick(&font, window, cx, |view, name, window, cx| {
            let name = name.to_string();
            view.change(window, cx, |settings| settings.ui_font = name);
        });
        Selects {
            language,
            font,
            terminal,
            installed,
            _picked: [language_picked, font_picked, terminal_picked],
        }
    }

    fn set_language(
        &mut self,
        choice: LanguageChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        locale::apply(locale::resolve(choice));
        self.change(window, cx, |settings| settings.language = choice);
        self.relabel_selects(window, cx);
    }

    /// The lists in the language of now, with the values of now.
    fn relabel_selects(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(selects) = &self.settings_page.selects {
            let font = &self.settings.ui_font;
            set_options(&selects.language, languages(), false, window, cx);
            let key = language_key(self.settings.language);
            pick(&selects.language, key, window, cx);
            let options = fonts(&selects.installed, font);
            set_options(&selects.font, options, true, window, cx);
            pick(&selects.font, font, window, cx);
            let options = self.terminal_options();
            set_options(&selects.terminal, options, false, window, cx);
            pick(&selects.terminal, self.terminal_key(), window, cx);
        }
    }

    /// Changes the settings, applies them to everything that reads them and saves them.
    pub(super) fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Settings),
    ) {
        change(&mut self.settings);
        theme::apply_settings(cx, &self.settings);
        telaio_ui::ThemeChoice::from(self.settings.theme).apply(Some(window), cx);
        let check = self.settings.check_updates;
        self.updater
            .update(cx, |updater, cx| updater.set_check_setting(check, cx));
        for tab in &mut self.tabs {
            tab.state.set_show_hidden(self.settings.show_hidden);
        }
        self.save_settings(cx);
        cx.refresh_windows();
        cx.notify();
    }

    fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |settings| {
            // What the user collected and what the modal does not show are not preferences.
            *settings = Settings {
                favorites: std::mem::take(&mut settings.favorites),
                servers: std::mem::take(&mut settings.servers),
                server_names: std::mem::take(&mut settings.server_names),
                log_level: settings.log_level,
                icon_size: settings.icon_size,
                show_sidebar: settings.show_sidebar,
                ..Settings::default()
            }
        });
        locale::apply(locale::resolve(self.settings.language));
        self.relabel_selects(window, cx);
    }

    /// The one of the system first, with its name when it is known.
    fn terminal_options(&self) -> Vec<SelectOption> {
        let (terminals, automatic) = &self.settings_page.terminals;
        let label = match automatic {
            Some(name) => t!("settings.terminal.automatic_name", name = name.as_str()),
            None => t!("settings.terminal.automatic"),
        };
        std::iter::once(SelectOption::new(AUTOMATIC, label.into_owned()))
            .chain(
                terminals
                    .iter()
                    .map(|terminal| SelectOption::new(terminal.id.clone(), terminal.name.clone())),
            )
            .collect()
    }

    /// The option of the terminal that opens: one no longer installed gives way to the automatic.
    fn terminal_key(&self) -> &str {
        let chosen = &self.settings.terminal;
        let (terminals, _) = &self.settings_page.terminals;
        match terminals.iter().any(|terminal| terminal.id == *chosen) {
            true => chosen,
            false => AUTOMATIC,
        }
    }

    fn read_terminals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let languages = vec![rust_i18n::locale().to_string()];
        let read = cx.background_spawn(async move { terminals::installed(&languages) });
        cx.spawn_in(window, async move |this, cx| {
            let found = read.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.settings_page.terminals = found;
                view.relabel_selects(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn read_integrations(&mut self, cx: &mut Context<Self>) {
        let read = cx.background_spawn(async {
            (
                shortcut::state(),
                shortcut::waits_for_sign_in(),
                folders::state(),
            )
        });
        cx.spawn(async move |this, cx| {
            let (shortcut, waits, folders) = read.await;
            let _ = this.update(cx, |view, cx| {
                view.settings_page.shortcut = Some(shortcut);
                view.settings_page.shortcut_waits = waits;
                view.settings_page.folders = Some(folders);
                cx.notify();
            });
        })
        .detach();
    }

    fn set_integration(
        &mut self,
        integration: Integration,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let set = cx.background_spawn(async move {
            match integration {
                Integration::Shortcut => shortcut::set(on),
                Integration::Folders => folders::set(on),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = set.await;
            let _ = this.update_in(cx, |view, window, cx| {
                if let Err(error) = result {
                    log::warn!("the desktop could not be changed: {error}");
                    let text = match error {
                        DesktopError::NotInstalled => t!("settings.system.not_installed"),
                        error => t!("settings.system.failed", error = error.to_string()),
                    };
                    Self::notify_error(text.into_owned(), window, cx);
                }
                // What the system says now, whatever was asked.
                view.read_integrations(cx);
            });
        })
        .detach();
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let category = self.settings_page.category;
        let sections = match category {
            SettingsCategory::Appearance => self.appearance_sections(cx),
            SettingsCategory::Views => self.view_sections(cx),
            SettingsCategory::Sidebar => self.sidebar_sections(cx),
            SettingsCategory::Network => self.network_sections(cx),
            SettingsCategory::System => self.system_sections(cx),
            SettingsCategory::About => self.about_sections(cx),
        };
        let selected = SettingsCategory::ALL
            .iter()
            .position(|other| *other == category)
            .unwrap_or(0);
        let weak = cx.weak_entity();
        let path = settings::settings_path();
        let shown = path.as_deref().map(shorten).unwrap_or_default();
        let mono = cx.theme().mono_font_family.clone();
        let reset = cx.weak_entity();
        SettingsLayout::new("settings")
            .title(t!("settings.title"))
            .categories(SettingsCategory::ALL.map(|category| {
                let icon = match category {
                    SettingsCategory::Appearance => IconName::Palette,
                    SettingsCategory::Views => IconName::LayoutGrid,
                    SettingsCategory::Sidebar => IconName::PanelLeft,
                    SettingsCategory::Network => IconName::Server,
                    SettingsCategory::System => IconName::Monitor,
                    SettingsCategory::About => IconName::Info,
                };
                NavCategory::new(icon, category.label())
            }))
            .selected(selected)
            .on_select(move |index, _, cx| {
                let _ = weak.update(cx, |view, cx| {
                    if let Some(category) = SettingsCategory::ALL.get(index) {
                        view.settings_page.category = *category;
                        view.settings_page.scroll.set_offset(Point::default());
                        cx.notify();
                    }
                });
            })
            .scroll_handle(self.settings_page.scroll.clone())
            .heading(category.label())
            .sections(sections)
            .footer(
                div()
                    .font_family(mono)
                    .text_size(px(11.5))
                    .text_color(cx.palette().fg_muted)
                    .max_w(px(240.0))
                    .truncate()
                    .child(shown),
                h_flex()
                    .gap(px(8.0))
                    .child(
                        GhostButton::new("settings-reset", t!("settings.reset")).on_click(
                            move |_, window, cx| {
                                let _ =
                                    reset.update(cx, |view, cx| view.reset_settings(window, cx));
                            },
                        ),
                    )
                    .children(path.map(|path| {
                        SecondaryButton::new("settings-file", t!("settings.open_file"))
                            .icon(IconName::ExternalLink)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                // A first run has not written it yet.
                                settings::save_settings(&view.settings);
                                view.open_file(path.clone(), window, cx);
                            }))
                    })),
            )
            .into_any_element()
    }

    fn appearance_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = &self.settings;
        let cards = [
            (ThemeChoice::System, "theme-system"),
            (ThemeChoice::Light, "theme-light"),
            (ThemeChoice::Dark, "theme-dark"),
        ]
        .map(|(choice, id)| {
            ThemeCard::new(id, choice.into())
                .selected(choice == settings.theme)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.change(window, cx, |settings| settings.theme = choice)
                }))
        });
        let weak = cx.weak_entity();
        let picker = ThemePicker::new("settings-color-theme", settings.color_theme).on_select(
            move |theme, window, cx| {
                let _ = weak.update(cx, |view, cx| {
                    view.change(window, cx, |settings| settings.color_theme = theme)
                });
            },
        );
        let weak = cx.weak_entity();
        let size = NumberStepper::new("settings-font-size", settings.ui_font_size)
            .step(UI_FONT_SIZE_STEP)
            .range(*UI_FONT_SIZE_RANGE.start(), *UI_FONT_SIZE_RANGE.end())
            .format(|value| format!("{value} px"))
            .on_change(move |value, window, cx| {
                let _ = weak.update(cx, |view, cx| {
                    view.change(window, cx, |settings| settings.ui_font_size = value)
                });
            });
        let mut rows = section(None);
        if let Some(selects) = &self.settings_page.selects {
            rows = rows
                .child(
                    LabeledRow::new(
                        t!("settings.language"),
                        SearchableSelect::new("settings-language", &selects.language)
                            .width(SELECT_WIDTH),
                    )
                    .description(t!("settings.language_detail")),
                )
                .child(LabeledRow::new(
                    t!("settings.font"),
                    SearchableSelect::new("settings-font", &selects.font).width(SELECT_WIDTH),
                ));
        }
        rows = rows
            .child(LabeledRow::new(t!("settings.font_size"), size))
            .child(
                LabeledRow::new(
                    t!("settings.themed_folders"),
                    self.toggle("themed-folders", settings.themed_folders, cx, |s, on| {
                        s.themed_folders = on
                    }),
                )
                .description(t!("settings.themed_folders_detail")),
            );
        if cfg!(target_os = "linux") {
            rows = rows.child(LabeledRow::new(
                t!("settings.rounded_corners"),
                self.toggle("rounded-corners", settings.rounded_corners, cx, |s, on| {
                    s.rounded_corners = on
                }),
            ));
        }
        vec![
            section(Some(t!("settings.mode").into()))
                .child(h_flex().gap(px(12.0)).children(cards))
                .into_any_element(),
            section(Some(t!("settings.color_theme").into()))
                .child(picker)
                .into_any_element(),
            rows.into_any_element(),
        ]
    }

    fn view_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = &self.settings;
        let weak = cx.weak_entity();
        let views = ViewMode::ALL.into_iter().fold(
            SegmentedControl::new("settings-view"),
            |control, view| {
                let weak = weak.clone();
                control.item(
                    SegmentedItem::new(view.label())
                        .icon(view_icon(view))
                        .icon_only(true)
                        .selected(view == settings.view)
                        .on_click(move |window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.change(window, cx, |settings| settings.view = view)
                            });
                        }),
                )
            },
        );
        vec![
            section(None)
                .child(
                    LabeledRow::new(t!("settings.view"), views)
                        .description(t!("settings.view_detail")),
                )
                .child(LabeledRow::new(
                    t!("action.show_hidden"),
                    self.toggle("show-hidden", settings.show_hidden, cx, |s, on| {
                        s.show_hidden = on
                    }),
                ))
                .child(
                    LabeledRow::new(
                        t!("settings.confirm_trash"),
                        self.toggle("confirm-trash", settings.confirm_trash, cx, |s, on| {
                            s.confirm_trash = on
                        }),
                    )
                    .description(t!("settings.confirm_trash_detail")),
                )
                .into_any_element(),
        ]
    }

    fn sidebar_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut list = section(Some(t!("sidebar.favorites").into()));
        if self.settings.favorites.is_empty() {
            list = list.child(muted(t!("settings.no_favorites"), cx));
        }
        for (index, path) in self.settings.favorites.iter().enumerate() {
            list = list.child(
                LabeledRow::new(
                    name_of(path),
                    IconButton::new(("remove-favorite", index), IconName::X)
                        .tooltip(t!("action.remove_favorite"))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.change(window, cx, |settings| {
                                settings.favorites.remove(index);
                            })
                        })),
                )
                .description(shorten(path)),
            );
        }
        vec![
            section(None)
                .child(LabeledRow::new(
                    t!("action.sidebar"),
                    self.toggle("show-sidebar", self.settings.show_sidebar, cx, |s, on| {
                        s.show_sidebar = on
                    }),
                ))
                .into_any_element(),
            list.into_any_element(),
        ]
    }

    fn network_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut servers = section(Some(t!("settings.servers").into()));
        if self.settings.servers.is_empty() {
            servers = servers.child(muted(t!("settings.no_servers"), cx));
        }
        for (index, server) in self.settings.servers.iter().enumerate() {
            let name = ServerAddress::parse(server).map_or_else(
                |_| server.clone(),
                |found| self.settings.server_name(&found),
            );
            let gone = server.clone();
            servers = servers.child(
                LabeledRow::new(
                    name,
                    IconButton::new(("remove-server", index), IconName::X)
                        .tooltip(t!("network.remove"))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.change(window, cx, |settings| {
                                settings.remove_server(&gone);
                            })
                        })),
                )
                .description(server.clone()),
            );
        }
        servers = servers.child(
            h_flex().child(
                SecondaryButton::new("settings-connect", t!("action.connect"))
                    .icon(IconName::Plus)
                    .on_click(cx.listener(|view, _, window, cx| {
                        window.close_dialog(cx);
                        view.open_connect(None, None, window, cx);
                    })),
            ),
        );
        let mut sections = Vec::new();
        if cfg!(target_os = "linux") {
            let state = match horreo_net::support(Scheme::Smb) {
                Support::Ready => t!("settings.gvfs_ready"),
                Support::MissingGvfs => t!("settings.gvfs_missing"),
                Support::MissingSmb => t!("settings.gvfs_missing_smb"),
            };
            sections.push(
                section(Some("GVfs".into()))
                    .child(muted(state, cx))
                    .into_any_element(),
            );
        }
        sections.push(servers.into_any_element());
        sections
    }

    fn system_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = section(Some(t!("settings.system.file_manager").into()));
        let page = &self.settings_page;
        let integrations = [
            (
                Integration::Shortcut,
                "win-e",
                page.shortcut,
                match cfg!(windows) {
                    true => t!("settings.system.win_e"),
                    false => t!("settings.system.meta_e"),
                },
                match page.shortcut_waits {
                    true => t!("settings.system.shortcut_waits"),
                    false => t!("settings.system.shortcut_detail"),
                },
            ),
            (
                Integration::Folders,
                "open-folders",
                page.folders,
                t!("settings.system.folders"),
                t!("settings.system.folders_detail"),
            ),
        ];
        let mut any = false;
        for (integration, id, state, label, detail) in integrations {
            // Not shown until the system answers, nor where it does not exist.
            let Some(on) = state.filter(|state| *state != State::Unsupported) else {
                continue;
            };
            any = true;
            let weak = cx.weak_entity();
            let switch = switch_halo(
                SharedString::from(format!("{id}-halo")),
                Switch::new(id)
                    .checked(on == State::On)
                    .on_click(move |on, window, cx| {
                        let on = *on;
                        let _ = weak.update(cx, |view, cx| {
                            view.set_integration(integration, on, window, cx)
                        });
                    }),
                &cx.palette(),
            );
            rows = rows.child(LabeledRow::new(label, switch).description(detail));
        }
        if !any && page.shortcut.is_some() {
            rows = rows.child(muted(t!("settings.system.unsupported"), cx));
        }
        let mut sections = vec![
            rows.into_any_element(),
            section(Some(t!("settings.keyboard").into()))
                .child(LabeledRow::new(
                    t!("action.shortcuts"),
                    SecondaryButton::new("settings-shortcuts", t!("settings.see_shortcuts"))
                        .icon(IconName::Keyboard)
                        .on_click(cx.listener(|view, _, window, cx| {
                            window.close_dialog(cx);
                            view.open_shortcuts(window, cx);
                        })),
                ))
                .into_any_element(),
        ];
        if let Some(selects) = &self.settings_page.selects {
            let select =
                SearchableSelect::new("settings-terminal", &selects.terminal).width(TERMINAL_WIDTH);
            sections.push(
                section(Some(t!("settings.terminal").into()))
                    .child(
                        LabeledRow::new(t!("action.terminal"), select)
                            .description(t!("settings.terminal.detail")),
                    )
                    .into_any_element(),
            );
        }
        sections
    }

    fn about_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let palette = cx.palette();
        let mono = cx.theme().mono_font_family.clone();
        let identity = &horreo_cli::IDENTITY;
        let header = h_flex()
            .items_center()
            .gap(px(14.0))
            .child(logo(ABOUT_ICON))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(identity.name),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap(px(4.0))
                            .text_color(palette.fg_muted)
                            .child(t!("about.version"))
                            .child(
                                div()
                                    .font_family(mono)
                                    .text_color(palette.fg)
                                    .child(horreo_cli::version_label()),
                            )
                            .child(format!(
                                "\u{b7} {} {}",
                                std::env::consts::OS,
                                std::env::consts::ARCH
                            )),
                    )
                    .child(
                        h_flex()
                            .gap(px(4.0))
                            .text_size(px(12.0))
                            .text_color(palette.fg_muted)
                            .child(t!("about.design_system"))
                            .child(
                                div()
                                    .id("about-telaio")
                                    .cursor_pointer()
                                    .text_color(palette.accent_text)
                                    .hover(|style| style.underline())
                                    .active(|style| style.opacity(0.7))
                                    .child("telaio")
                                    .on_click(|_, _, cx| cx.open_url(telaio_ui::REPOSITORY)),
                            )
                            .child(telaio_ui::VERSION),
                    ),
            )
            .child(
                SecondaryButton::new("about-github", "GitHub")
                    .icon(Icon::new(IconName::Github))
                    .on_click(|_, _, cx| cx.open_url(horreo_cli::IDENTITY.repository)),
            );
        let mut updates = section(Some(t!("about.updates").into()));
        if self.updater.read(cx).enabled() {
            updates = updates
                .child(LabeledRow::new(
                    t!("about.check"),
                    self.toggle("check-updates", self.settings.check_updates, cx, |s, on| {
                        s.check_updates = on
                    }),
                ))
                .child(LabeledRow::new(
                    t!("action.check_updates"),
                    SecondaryButton::new("check-now", t!("about.check_now"))
                        .icon(IconName::RefreshCw)
                        .on_click(
                            cx.listener(|view, _, window, cx| view.check_for_updates(window, cx)),
                        ),
                ));
        }
        updates = updates
            .child(LabeledRow::new(
                t!("about.show_whats_new"),
                self.toggle(
                    "show-whats-new",
                    self.settings.show_whats_new,
                    cx,
                    |s, on| s.show_whats_new = on,
                ),
            ))
            .child(LabeledRow::new(
                t!("action.whats_new"),
                SecondaryButton::new("about-notes", t!("about.notes"))
                    .icon(IconName::FileText)
                    .on_click(cx.listener(|view, _, window, cx| {
                        window.close_dialog(cx);
                        view.open_whats_new(window, cx);
                    })),
            ));
        vec![header.into_any_element(), updates.into_any_element()]
    }

    /// A switch that sets one field.
    fn toggle(
        &self,
        id: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        set: fn(&mut Settings, bool),
    ) -> impl IntoElement + use<> {
        let weak = cx.weak_entity();
        switch_halo(
            SharedString::from(format!("{id}-halo")),
            Switch::new(id).checked(on).on_click(move |on, window, cx| {
                let on = *on;
                let _ = weak.update(cx, |view, cx| {
                    view.change(window, cx, |settings| set(settings, on))
                });
            }),
            &cx.palette(),
        )
    }
}

fn section(title: Option<SharedString>) -> Div {
    v_flex()
        .gap(px(14.0))
        .children(title.map(SectionHeading::new))
}

fn muted(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_color(cx.palette().fg_muted).child(text.into())
}

/// `~/dev` for a path under the home folder.
fn shorten(path: &std::path::Path) -> String {
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(|p| p.to_path_buf())) {
        Some(inside) => std::path::Path::new("~").join(inside).display().to_string(),
        None => path.display().to_string(),
    }
}

fn language_key(choice: LanguageChoice) -> &'static str {
    choice.language().map_or("auto", |language| language.code())
}

fn languages() -> Vec<SelectOption> {
    LanguageChoice::ALL
        .into_iter()
        .map(|choice| {
            let label = match choice.language() {
                Some(language) => language.native_name().to_string(),
                None => t!("settings.automatic").into_owned(),
            };
            SelectOption::new(language_key(choice), label)
        })
        .collect()
}

fn fonts(installed: &[String], current: &str) -> Vec<SelectOption> {
    font_options(BUNDLED_FONT, installed, current)
        .into_iter()
        .map(|name| {
            let label = match name == BUNDLED_FONT {
                true => t!("settings.font_bundled", name = name.as_str()).into_owned(),
                false => name.clone(),
            };
            SelectOption::new(name, label)
        })
        .collect()
}
