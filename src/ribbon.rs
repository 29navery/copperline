use crate::language::Language;
use crate::{Action, COMMANDS, Editor, extension_action, icons::Icon};
use eframe::egui::*;

use Action::*;

#[cfg(windows)]
pub mod native;

const MENU_GAP: f32 = 8.0;
const MENU_PADDING: f32 = 4.0;
const OVERFLOW_WIDTH: f32 = 30.0;
const CENTER_AND_DRAG_SPACE: f32 = 443.0;
const LAYOUT_WIDTH: f32 = 124.0;
const WINDOW_BUTTONS_WIDTH: f32 = if cfg!(windows) { 118.0 } else { 0.0 };

const MENUS: &[(&str, &[Action])] = &[
    (
        "File",
        &[
            New, OpenFile, OpenFolder, QuickOpen, Save, SaveAs, SaveAll, Close, CloseAll, ReopenTab,
        ],
    ),
    (
        "Edit",
        &[Undo, Redo, Cut, Copy, Paste, Find, WorkspaceSearch],
    ),
    (
        "Selection",
        &[SelectAll, MoveLineUp, MoveLineDown, Complete, ToggleComment],
    ),
    (
        "View",
        &[
            CommandPalette,
            SourceControl,
            ToggleExplorer,
            ToggleWrap,
            ToggleSplit,
            FocusEditorOne,
            FocusEditorTwo,
            ToggleTheme,
            PinTab,
            MoveTabLeft,
            MoveTabRight,
            Refresh,
            Extensions,
            InstallExtension,
        ],
    ),
    ("Go", &[GoBack, GoForward, QuickOpen, GoTo, GoToDefinition]),
    (
        "Run",
        &[OpenRunAndDebug, Preview, BrowserPreview, StopPreview],
    ),
    ("Terminal", &[NewTerminal, ToggleOutput]),
    ("Help", &[CommandPalette, Keybindings, About]),
];

impl Editor {
    pub fn header(&mut self, ui: &mut Ui) {
        let mut action = None;
        let mut template = None;
        let width = ui.available_width();
        let bar_right = ui.max_rect().right();
        let mut controls = Vec::new();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding = vec2(7.0, 4.0);
            let (brand, mark) = ui.allocate_exact_size(vec2(40.0, 35.0), Sense::hover());
            ui.painter().image(
                self.artwork.ribbon.id(),
                Rect::from_center_size(brand.center(), Vec2::splat(31.0)),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            mark.on_hover_text("Copperline");

            let mut menu_right = brand.right();
            MenuBar::new().ui(ui, |ui| {
                ui.spacing_mut().item_spacing.x = MENU_GAP;
                ui.spacing_mut().button_padding.x = MENU_PADDING;
                let budget = width
                    - brand.width()
                    - WINDOW_BUTTONS_WIDTH
                    - LAYOUT_WIDTH
                    - CENTER_AND_DRAG_SPACE;
                let count = visible_menus(ui, budget);
                let mut contents = |ui: &mut Ui, name: &str, actions: &[Action]| {
                    ui.set_min_width(210.0);
                    for &item in actions {
                        if self.ribbon_menu_item(ui, item) {
                            action = Some(item);
                        }
                    }
                    if name == "File" {
                        ui.separator();
                        ui.menu_button("New from Template", |ui| {
                            for (language, label) in [
                                (Language::Html, "HTML page"),
                                (Language::Rust, "Rust program"),
                                (Language::Python, "Python script"),
                            ] {
                                if ui.button(label).clicked() {
                                    template = Some(language);
                                    ui.close();
                                }
                            }
                        });
                        ui.menu_button("Preferences", |ui| {
                            for item in [
                                Preferences,
                                Keybindings,
                                OpenSettingsFile,
                                ReloadPreferences,
                                ServerConfig,
                                ReloadServers,
                            ] {
                                if self.ribbon_menu_item(ui, item) {
                                    action = Some(item);
                                }
                            }
                        });
                    }
                    if name == "Run"
                        && let Some(preview) = &self.preview
                        && ui.button("Copy preview address").clicked()
                    {
                        ui.ctx().copy_text(preview.url());
                        ui.close();
                    }
                };
                for &(name, actions) in &MENUS[..count] {
                    let menu = ui.menu_button(name, |ui| contents(ui, name, actions));
                    controls.push(menu.response.rect);
                    menu_right = menu_right.max(menu.response.rect.right());
                }
                if count < MENUS.len() {
                    let (icon, label) = if count == 0 {
                        (Icon::Menu, "Main menu")
                    } else {
                        (Icon::More, "More menus")
                    };
                    let menu =
                        ui.menu_button(RichText::new(icon.glyph()).font(Icon::font(16.0)), |ui| {
                            ui.set_min_width(140.0);
                            for &(name, actions) in &MENUS[count..] {
                                ui.menu_button(name, |ui| contents(ui, name, actions));
                            }
                        });
                    controls.push(menu.response.rect);
                    menu_right = menu_right.max(menu.response.rect.right());
                    menu.response
                        .widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
                    menu.response.on_hover_text(label);
                }
            });

            let reserved = WINDOW_BUTTONS_WIDTH + if width >= 840.0 { LAYOUT_WIDTH } else { 0.0 };
            let middle = Rect::from_min_max(
                pos2(menu_right + 9.0, brand.top()),
                pos2(bar_right - reserved, brand.bottom()),
            );
            if middle.width() > 76.0 {
                let navigation = middle.width() >= 224.0;
                let group_width =
                    (middle.width() - 56.0).min(if navigation { 564.0 } else { 510.0 });
                let group =
                    Rect::from_center_size(middle.center(), vec2(group_width, middle.height()));
                let mut center = ui.new_child(
                    UiBuilder::new()
                        .id_salt("ribbon_center")
                        .max_rect(group)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                center.set_clip_rect(middle.intersect(ui.clip_rect()));
                if self.ribbon_center(&mut center, group_width, navigation, &mut controls) {
                    action = Some(QuickOpen);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if cfg!(windows) {
                    let max = ui.input(|input| input.viewport().maximized.unwrap_or(false));
                    for (icon, label, command) in [
                        (Icon::Close, "Close window", ViewportCommand::Close),
                        (
                            if max { Icon::Restore } else { Icon::Maximize },
                            if max {
                                "Restore window"
                            } else {
                                "Maximize window"
                            },
                            ViewportCommand::Maximized(!max),
                        ),
                        (
                            Icon::Minimize,
                            "Minimize window",
                            ViewportCommand::Minimized(true),
                        ),
                    ] {
                        let button = self.ribbon_icon(ui, icon, label, 36.0, true, false);
                        controls.push(button.rect);
                        if button.clicked() {
                            ui.ctx().send_viewport_cmd(command);
                        }
                    }
                }
                if width >= 840.0 {
                    for (icon, label, item, active) in [
                        (
                            Icon::Split,
                            "Toggle split editor",
                            ToggleSplit,
                            self.split.is_some(),
                        ),
                        (
                            Icon::Terminal,
                            "Toggle terminal",
                            ToggleOutput,
                            self.output_visible,
                        ),
                        (
                            Icon::Sidebar,
                            "Toggle sidebar",
                            ToggleExplorer,
                            self.explorer,
                        ),
                        (
                            Icon::Preview,
                            "Live Preview",
                            Preview,
                            self.preview.is_some(),
                        ),
                    ] {
                        let button = self.ribbon_icon(
                            ui,
                            icon,
                            label,
                            28.0,
                            self.menu_action_enabled(item),
                            active,
                        );
                        controls.push(button.rect);
                        if button.clicked() {
                            action = Some(item);
                        }
                    }
                }
            });
        });
        #[cfg(windows)]
        native::update_hit_test(ui.ctx(), ui.clip_rect(), controls);
        if let Some(action) = action {
            self.dispatch(action, ui.ctx());
        }
        if let Some(language) = template {
            let starter = match language {
                Language::Python => {
                    "def main():\n    $0\n\n\nif __name__ == \"__main__\":\n    main()\n"
                }
                _ => language.starters()[0].1,
            };
            self.new_document(language, starter);
        }
    }

    fn ribbon_center(
        &mut self,
        ui: &mut Ui,
        width: f32,
        navigation: bool,
        controls: &mut Vec<Rect>,
    ) -> bool {
        ui.spacing_mut().item_spacing.x = 3.0;
        if navigation {
            for (icon, item, label) in [
                (Icon::Back, GoBack, "Go back"),
                (Icon::Forward, GoForward, "Go forward"),
            ] {
                let button =
                    self.ribbon_icon(ui, icon, label, 24.0, self.menu_action_enabled(item), false);
                controls.push(button.rect);
                if button.clicked() {
                    self.dispatch(item, ui.ctx());
                }
            }
        }
        let workspace = self
            .root
            .as_deref()
            .and_then(|path| path.file_name())
            .map_or_else(|| "Search files".into(), |name| name.to_string_lossy());
        let box_width = width - if navigation { 54.0 } else { 0.0 };
        let (rect, response) = ui.allocate_exact_size(vec2(box_width, 26.0), Sense::click());
        controls.push(rect);
        let painter = ui.painter_at(rect);
        painter.rect(
            rect,
            6.0,
            if response.hovered() {
                self.theme.tint
            } else {
                self.theme.paper
            },
            Stroke::new(1.0_f32, self.theme.line),
            StrokeKind::Inside,
        );
        painter.text(
            rect.left_center() + vec2(9.0, 0.0),
            Align2::LEFT_CENTER,
            Icon::Search.glyph(),
            Icon::font(14.0),
            self.theme.muted,
        );
        painter.with_clip_rect(rect.shrink2(vec2(6.0, 1.0))).text(
            rect.left_center() + vec2(28.0, 0.0),
            Align2::LEFT_CENTER,
            workspace.as_ref(),
            FontId::proportional(13.0),
            self.theme.ink,
        );
        response.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                true,
                format!("Quick Open · {workspace}"),
            )
        });
        response.on_hover_text("Quick Open · Ctrl+P").clicked()
    }

    fn ribbon_menu_item(&self, ui: &mut Ui, item: Action) -> bool {
        let &(_, title, _) = COMMANDS
            .iter()
            .find(|(action, _, _)| *action == item)
            .unwrap();
        let picked = ui
            .add_enabled(
                self.menu_action_enabled(item),
                Button::new(title).shortcut_text(self.shortcut_text(item)),
            )
            .clicked();
        if picked {
            ui.close();
        }
        picked
    }

    pub(super) fn shortcut_text(&self, action: Action) -> &str {
        self.prefs
            .keybindings
            .iter()
            .find(|(id, _)| extension_action(id) == Some(action))
            .map_or_else(
                || {
                    COMMANDS
                        .iter()
                        .find(|(item, _, _)| *item == action)
                        .unwrap()
                        .2
                },
                |(_, key)| key.as_str(),
            )
    }

    fn ribbon_icon(
        &self,
        ui: &mut Ui,
        icon: Icon,
        label: &str,
        width: f32,
        enabled: bool,
        active: bool,
    ) -> Response {
        let color = if !enabled {
            self.theme.muted.gamma_multiply(0.45)
        } else if active {
            self.theme.accent
        } else {
            self.theme.ink
        };
        let response = ui.add_enabled(
            enabled,
            Button::new(
                RichText::new(icon.glyph())
                    .font(Icon::font(16.0))
                    .color(color),
            )
            .frame(active)
            .min_size(vec2(width, 30.0)),
        );
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
        response.on_hover_text(label)
    }
}

fn visible_menus(ui: &Ui, budget: f32) -> usize {
    let font = TextStyle::Button.resolve(ui.style());
    let mut total = 0.0;
    let mut with_overflow = 0;
    for (index, &(label, _)) in MENUS.iter().enumerate() {
        let gap = if index == 0 { 0.0 } else { MENU_GAP };
        total += ui
            .painter()
            .layout_no_wrap(label.into(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
            + MENU_PADDING * 2.0
            + gap;
        if total + MENU_GAP + OVERFLOW_WIDTH <= budget {
            with_overflow = index + 1;
        }
    }
    if total <= budget {
        MENUS.len()
    } else {
        with_overflow
    }
}
