use crate::{
    Action, COMMANDS, EXTENSION_ACTIONS, Editor, Theme, editor_selection, extension_action,
    extension_runtime, extensions, gallery, highlight,
};
use eframe::egui::*;
use std::{io, path::PathBuf, sync::mpsc, thread};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Editor,
    Preferences,
    Keybindings,
    Extensions,
}

#[derive(Default)]
pub struct State {
    pub page: Page,
    query: String,
    extensions_query: String,
    browsing: bool,
    gallery_query: String,
    gallery_results: Vec<gallery::Entry>,
    gallery_request: Option<mpsc::Receiver<io::Result<Vec<gallery::Entry>>>>,
    selected: Option<String>,
    binding: Option<(String, String)>,
    import: Option<mpsc::Receiver<io::Result<extensions::Extension>>>,
    registry_error: Option<String>,
    message: String,
}

impl State {
    pub fn new(registry_error: Option<String>) -> Self {
        Self {
            registry_error,
            ..Self::default()
        }
    }
}

#[derive(Clone)]
pub enum Invocation {
    Core(Action),
    Extension { package: String, command: String },
}

impl Editor {
    pub fn apply_preferences(&mut self, ctx: &Context) {
        self.theme = if self.prefs.theme == "light" {
            Theme::LIGHT
        } else {
            Theme::DARK
        };
        if let Some(imported) = self.extensions.theme(&self.prefs.theme) {
            let mut palette = if imported.dark {
                Theme::DARK
            } else {
                Theme::LIGHT
            };
            let color = |name: &str, default: Color32| {
                imported
                    .colors
                    .get(name)
                    .and_then(|color| highlight::parse_color(color))
                    .unwrap_or(default)
            };
            palette.paper = color("editor.background", palette.paper);
            palette.panel = color("sideBar.background", palette.panel);
            palette.ink = color("editor.foreground", palette.ink);
            palette.muted = color("descriptionForeground", palette.muted);
            palette.line = color("sideBar.border", palette.line);
            palette.accent = color("editorCursor.foreground", palette.accent);
            palette.tint = color("list.activeSelectionBackground", palette.tint);
            palette.selection = color("editor.selectionBackground", palette.selection);
            self.theme = palette;
        }
        self.theme.apply(ctx);
        self.highlighter
            .configure(self.theme, &self.prefs, &self.extensions);
        ctx.request_repaint();
    }

    pub fn save_preferences(&mut self, ctx: &Context) {
        if let Err(error) = self.prefs.save() {
            self.status = format!("Could not save Preferences: {error}");
        }
        self.apply_preferences(ctx);
    }

    pub fn show_page(&mut self, page: Page, ctx: &Context) {
        if page != Page::Editor {
            self.source_control.close_diff();
        }
        self.bench.page = page;
        self.completion = None;
        self.snippet_session = None;
        if page == Page::Editor {
            self.focus_editor = true;
        }
        ctx.request_repaint();
    }

    pub fn activity(&mut self, ui: &mut Ui) {
        use crate::icons::Icon;
        let theme = self.theme;
        ui.vertical_centered(|ui| {
            for (symbol, tip, active, action) in [
                (
                    Icon::Files,
                    "Files",
                    self.bench.page == Page::Editor
                        && self.explorer
                        && !self.search_mode
                        && self.sidebar_placeholder.is_none(),
                    None,
                ),
                (
                    Icon::Search,
                    "Search workspace · Ctrl+Shift+F",
                    self.bench.page == Page::Editor && self.search_mode,
                    Some(Action::WorkspaceSearch),
                ),
            ] {
                if activity_button(ui, symbol, tip, active, theme).clicked() {
                    if let Some(action) = action {
                        self.dispatch(action, ui.ctx());
                    } else if active {
                        self.explorer = false;
                    } else {
                        self.show_page(Page::Editor, ui.ctx());
                        self.explorer = true;
                        self.search_mode = false;
                        self.sidebar_placeholder = None;
                    }
                }
            }
            for (symbol, title) in [
                (Icon::SourceControl, crate::source_control::TITLE),
                (Icon::Debug, "Run and Debug"),
            ] {
                let active = self.bench.page == Page::Editor
                    && self.explorer
                    && self.sidebar_placeholder == Some(title);
                if activity_button(ui, symbol, title, active, theme).clicked() {
                    self.show_placeholder(title, !active, ui.ctx());
                }
            }
            if activity_button(
                ui,
                Icon::Extensions,
                "Extensions · Ctrl+Shift+X",
                self.bench.page == Page::Extensions,
                theme,
            )
            .clicked()
            {
                self.dispatch(Action::Extensions, ui.ctx());
            }
        });
        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
            if activity_button(
                ui,
                Icon::Settings,
                "Preferences · Ctrl+,",
                matches!(self.bench.page, Page::Preferences | Page::Keybindings),
                theme,
            )
            .clicked()
            {
                self.dispatch(Action::Preferences, ui.ctx());
            }
        });
    }

    pub(super) fn show_placeholder(&mut self, title: &'static str, visible: bool, ctx: &Context) {
        self.show_page(Page::Editor, ctx);
        self.search_mode = false;
        self.explorer = visible;
        self.sidebar_placeholder = visible.then_some(title);
    }

    pub fn preferences_view(&mut self, ui: &mut Ui) {
        let before = self.prefs.clone();
        self.page_header(ui, "Preferences");
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.bench.query)
                    .hint_text("Search preferences")
                    .desired_width(245.0),
            );
            if ui.button("Settings JSON").clicked() {
                self.dispatch(Action::OpenSettingsFile, ui.ctx());
            }
            if ui.button("Keyboard shortcuts").clicked() {
                self.show_page(Page::Keybindings, ui.ctx());
            }
            if ui.button("Import VS Code settings…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("VS Code settings", &["json", "jsonc", "code-workspace"])
                    .pick_file()
            {
                let themes = self
                    .extensions
                    .enabled()
                    .flat_map(|extension| {
                        extension.themes.iter().map(|theme| {
                            (
                                format!("{}::{}", extension.id, theme.name),
                                theme.name.clone(),
                            )
                        })
                    })
                    .collect::<Vec<_>>();
                match self.prefs.import_vscode(&path, themes) {
                    Ok(count) => self.status = format!("Imported {count} VS Code settings."),
                    Err(error) => self.status = format!("Could not import settings: {error}"),
                }
            }
        });
        ui.add_space(10.0);
        let query = self.bench.query.to_lowercase();
        let show = |name: &str| {
            query
                .split_whitespace()
                .all(|word| name.to_lowercase().contains(word))
        };
        let mut visible = false;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if show("appearance color theme dark light") {
                    visible = true;
                    ui.heading("Appearance");
                    ui.horizontal(|ui| {
                        ui.label("Color theme");
                        let current = match self.prefs.theme.as_str() {
                            "dark" => "Copperline Dark",
                            "light" => "Copperline Light",
                            _ => self
                                .extensions
                                .theme(&self.prefs.theme)
                                .map_or("Copperline Dark", |theme| theme.name.as_str()),
                        };
                        ComboBox::from_id_salt("preference-theme")
                            .selected_text(current)
                            .width(210.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.prefs.theme,
                                    "dark".into(),
                                    "Copperline Dark",
                                );
                                ui.selectable_value(
                                    &mut self.prefs.theme,
                                    "light".into(),
                                    "Copperline Light",
                                );
                                for extension in self.extensions.enabled() {
                                    for theme in &extension.themes {
                                        ui.selectable_value(
                                            &mut self.prefs.theme,
                                            format!("{}::{}", extension.id, theme.name),
                                            format!("{} · {}", theme.name, extension.name),
                                        );
                                    }
                                }
                            });
                    });
                    ui.add_space(10.0);
                }
                let editor_labels = [
                    "Editor font size",
                    "Show line numbers",
                    "Wrap long lines",
                    "Show suggestions while typing",
                    "Automatically indent new lines",
                    "Insert spaces with Tab",
                    "Spaces per indent",
                    "Line height / line spacing",
                    "Show indentation guides",
                    "Show minimap / code overview",
                ];
                if editor_labels.iter().any(|name| show(name)) {
                    visible = true;
                    ui.heading("Editor");
                    if show(editor_labels[0]) {
                        ui.add(
                            Slider::new(&mut self.prefs.editor.font_size, 10..=28)
                                .text("Font size"),
                        );
                    }
                    if show(editor_labels[1]) {
                        ui.checkbox(&mut self.prefs.editor.line_numbers, editor_labels[1]);
                    }
                    if show(editor_labels[2]) {
                        ui.checkbox(&mut self.prefs.editor.word_wrap, editor_labels[2]);
                    }
                    if show(editor_labels[3]) {
                        ui.checkbox(
                            &mut self.prefs.editor.automatic_suggestions,
                            editor_labels[3],
                        );
                    }
                    if show(editor_labels[4]) {
                        ui.checkbox(
                            &mut self.prefs.editor.automatic_indentation,
                            editor_labels[4],
                        );
                    }
                    if show(editor_labels[5]) {
                        ui.checkbox(&mut self.prefs.editor.indent_with_spaces, editor_labels[5]);
                    }
                    if show(editor_labels[6]) {
                        ui.add(
                            Slider::new(&mut self.prefs.editor.tab_width, 1..=8)
                                .text(editor_labels[6]),
                        );
                    }
                    if show(editor_labels[7]) {
                        ui.add(
                            Slider::new(&mut self.prefs.editor.line_height, 0.0..=40.0)
                                .integer()
                                .text("Line height"),
                        )
                        .on_hover_text("0 uses the default spacing for the current font size.");
                    }
                    if show(editor_labels[8]) {
                        ui.checkbox(
                            &mut self.prefs.editor.indent_guides,
                            "Show indentation guides",
                        );
                    }
                    if show(editor_labels[9]) {
                        ui.checkbox(&mut self.prefs.editor.minimap, "Show code overview");
                    }
                    ui.add_space(10.0);
                }
                if show("live preview external browser web") {
                    visible = true;
                    ui.heading("Live Preview");
                    ui.checkbox(
                        &mut self.prefs.preview_in_browser,
                        "Open previews in the default browser",
                    );
                    ui.add_space(10.0);
                }
                if show("language servers autocomplete go to definition lsp") {
                    visible = true;
                    ui.heading("Language servers");
                    ui.horizontal(|ui| {
                        if ui.button("Edit configuration").clicked() {
                            self.dispatch(Action::ServerConfig, ui.ctx());
                        }
                        if ui.button("Reload language servers").clicked() {
                            self.dispatch(Action::ReloadServers, ui.ctx());
                        }
                    });
                }
                if !visible {
                    ui.label(RichText::new("No matching preferences.").color(self.theme.muted));
                }
            });
        if before != self.prefs {
            self.save_preferences(ui.ctx());
        }
    }

    pub fn keybindings_view(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Keyboard Shortcuts");
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.bench.query)
                    .hint_text("Search commands")
                    .desired_width(245.0),
            );
            if ui.button("Preferences").clicked() {
                self.show_page(Page::Preferences, ui.ctx());
            }
        });
        let query = self.bench.query.to_lowercase();
        let mut change = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for &(action, title, default) in COMMANDS {
                    let Some((id, _)) = EXTENSION_ACTIONS
                        .iter()
                        .find(|(_, mapped)| *mapped == action)
                    else {
                        continue;
                    };
                    if !title.to_lowercase().contains(&query) && !id.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.add_sized([235.0, 24.0], Label::new(title).truncate());
                        if let Some((editing, draft)) = self
                            .bench
                            .binding
                            .as_mut()
                            .filter(|(editing, _)| editing == id)
                        {
                            ui.add(
                                TextEdit::singleline(draft)
                                    .hint_text("Ctrl+Alt+K")
                                    .desired_width(140.0),
                            );
                            if ui.button("Apply").clicked() {
                                if draft.is_empty() || parse_key(draft).is_some() {
                                    change = Some((editing.clone(), draft.clone()));
                                } else {
                                    self.status =
                                        "Use a single shortcut such as Ctrl+Alt+K.".into();
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                self.bench.binding = None;
                            }
                        } else {
                            let current = self
                                .prefs
                                .keybindings
                                .get(*id)
                                .map(String::as_str)
                                .unwrap_or(default);
                            if ui
                                .button(if current.is_empty() {
                                    "Assign shortcut"
                                } else {
                                    current
                                })
                                .clicked()
                            {
                                self.bench.binding = Some(((*id).into(), current.into()));
                            }
                            if self.prefs.keybindings.contains_key(*id)
                                && ui.button("Reset").clicked()
                            {
                                change = Some(((*id).into(), String::new()));
                            }
                        }
                    });
                }
            });
        if let Some((id, key)) = change {
            self.bench.binding = None;
            if key.is_empty() {
                self.prefs.keybindings.remove(&id);
            } else {
                self.prefs
                    .keybindings
                    .retain(|_, binding| parse_key(binding) != parse_key(&key));
                self.prefs.keybindings.insert(id, key);
            }
            self.save_preferences(ui.ctx());
        }
    }

    pub fn install_extension(&mut self, ctx: &Context) {
        self.show_page(Page::Extensions, ctx);
        if self.bench.import.is_some() {
            return;
        }
        let selected = rfd::FileDialog::new()
            .add_filter("Extension package", &["vsix", "json"])
            .pick_file();
        if let Some(path) = selected {
            self.start_extension_import(path, ctx);
        }
    }

    pub fn start_extension_import(&mut self, path: PathBuf, ctx: &Context) {
        self.begin_install(move || extensions::load_package(&path), ctx);
    }

    fn begin_install(
        &mut self,
        load: impl FnOnce() -> io::Result<extensions::Extension> + Send + 'static,
        ctx: &Context,
    ) {
        self.show_page(Page::Extensions, ctx);
        if self.bench.import.is_some() {
            return;
        }
        let (output, input) = mpsc::channel();
        self.bench.import = Some(input);
        self.bench.message.clear();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = output.send(load());
            ctx.request_repaint();
        });
    }

    pub fn poll_extensions(&mut self, ctx: &Context) {
        if let Some(search) = &self.bench.gallery_request {
            match search.try_recv() {
                Ok(result) => {
                    self.bench.gallery_request = None;
                    match result {
                        Ok(entries) => self.bench.gallery_results = entries,
                        Err(error) => self.bench.message = format!("Open VSX search: {error}"),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.bench.gallery_request = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let Some(pending) = &self.bench.import else {
            return;
        };
        let received = match pending.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(io::Error::other("The extension import ended unexpectedly."))
            }
        };
        self.bench.import = None;
        match received {
            Ok(mut extension) => {
                let id = extension.id.clone();
                let name = extension.name.clone();
                let mut registry = self.extensions.clone();
                if let Some(old) = registry.installed.iter_mut().find(|item| item.id == id) {
                    extension.enabled = old.enabled;
                    *old = extension;
                } else {
                    registry.installed.push(extension);
                }
                if self.commit_extensions(registry, ctx) {
                    self.bench.selected = Some(id);
                    self.bench.browsing = false;
                    self.bench.message = format!("Installed {name}.");
                }
            }
            Err(error) => self.bench.message = format!("Could not install extension: {error}"),
        }
    }

    fn commit_extensions(&mut self, registry: extensions::Registry, ctx: &Context) -> bool {
        if let Some(error) = &self.bench.registry_error {
            self.bench.message = format!("Could not update the extension registry: {error}");
            return false;
        }
        if let Err(error) = registry.save() {
            self.bench.message = format!("Could not save installed extensions: {error}");
            return false;
        }
        self.extensions = registry;
        for doc in &mut self.docs {
            update_language(doc, &self.extensions);
        }
        self.servers.clear();
        self.completion = None;
        self.snippet_session = None;
        self.apply_preferences(ctx);
        true
    }

    pub fn extensions_view(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Extensions");
        ui.horizontal(|ui| {
            if ui
                .selectable_label(!self.bench.browsing, "Installed")
                .clicked()
            {
                self.bench.browsing = false;
                self.bench.message.clear();
            }
            if ui
                .selectable_label(self.bench.browsing, "Open VSX")
                .clicked()
            {
                self.bench.browsing = true;
                self.bench.message.clear();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.bench.import.is_none(),
                        Button::new("Install from file…"),
                    )
                    .clicked()
                {
                    self.install_extension(ui.ctx());
                }
                if self.bench.import.is_some() {
                    ui.spinner();
                }
            });
        });
        ui.add_space(4.0);
        if self.bench.browsing {
            self.gallery_view(ui);
            return;
        }
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.bench.extensions_query)
                    .hint_text("Search installed extensions")
                    .desired_width(245.0),
            );
        });
        if let Some(error) = &self.bench.registry_error {
            ui.label(
                RichText::new(format!("Could not read installed extensions: {error}"))
                    .color(self.theme.copper),
            );
        }
        if !self.bench.message.is_empty() {
            ui.label(RichText::new(&self.bench.message).color(self.theme.muted));
        }
        ui.add_space(8.0);
        if self.extensions.installed.is_empty() {
            ui.label(
                "Install a .vsix package or a Copperline extension manifest (.copperline.json).",
            );
            return;
        }
        let query = self.bench.extensions_query.to_lowercase();
        let mut toggle = None;
        let mut remove = None;
        let mut theme = None;
        let mut invocation = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut count = 0;
                for item in &self.extensions.installed {
                    if !item.name.to_lowercase().contains(&query) && !item.id.contains(&query) {
                        continue;
                    }
                    count += 1;
                    let selected = self.bench.selected.as_ref() == Some(&item.id);
                    Frame::new()
                        .fill(self.theme.panel)
                        .stroke(Stroke::new(1.0_f32, self.theme.line))
                        .corner_radius(6)
                        .inner_margin(12)
                        .show(ui, |ui| {
                            ui.set_min_width((ui.available_width() - 5.0).max(190.0));
                            let title = format!("{}  {}", item.name, item.version);
                            if ui
                                .add(
                                    Button::selectable(selected, RichText::new(title).strong())
                                        .frame(false),
                                )
                                .clicked()
                            {
                                self.bench.selected = (!selected).then(|| item.id.clone());
                            }
                            let kind = if item.format == extensions::Format::Vsix {
                                "VSIX"
                            } else {
                                "Copperline"
                            };
                            ui.label(
                                RichText::new(format!(
                                    "{} · {kind} · {}",
                                    item.id,
                                    if item.enabled { "Enabled" } else { "Disabled" }
                                ))
                                .small()
                                .color(self.theme.muted),
                            );
                            if selected {
                                if !item.description.is_empty() {
                                    ui.add(Label::new(&item.description).wrap());
                                }
                                let features = [
                                    ("snippets", item.snippets.len()),
                                    ("languages", item.languages.len()),
                                    ("themes", item.themes.len()),
                                    ("grammars", item.grammars.len()),
                                    ("commands", item.commands.len()),
                                    ("keybindings", item.keybindings.len()),
                                ];
                                let features = features
                                    .into_iter()
                                    .filter(|(_, count)| *count > 0)
                                    .map(|(name, count)| format!("{count} {name}"))
                                    .collect::<Vec<_>>()
                                    .join(" · ");
                                ui.label(features);
                                if !item.unsupported.is_empty() {
                                    ui.add(
                                        Label::new(
                                            RichText::new(format!(
                                                "Unavailable contributions · {}",
                                                item.unsupported.join(", ")
                                            ))
                                            .color(self.theme.muted),
                                        )
                                        .wrap(),
                                    );
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .button(if item.enabled { "Disable" } else { "Enable" })
                                        .clicked()
                                    {
                                        toggle = Some(item.id.clone());
                                    }
                                    if ui.button("Remove").clicked() {
                                        remove = Some(item.id.clone());
                                    }
                                    if item.enabled {
                                        for definition in &item.themes {
                                            if ui
                                                .button(format!("Use {}", definition.name))
                                                .clicked()
                                            {
                                                theme = Some(format!(
                                                    "{}::{}",
                                                    item.id, definition.name
                                                ));
                                            }
                                        }
                                        for command in &item.commands {
                                            if ui.button(&command.title).clicked() {
                                                invocation = Some(Invocation::Extension {
                                                    package: item.id.clone(),
                                                    command: command.id.clone(),
                                                });
                                            }
                                        }
                                    }
                                });
                            }
                        });
                }
                if count == 0 {
                    ui.label(RichText::new("No matching extensions.").color(self.theme.muted));
                }
            });
        if let Some(id) = toggle.or(remove.clone()) {
            let mut next = self.extensions.clone();
            if remove.is_some() {
                next.installed.retain(|item| item.id != id);
            } else if let Some(item) = next.installed.iter_mut().find(|item| item.id == id) {
                item.enabled = !item.enabled;
            }
            if self.commit_extensions(next, ui.ctx()) {
                self.bench.message.clear();
            }
        }
        if let Some(theme) = theme {
            self.prefs.theme = theme;
            self.save_preferences(ui.ctx());
        }
        if let Some(invocation) = invocation {
            self.invoke(invocation, ui.ctx());
        }
    }

    fn gallery_view(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let query = ui.add(
                TextEdit::singleline(&mut self.bench.gallery_query)
                    .hint_text("Find extensions on Open VSX")
                    .desired_width(268.0),
            );
            let submit = query.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            let available =
                self.bench.gallery_request.is_none() && !self.bench.gallery_query.trim().is_empty();
            if (ui.add_enabled(available, Button::new("Search")).clicked() || submit) && available {
                let (send, receive) = mpsc::channel();
                let query: String = self.bench.gallery_query.trim().chars().take(160).collect();
                let ctx = ui.ctx().clone();
                self.bench.gallery_request = Some(receive);
                self.bench.gallery_results.clear();
                self.bench.message.clear();
                thread::spawn(move || {
                    let _ = send.send(gallery::search(&query));
                    ctx.request_repaint();
                });
            }
            if self.bench.gallery_request.is_some() {
                ui.spinner();
            }
        });
        if !self.bench.message.is_empty() {
            ui.add(Label::new(&self.bench.message).wrap());
        } else if self.bench.gallery_results.is_empty() && self.bench.gallery_request.is_none() {
            ui.label("Search by extension name or publisher. Copperline imports compatible VSIX contributions.");
        }
        let mut picked = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for entry in &self.bench.gallery_results {
                    let id = entry.id();
                    let installed = self
                        .extensions
                        .installed
                        .iter()
                        .find(|extension| extension.id == id);
                    Frame::new()
                        .fill(self.theme.panel)
                        .corner_radius(6)
                        .inner_margin(11)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(entry.title()).strong());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let current = installed.is_some_and(|extension| {
                                        extension.version == entry.version
                                    });
                                    if ui
                                        .add_enabled(
                                            !current && self.bench.import.is_none(),
                                            Button::new(if current {
                                                "Installed"
                                            } else if installed.is_some() {
                                                "Update"
                                            } else {
                                                "Install"
                                            }),
                                        )
                                        .clicked()
                                    {
                                        picked = Some(entry.clone());
                                    }
                                });
                            });
                            ui.label(
                                RichText::new(format!("{} · {}", id, entry.version))
                                    .small()
                                    .color(self.theme.muted),
                            );
                            if !entry.description.is_empty() {
                                ui.add(Label::new(&entry.description).wrap());
                            }
                        });
                }
            });
        if let Some(entry) = picked {
            self.begin_install(move || gallery::download(&entry), ui.ctx());
        }
    }

    fn page_header(&mut self, ui: &mut Ui, title: &str) {
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Back to editor").clicked() {
                    self.show_page(Page::Editor, ui.ctx());
                }
            });
        });
        ui.add_space(6.0);
    }

    pub fn invoke(&mut self, invocation: Invocation, ctx: &Context) {
        let (package, command) = match invocation {
            Invocation::Core(action) => {
                self.dispatch(action, ctx);
                return;
            }
            Invocation::Extension { package, command } => (package, command),
        };
        let Some(extension) = self.extensions.enabled().find(|item| item.id == package) else {
            return;
        };
        let Some(command) = extension.commands.iter().find(|item| item.id == command) else {
            return;
        };
        let state = self
            .current()
            .map(|doc| extension_runtime::EditorState {
                text: doc.text.clone(),
                selection: editor_selection(doc, ctx),
                language: doc.language_id().into(),
                filename: doc.name(),
                has_editor: true,
            })
            .unwrap_or_default();
        let effects = match extension_runtime::run(&command.script, state) {
            Ok(effects) => effects,
            Err(error) => {
                self.status = format!("{}: {error}", command.title);
                return;
            }
        };
        if effects.changed || effects.select {
            self.show_page(Page::Editor, ctx);
            if effects.changed {
                self.replace_editor_selection(effects.state.text, effects.state.selection, ctx);
            } else {
                self.set_selection = Some(effects.state.selection);
            }
        }
        if let Some(clipboard) = effects.clipboard {
            ctx.copy_text(clipboard);
        }
        if let Some(query) = effects.search {
            self.show_page(Page::Editor, ctx);
            self.search_query = query;
            self.dispatch(Action::WorkspaceSearch, ctx);
            if let Some(root) = &self.root {
                self.start_workspace_search(root.clone(), ctx);
            }
        }
        for action in effects.actions.iter().filter_map(|id| extension_action(id)) {
            self.dispatch(action, ctx);
        }
        if let Some(notice) = effects.notice {
            self.status = notice;
        }
    }

    pub fn custom_shortcuts(&self, editor_focused: bool) -> Vec<(KeyboardShortcut, Invocation)> {
        let extra = self.extensions.enabled().flat_map(|package| {
            package.keybindings.iter().filter_map(move |binding| {
                let key = parse_key(&binding.key)?;
                if let Some(command) = package
                    .commands
                    .iter()
                    .find(|command| command.id == binding.command)
                {
                    Some((
                        key,
                        Invocation::Extension {
                            package: package.id.clone(),
                            command: command.id.clone(),
                        },
                    ))
                } else if editor_focused || package.format == extensions::Format::Copperline {
                    Some((key, Invocation::Core(extension_action(&binding.command)?)))
                } else {
                    None
                }
            })
        });
        self.prefs
            .keybindings
            .iter()
            .filter_map(|(command, key)| {
                Some((
                    parse_key(key)?,
                    Invocation::Core(extension_action(command)?),
                ))
            })
            .chain(extra)
            .collect()
    }
}

pub fn update_language(
    doc: &mut crate::workspace::Document,
    registry: &extensions::Registry,
) -> bool {
    use crate::language::Language;
    let extension_id = doc
        .path
        .as_deref()
        .and_then(|path| registry.language_for_path(path))
        .map(|language| language.id.as_str());
    let mut language = extension_id
        .and_then(Language::from_id)
        .unwrap_or_else(|| Language::detect(doc.path.as_deref(), &doc.text));
    if language == Language::Text && doc.path.is_none() && extension_id.is_none() {
        language = doc.language_hint;
    }
    let changed = doc.language != language || doc.extension_language.as_deref() != extension_id;
    if changed {
        doc.language = language;
        doc.extension_language = extension_id.map(str::to_owned);
    }
    changed
}

pub fn parse_key(binding: &str) -> Option<KeyboardShortcut> {
    let mut components: Vec<_> = binding.trim().split('+').map(str::trim).collect();
    let name = components.pop()?;
    if name.chars().any(char::is_whitespace) {
        return None;
    }
    let mut modifiers = Modifiers::NONE;
    for value in components {
        match value.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => {
                modifiers.ctrl = true;
                if !cfg!(target_os = "macos") {
                    modifiers.command = true;
                }
            }
            "cmd" | "meta" | "super" => {
                modifiers.command = true;
                modifiers.mac_cmd = cfg!(target_os = "macos");
            }
            "shift" => modifiers.shift = true,
            "alt" | "option" => modifiers.alt = true,
            _ => return None,
        }
    }
    let logical = match name.to_ascii_lowercase().as_str() {
        "space" => Key::Space,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "esc" | "escape" => Key::Escape,
        "enter" | "return" => Key::Enter,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "tab" => Key::Tab,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "backtick" => Key::Backtick,
        "slash" => Key::Slash,
        "comma" => Key::Comma,
        _ => Key::from_name(&name.to_ascii_uppercase())?,
    };
    Some(KeyboardShortcut::new(modifiers, logical))
}

fn activity_button(
    ui: &mut Ui,
    icon: crate::icons::Icon,
    label: &str,
    active: bool,
    theme: Theme,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(42.0, 43.0), Sense::click());
    let painter = ui.painter();
    if active || response.hovered() {
        painter.rect_filled(rect.shrink(2.0), 6.0, theme.tint);
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon.glyph(),
        crate::icons::Icon::font(24.0),
        if active { theme.accent } else { theme.muted },
    );
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label));
    response.on_hover_text(label)
}
