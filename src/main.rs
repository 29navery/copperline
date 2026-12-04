#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod autoclose;
mod brand;
mod editor_chrome;
mod editor_split;
mod editor_tabs;
mod extension_runtime;
mod extensions;
mod gallery;
mod git;
mod highlight;
mod icons;
mod language;
mod lsp;
mod preview;
mod quick_open;
mod ribbon;
mod settings;
mod snippets;
mod source_control;
mod splash;
mod terminal;
mod workbench;
mod workspace;

use eframe::egui::*;
use language::{Language, Suggestion};
use std::{
    collections::{HashMap, HashSet},
    env, fs, io,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
use workspace::Document;

#[derive(Clone, Copy)]
struct Theme {
    dark: bool,
    paper: Color32,
    panel: Color32,
    shell: Color32,
    ink: Color32,
    muted: Color32,
    line: Color32,
    accent: Color32,
    tint: Color32,
    copper: Color32,
    selection: Color32,
}

impl Theme {
    const DARK: Self = Self {
        dark: true,
        paper: Color32::from_rgb(19, 21, 23),
        panel: Color32::from_rgb(27, 29, 31),
        shell: Color32::from_rgb(23, 25, 27),
        ink: Color32::from_rgb(228, 233, 239),
        muted: Color32::from_rgb(152, 164, 173),
        line: Color32::from_rgb(42, 46, 49),
        accent: Color32::from_rgb(136, 218, 189),
        tint: Color32::from_rgb(43, 68, 68),
        copper: Color32::from_rgb(233, 168, 125),
        selection: Color32::from_rgb(48, 89, 102),
    };

    const LIGHT: Self = Self {
        dark: false,
        paper: Color32::from_rgb(255, 253, 247),
        panel: Color32::from_rgb(242, 238, 228),
        shell: Color32::from_rgb(235, 231, 221),
        ink: Color32::from_rgb(34, 43, 41),
        muted: Color32::from_rgb(92, 104, 95),
        line: Color32::from_rgb(217, 214, 201),
        accent: Color32::from_rgb(27, 99, 88),
        tint: Color32::from_rgb(219, 234, 222),
        copper: Color32::from_rgb(145, 76, 46),
        selection: Color32::from_rgb(180, 217, 202),
    };

    fn pane_frame(self, fill: Color32, margin: Margin) -> Frame {
        Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, self.line))
            .corner_radius(8)
            .outer_margin(margin)
    }

    fn apply(self, ctx: &Context) {
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = self.paper;
        visuals.window_fill = self.panel;
        visuals.extreme_bg_color = self.paper;
        visuals.selection.bg_fill = self.selection;
        visuals.selection.stroke.color = self.ink;
        visuals.text_cursor.stroke.color = self.accent;
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.noninteractive,
        ] {
            widget.bg_fill = self.panel;
            widget.weak_bg_fill = self.panel;
            widget.bg_stroke = Stroke::new(1.0_f32, self.line);
            widget.fg_stroke = Stroke::new(1.0_f32, self.ink);
        }
        for widget in [&mut visuals.widgets.hovered, &mut visuals.widgets.active] {
            widget.bg_fill = self.tint;
            widget.weak_bg_fill = self.tint;
            widget.bg_stroke = Stroke::new(1.0_f32, self.line);
            widget.fg_stroke = Stroke::new(1.0_f32, self.ink);
        }
        let mode = if self.dark {
            eframe::egui::Theme::Dark
        } else {
            eframe::egui::Theme::Light
        };
        ctx.set_theme(mode);
        ctx.set_visuals_of(mode, visuals);
    }
}

fn main() -> eframe::Result {
    let paths: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1170.0, 760.0])
            .with_min_inner_size([740.0, 480.0])
            .with_decorations(!cfg!(windows))
            .with_icon(brand::window_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Copperline",
        options,
        Box::new(move |creation| {
            #[cfg(windows)]
            {
                brand::set_taskbar_icon(creation);
                ribbon::native::configure_window(creation);
            }
            Ok(Box::new(Editor::new(&creation.egui_ctx, paths)))
        }),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    New,
    OpenFile,
    OpenFolder,
    Save,
    SaveAs,
    SaveAll,
    Close,
    CloseAll,
    ReopenTab,
    PinTab,
    MoveTabLeft,
    MoveTabRight,
    MoveLineUp,
    MoveLineDown,
    Refresh,
    Find,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    ToggleComment,
    WorkspaceSearch,
    SourceControl,
    GoTo,
    GoToDefinition,
    GoBack,
    GoForward,
    QuickOpen,
    CommandPalette,
    Complete,
    Preview,
    BrowserPreview,
    StopPreview,
    ToggleExplorer,
    ToggleOutput,
    NewTerminal,
    OpenRunAndDebug,
    ToggleWrap,
    ToggleSplit,
    FocusEditorOne,
    FocusEditorTwo,
    ToggleTheme,
    ServerConfig,
    ReloadServers,
    Preferences,
    Keybindings,
    Extensions,
    InstallExtension,
    OpenSettingsFile,
    ReloadPreferences,
    About,
}

const COMMANDS: &[(Action, &str, &str)] = &[
    (Action::New, "New file", "Ctrl+N"),
    (Action::OpenFile, "Open file…", "Ctrl+O"),
    (Action::OpenFolder, "Open folder…", "Ctrl+Shift+O"),
    (Action::Save, "Save", "Ctrl+S"),
    (Action::SaveAs, "Save as…", "Ctrl+Shift+S"),
    (Action::SaveAll, "Save all", "Ctrl+K S"),
    (Action::Close, "Close tab", "Ctrl+W"),
    (Action::CloseAll, "Close all unpinned tabs", "Ctrl+K Ctrl+W"),
    (Action::ReopenTab, "Reopen closed tab", "Ctrl+Shift+T"),
    (Action::PinTab, "Pin or unpin tab", ""),
    (Action::MoveTabLeft, "Move tab left", "Ctrl+Shift+PgUp"),
    (Action::MoveTabRight, "Move tab right", "Ctrl+Shift+PgDn"),
    (Action::MoveLineUp, "Move lines up", "Alt+Up"),
    (Action::MoveLineDown, "Move lines down", "Alt+Down"),
    (Action::Refresh, "Refresh files", ""),
    (Action::Find, "Find or replace in file", "Ctrl+F"),
    (Action::Undo, "Undo", "Ctrl+Z"),
    (Action::Redo, "Redo", "Ctrl+Y"),
    (Action::Cut, "Cut", "Ctrl+X"),
    (Action::Copy, "Copy", "Ctrl+C"),
    (Action::Paste, "Paste", "Ctrl+V"),
    (Action::SelectAll, "Select all", "Ctrl+A"),
    (Action::ToggleComment, "Toggle line comment", "Ctrl+/"),
    (Action::WorkspaceSearch, "Search workspace", "Ctrl+Shift+F"),
    (Action::SourceControl, "Show Source Control", "Ctrl+Shift+G"),
    (Action::GoTo, "Go to line…", "Ctrl+G"),
    (Action::GoToDefinition, "Go to definition", "F12"),
    (Action::GoBack, "Go back", "Alt+Left"),
    (Action::GoForward, "Go forward", "Alt+Right"),
    (Action::QuickOpen, "Quick open file…", "Ctrl+P"),
    (Action::CommandPalette, "Command palette…", "Ctrl+Shift+P"),
    (Action::Complete, "Show completions", "Ctrl+Space"),
    (Action::Preview, "Live Preview", "Ctrl+Shift+L"),
    (Action::BrowserPreview, "Open preview in browser", ""),
    (Action::StopPreview, "Stop Live Preview", ""),
    (Action::ToggleExplorer, "Toggle sidebar", "Ctrl+B"),
    (Action::ToggleOutput, "Toggle integrated terminal", "Ctrl+`"),
    (Action::NewTerminal, "New terminal", "Ctrl+Shift+`"),
    (Action::OpenRunAndDebug, "Run and Debug", "F5"),
    (Action::ToggleWrap, "Toggle word wrap", "Alt+Z"),
    (Action::ToggleSplit, "Toggle split editor", "Ctrl+\\"),
    (Action::FocusEditorOne, "Focus editor pane 1", "Ctrl+1"),
    (Action::FocusEditorTwo, "Focus editor pane 2", "Ctrl+2"),
    (Action::ToggleTheme, "Toggle dark and light themes", ""),
    (Action::ServerConfig, "Edit language server settings", ""),
    (Action::ReloadServers, "Reload language server settings", ""),
    (Action::Preferences, "Open Preferences", "Ctrl+,"),
    (Action::Keybindings, "Keyboard Shortcuts", ""),
    (Action::Extensions, "Show Extensions", "Ctrl+Shift+X"),
    (Action::InstallExtension, "Install Extension from File…", ""),
    (Action::OpenSettingsFile, "Open Settings JSON", ""),
    (Action::ReloadPreferences, "Reload Preferences", ""),
    (Action::About, "About Copperline", ""),
];

const EXTENSION_ACTIONS: &[(&str, Action)] = &[
    ("workbench.action.files.newUntitledFile", Action::New),
    ("workbench.action.files.openFile", Action::OpenFile),
    ("workbench.action.files.openFolder", Action::OpenFolder),
    ("workbench.action.files.save", Action::Save),
    ("workbench.action.files.saveAs", Action::SaveAs),
    ("workbench.action.files.saveAll", Action::SaveAll),
    ("workbench.action.closeActiveEditor", Action::Close),
    ("editor.action.startFindReplaceAction", Action::Find),
    ("actions.find", Action::Find),
    ("undo", Action::Undo),
    ("redo", Action::Redo),
    ("editor.action.clipboardCutAction", Action::Cut),
    ("editor.action.clipboardCopyAction", Action::Copy),
    ("editor.action.clipboardPasteAction", Action::Paste),
    ("editor.action.selectAll", Action::SelectAll),
    ("editor.action.commentLine", Action::ToggleComment),
    ("workbench.action.findInFiles", Action::WorkspaceSearch),
    ("workbench.view.scm", Action::SourceControl),
    ("workbench.action.quickOpen", Action::QuickOpen),
    ("workbench.action.showCommands", Action::CommandPalette),
    ("copperline.openRunAndDebug", Action::OpenRunAndDebug),
    ("workbench.action.gotoLine", Action::GoTo),
    ("editor.action.revealDefinition", Action::GoToDefinition),
    ("editor.action.triggerSuggest", Action::Complete),
    (
        "workbench.action.toggleSidebarVisibility",
        Action::ToggleExplorer,
    ),
    ("editor.action.toggleWordWrap", Action::ToggleWrap),
    (
        "workbench.action.terminal.toggleTerminal",
        Action::ToggleOutput,
    ),
    ("workbench.action.terminal.new", Action::NewTerminal),
    ("workbench.action.openSettings", Action::Preferences),
    (
        "workbench.action.openGlobalKeybindings",
        Action::Keybindings,
    ),
    ("workbench.view.extensions", Action::Extensions),
    ("copperline.preview.open", Action::Preview),
    ("copperline.preview.stop", Action::StopPreview),
    ("copperline.preview.browser", Action::BrowserPreview),
];

fn extension_action(id: &str) -> Option<Action> {
    EXTENSION_ACTIONS
        .iter()
        .find(|(name, _)| *name == id)
        .map(|(_, action)| *action)
}

#[derive(Clone, Copy)]
enum Confirm {
    Tab(u64),
    Quit,
}

struct Completion {
    items: Vec<Suggestion>,
    selected: usize,
    document: u64,
    revision: u64,
    cursor: usize,
    anchor: Pos2,
    request: Option<u64>,
    due: Option<Instant>,
}

#[derive(Default)]
struct FindBar {
    open: bool,
    focus: bool,
    query: String,
    replace: String,
    active: Option<usize>,
    cache: Option<(u64, u64, String)>,
    matches: Vec<Range<usize>>,
}

struct Editor {
    artwork: brand::Artwork,
    theme: Theme,
    prefs: settings::Preferences,
    workspace_settings: serde_json::Map<String, serde_json::Value>,
    extensions: extensions::Registry,
    bench: workbench::State,
    root: Option<PathBuf>,
    docs: Vec<Document>,
    tab_state: editor_tabs::State,
    split: Option<editor_split::Split>,
    key_chord: Option<Instant>,
    active: Option<u64>,
    serial: u64,
    status: String,
    directories: HashSet<PathBuf>,
    entries: HashMap<PathBuf, Vec<workspace::Entry>>,
    explorer: bool,
    sidebar_placeholder: Option<&'static str>,
    source_control: source_control::State,
    search_mode: bool,
    search_query: String,
    search_results: Vec<workspace::Match>,
    search_channel: Option<mpsc::Receiver<Vec<workspace::Match>>>,
    search_focus: bool,
    find: FindBar,
    focus_editor: bool,
    set_selection: Option<(usize, usize)>,
    confirm: Option<Confirm>,
    quitting: bool,
    about: bool,
    switcher: Option<quick_open::Switcher>,
    file_index: Vec<PathBuf>,
    index_root: Option<PathBuf>,
    index_rx: Option<mpsc::Receiver<Vec<PathBuf>>>,
    completion: Option<Completion>,
    snippet_session: Option<snippets::Session>,
    manual_completion: bool,
    highlighter: highlight::Highlighter,
    preview: Option<preview::Preview>,
    #[cfg(windows)]
    preview_pane: bool,
    #[cfg(windows)]
    webview: Option<(String, Rect, wry::WebView)>,
    server_configs: HashMap<String, lsp::ServerConfig>,
    servers: HashMap<(PathBuf, LanguageKey), lsp::Session>,
    lsp_tx: mpsc::Sender<lsp::Event>,
    lsp_rx: mpsc::Receiver<lsp::Event>,
    lsp_serial: u64,
    pending_definition: Option<(u64, u64, u64)>,
    output_visible: bool,
    terminals: Vec<terminal::Terminal>,
    terminal_id: Option<u64>,
    terminal_serial: u64,
    terminal_focus: bool,
}

type LanguageKey = String;

impl Editor {
    #[cfg(windows)]
    fn preview_panel(&mut self, ui: &mut Ui) -> Option<Rect> {
        let preview = self.preview.as_ref()?;
        let mut hide = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Live Preview")
                    .strong()
                    .color(self.theme.accent),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                hide = ui
                    .add(Button::new("×").frame(false))
                    .on_hover_text("Hide preview pane")
                    .clicked();
                if ui.button("Browser").clicked()
                    && let Err(error) = open::that(preview.url())
                {
                    self.status = format!("Could not open browser: {error}");
                }
                if ui
                    .add(Button::new("↻").frame(false))
                    .on_hover_text("Reload preview")
                    .clicked()
                    && let Some((_, _, webview)) = &self.webview
                {
                    let _ = webview.reload();
                }
            });
        });
        ui.add_space(2.0);
        let rect = ui
            .allocate_exact_size(ui.available_size().max(vec2(1.0, 1.0)), Sense::hover())
            .0;
        ui.painter().rect_filled(rect, 3.0, self.theme.paper);
        if hide {
            self.preview_pane = false;
            self.webview = None;
            None
        } else {
            Some(rect)
        }
    }

    #[cfg(windows)]
    fn update_webview(&mut self, ctx: &Context, frame: &eframe::Frame, rect: Option<Rect>) {
        use wry::{
            WebViewBuilderExtWindows,
            dpi::{PhysicalPosition, PhysicalSize},
        };
        let Some(rect) = rect else {
            if let Some((_, _, webview)) = &self.webview {
                let _ = webview.set_visible(false);
            }
            return;
        };
        let Some(preview) = &self.preview else {
            return;
        };
        let url = preview.url();
        let scale = ctx.pixels_per_point();
        let physical = Rect::from_min_max(
            (rect.min.to_vec2() * scale).to_pos2(),
            (rect.max.to_vec2() * scale).to_pos2(),
        );
        let bounds = wry::Rect {
            position: PhysicalPosition::new(
                physical.left().round() as i32,
                physical.top().round() as i32,
            )
            .into(),
            size: PhysicalSize::new(
                physical.width().round().max(1.0) as u32,
                physical.height().round().max(1.0) as u32,
            )
            .into(),
        };
        let visible = self.confirm.is_none()
            && self.switcher.is_none()
            && !self.about
            && !Popup::is_any_open(ctx)
            && self
                .completion
                .as_ref()
                .is_none_or(|popup| popup.anchor.x + 300.0 < rect.left());
        if let Some((old_url, old_rect, webview)) = &mut self.webview
            && *old_url == url
        {
            if *old_rect != physical {
                let _ = webview.set_bounds(bounds);
                *old_rect = physical;
            }
            let _ = webview.set_visible(visible);
            return;
        }
        let origin = url::Url::parse(&url).unwrap().origin();
        match wry::WebViewBuilder::new()
            .with_bounds(bounds)
            .with_url(&url)
            .with_incognito(true)
            .with_focused(false)
            .with_visible(visible)
            .with_browser_accelerator_keys(false)
            .with_navigation_handler(move |url| {
                url::Url::parse(&url).is_ok_and(|url| url.origin() == origin)
            })
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .build_as_child(frame)
        {
            Ok(webview) => self.webview = Some((url, physical, webview)),
            Err(error) => {
                self.preview_pane = false;
                self.webview = None;
                self.status = format!("Embedded preview unavailable: {error}");
                if let Err(browser_error) = open::that(url) {
                    self.status
                        .push_str(&format!(". Could not open browser: {browser_error}"));
                }
                ctx.request_repaint();
            }
        }
    }

    fn new(ctx: &Context, paths: Vec<PathBuf>) -> Self {
        icons::install(ctx);
        let theme = Theme::DARK;
        theme.apply(ctx);
        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = vec2(8.0, 6.0);
            style.spacing.button_padding = vec2(9.0, 5.0);
            style.spacing.indent = 12.0;
            style.visuals.striped = false;
        });
        let (lsp_tx, lsp_rx) = mpsc::channel();
        let (server_configs, mut status) = match lsp::read_config() {
            Ok(config) => (config, String::new()),
            Err(error) => (HashMap::new(), format!("Language server settings: {error}")),
        };
        let prefs = settings::Preferences::load().unwrap_or_else(|error| {
            status = format!("Could not read Preferences: {error}");
            settings::Preferences::default()
        });
        let (extensions, extension_file_error) = match extensions::Registry::load() {
            Ok(registry) => (registry, None),
            Err(error) => (extensions::Registry::default(), Some(error.to_string())),
        };
        let mut editor = Self {
            artwork: brand::Artwork::load(ctx),
            theme,
            prefs,
            workspace_settings: serde_json::Map::new(),
            extensions,
            bench: workbench::State::new(extension_file_error),
            root: None,
            docs: Vec::new(),
            tab_state: editor_tabs::State::default(),
            split: None,
            key_chord: None,
            active: None,
            serial: 0,
            status,
            directories: HashSet::new(),
            entries: HashMap::new(),
            explorer: true,
            sidebar_placeholder: None,
            source_control: source_control::State::default(),
            search_mode: false,
            search_query: String::new(),
            search_results: Vec::new(),
            search_channel: None,
            search_focus: false,
            find: FindBar::default(),
            focus_editor: false,
            set_selection: None,
            confirm: None,
            quitting: false,
            about: false,
            switcher: None,
            file_index: Vec::new(),
            index_root: None,
            index_rx: None,
            completion: None,
            snippet_session: None,
            manual_completion: false,
            highlighter: highlight::Highlighter::new(),
            preview: None,
            server_configs,
            servers: HashMap::new(),
            lsp_tx,
            lsp_rx,
            lsp_serial: 0,
            pending_definition: None,
            #[cfg(windows)]
            preview_pane: false,
            #[cfg(windows)]
            webview: None,
            output_visible: false,
            terminals: Vec::new(),
            terminal_id: None,
            terminal_serial: 0,
            terminal_focus: false,
        };
        editor.apply_preferences(ctx);
        for path in paths {
            if path.is_dir() {
                editor.set_root(path);
            } else {
                editor.open(path);
            }
        }
        editor
    }

    fn current(&self) -> Option<&Document> {
        self.docs.iter().find(|doc| Some(doc.id) == self.active)
    }

    fn active_index(&self) -> Option<usize> {
        self.docs.iter().position(|doc| Some(doc.id) == self.active)
    }

    fn editor_settings(&self, doc: &Document) -> settings::EditorSettings {
        let outside_workspace = doc.path.as_ref().is_some_and(|path| {
            self.root
                .as_ref()
                .is_some_and(|root| !path.starts_with(root))
        });
        if outside_workspace {
            self.prefs
                .for_language(&serde_json::Map::new(), doc.language_id())
        } else {
            self.prefs
                .for_language(&self.workspace_settings, doc.language_id())
        }
    }

    fn load_workspace_settings(&mut self) {
        self.workspace_settings = match self
            .root
            .as_deref()
            .map(settings::workspace_settings)
            .transpose()
        {
            Ok(settings) => settings.unwrap_or_default(),
            Err(error) => {
                self.status = format!("Could not read workspace settings: {error}");
                serde_json::Map::new()
            }
        };
    }

    fn activate(&mut self, id: u64) {
        self.source_control.close_diff();
        if self.active != Some(id) {
            self.depart_editor_location();
            if let Some(split) = &mut self.split
                && split.other == Some(id)
            {
                split.other = self.active;
                split.right_focused = !split.right_focused;
            }
        }
        self.tab_state.activated(id);
        self.bench.page = workbench::Page::Editor;
        self.active = Some(id);
        self.focus_editor = true;
        self.set_selection = None;
        self.completion = None;
        self.snippet_session = None;
        self.pending_definition = None;
        self.find.active = None;
    }

    fn root_for(&self, path: &Path) -> Option<PathBuf> {
        self.root
            .as_ref()
            .filter(|root| path.starts_with(root))
            .cloned()
            .or_else(|| path.parent().map(Path::to_owned))
    }

    fn set_root(&mut self, root: PathBuf) {
        match root.canonicalize() {
            Ok(root) => {
                self.root = Some(root);
                self.entries.clear();
                self.index_root = None;
                self.index_rx = None;
                self.file_index.clear();
                self.directories.clear();
                self.servers.clear();
                self.search_channel = None;
                self.search_results.clear();
                self.stop_preview();
                self.explorer = true;
                self.sidebar_placeholder = None;
                self.search_mode = false;
                self.status.clear();
                self.load_workspace_settings();
            }
            Err(error) => self.status = format!("Could not open folder: {error}"),
        }
    }

    fn new_document(&mut self, language: Language, starter: &str) {
        self.serial += 1;
        let mut doc = Document::new(self.serial, language);
        let (text, cursor) = snippet(starter);
        doc.text = text;
        workbench::update_language(&mut doc, &self.extensions);
        self.docs.push(doc);
        self.activate(self.serial);
        self.set_selection = Some((cursor, cursor));
        self.status.clear();
    }

    fn open(&mut self, path: PathBuf) {
        let path = match path.canonicalize() {
            Ok(path) => path,
            Err(error) => {
                self.status = format!("Could not open {}: {error}", path.display());
                return;
            }
        };
        if let Some(doc) = self
            .docs
            .iter()
            .find(|doc| doc.path.as_ref() == Some(&path))
        {
            self.activate(doc.id);
            return;
        }
        self.serial += 1;
        match Document::open(self.serial, path.clone()) {
            Ok(mut doc) => {
                workbench::update_language(&mut doc, &self.extensions);
                let root = self.root.as_ref().filter(|root| path.starts_with(root));
                for directory in path
                    .ancestors()
                    .skip(1)
                    .take_while(|parent| root.is_some_and(|root| parent.starts_with(root)))
                {
                    self.directories.insert(directory.to_owned());
                }
                self.docs.push(doc);
                self.activate(self.serial);
                self.status.clear();
            }
            Err(error) => {
                self.status = format!(
                    "Could not open {}: {error}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )
            }
        }
    }

    fn dialog(&self) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new();
        match self.root.as_ref() {
            Some(root) => dialog.set_directory(display_path(root)),
            None => dialog,
        }
    }

    fn redetect_language(&mut self, index: usize) -> bool {
        let doc = &mut self.docs[index];
        if !workbench::update_language(doc, &self.extensions) {
            return false;
        }
        if let Some(path) = &doc.path {
            for server in self.servers.values() {
                server.close(path.clone());
            }
        }
        if self.active == Some(doc.id) {
            self.completion = None;
            self.snippet_session = None;
            self.pending_definition = None;
        }
        true
    }

    fn save(&mut self, id: u64, save_as: bool) -> bool {
        let Some(index) = self.docs.iter().position(|doc| doc.id == id) else {
            return false;
        };
        let doc = &self.docs[index];
        let previous = doc.path.clone();
        let path = if !save_as && previous.is_some() {
            previous.clone()
        } else {
            let default_name = doc.path.as_ref().map_or_else(
                || format!("untitled.{}", doc.language.extension()),
                |_| doc.name(),
            );
            self.dialog().set_file_name(default_name).save_file()
        };
        let Some(path) = path else {
            return false;
        };
        if let Ok(canonical) = path.canonicalize()
            && self
                .docs
                .iter()
                .any(|doc| doc.id != id && doc.path.as_ref() == Some(&canonical))
        {
            self.status = "That file is already open in another tab.".into();
            return false;
        }
        match self.docs[index].save(path) {
            Ok(()) => {
                self.redetect_language(index);
                if previous != self.docs[index].path
                    && let Some(path) = previous
                {
                    for server in self.servers.values() {
                        server.close(path.clone());
                    }
                }
                self.entries.clear();
                self.status = format!("Saved {}", self.docs[index].name());
                self.refresh_preview();
                true
            }
            Err(error) => {
                self.status = format!("Could not save: {error}");
                false
            }
        }
    }

    fn save_all(&mut self) -> bool {
        let dirty: Vec<_> = self
            .docs
            .iter()
            .filter(|doc| doc.dirty())
            .map(|doc| doc.id)
            .collect();
        dirty.into_iter().all(|id| self.save(id, false))
    }

    fn request_close(&mut self, id: u64) {
        if self.docs.iter().any(|doc| doc.id == id && doc.dirty()) {
            self.confirm = Some(Confirm::Tab(id));
        } else {
            self.close(id);
        }
    }

    fn close(&mut self, id: u64) {
        if let Some(index) = self.docs.iter().position(|doc| doc.id == id) {
            let doc = self.docs.remove(index);
            self.tab_state.closed(&doc);
            if let Some(split) = &mut self.split
                && split.other == Some(id)
            {
                split.other = None;
            }
            if let Some(path) = doc.path {
                for server in self.servers.values() {
                    server.close(path.clone());
                }
            }
            if self.active == Some(id) {
                self.active = None;
                let other = self.split.as_ref().and_then(|split| split.other);
                if let Some(doc) = self
                    .docs
                    .get(index)
                    .filter(|doc| Some(doc.id) != other)
                    .or_else(|| self.docs.iter().rev().find(|doc| Some(doc.id) != other))
                    .or_else(|| self.docs.last())
                {
                    self.activate(doc.id);
                } else {
                    self.completion = None;
                }
            }
            self.refresh_preview();
        }
    }

    fn dirty_buffers(&self) -> HashMap<PathBuf, String> {
        self.docs
            .iter()
            .filter(|doc| doc.dirty())
            .filter_map(|doc| Some((doc.path.clone()?, doc.text.clone())))
            .collect()
    }

    fn refresh_preview(&self) {
        if let Some(preview) = &self.preview {
            preview.update(self.dirty_buffers());
        }
    }

    fn live_preview(&mut self, browser: bool) {
        if let Some(doc) = self.current().filter(|doc| doc.language == Language::Html) {
            let id = doc.id;
            if doc.path.is_none() && !self.save(id, false) {
                return;
            }
            let Some(path) = self.current().and_then(|doc| doc.path.clone()) else {
                return;
            };
            if self
                .preview
                .as_ref()
                .is_none_or(|preview| preview.entry != path)
            {
                let Some(root) = self.root_for(&path) else {
                    return;
                };
                match preview::Preview::new(&root, &path) {
                    Ok(preview) => self.preview = Some(preview),
                    Err(error) => {
                        self.status = format!("Could not start Live Preview: {error}");
                        return;
                    }
                }
            }
        }
        let Some(preview) = &self.preview else {
            self.status = "Open an HTML file to start Live Preview.".into();
            return;
        };
        self.refresh_preview();
        #[cfg(windows)]
        if !browser {
            self.preview_pane = true;
            self.status = "Live Preview running".into();
            return;
        }
        #[cfg(not(windows))]
        let _ = browser;
        match open::that(preview.url()) {
            Ok(()) => {
                self.status = format!(
                    "Live Preview browser · {}",
                    preview
                        .entry
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                )
            }
            Err(error) => {
                self.status =
                    format!("Could not open browser: {error}. Copy the preview address from Web.")
            }
        }
    }

    fn stop_preview(&mut self) {
        #[cfg(windows)]
        {
            self.preview_pane = false;
            self.webview = None;
        }
        if self.preview.take().is_some() {
            self.status = "Live Preview stopped".into();
        }
    }

    fn jump_to_position(&mut self, line: usize, column: usize, remember: bool) {
        if let Some(doc) = self.current() {
            let byte = doc
                .text
                .split_inclusive('\n')
                .take(line)
                .map(str::len)
                .sum::<usize>();
            let available = doc.text[byte..]
                .split('\n')
                .next()
                .unwrap_or_default()
                .chars()
                .count();
            let cursor = doc.text[..byte].chars().count() + column.min(available);
            if remember {
                self.select_editor_location(cursor);
            } else {
                self.set_selection = Some((cursor, cursor));
                self.focus_editor = true;
            }
        }
    }
}

fn display_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_owned()
}

fn sidebar_width_limit(remaining: f32, preview: bool) -> f32 {
    (remaining - 205.0 - if preview { 230.0 } else { 0.0 }).clamp(168.0, 1200.0)
}

fn snippet(text: &str) -> (String, usize) {
    match text.split_once("$0") {
        Some((before, after)) => (format!("{before}{after}"), before.chars().count()),
        None => (text.into(), text.chars().count()),
    }
}

fn editor_selection(doc: &Document, ctx: &Context) -> (usize, usize) {
    if let Some(range) = TextEdit::load_state(ctx, Id::new(("document-editor", doc.id)))
        .and_then(|state| state.cursor.char_range())
    {
        let [start, end] = range.sorted_cursors();
        return (start.index, end.index);
    }
    (doc.cursor, doc.cursor)
}

fn paint_line_numbers(ui: &Ui, galley: &Galley, right: f32, top: f32, color: Color32) {
    let font = FontId::monospace(11.0);
    let mut number = 1;
    let mut logical_start = true;
    let bounds = ui.clip_rect().expand(15.0).y_range();
    for row in &galley.rows {
        let y = top + row.rect().center().y;
        if logical_start && bounds.contains(y) {
            ui.painter().text(
                pos2(right, y),
                Align2::RIGHT_CENTER,
                number,
                font.clone(),
                color,
            );
        }
        logical_start = row.ends_with_newline;
        number += usize::from(logical_start);
    }
}

impl eframe::App for Editor {
    fn clear_color(&self, _visuals: &Visuals) -> [f32; 4] {
        self.theme.shell.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        if ctx.input(|input| input.viewport().close_requested())
            && !self.quitting
            && self.docs.iter().any(Document::dirty)
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm = Some(Confirm::Quit);
        }
        self.poll_background(ctx);
        self.poll_extensions(ctx);
        self.poll_source_control(ctx);
        if self.confirm.is_none() && self.switcher.is_none() && !self.about {
            let dropped: Vec<_> = ctx.input(|input| {
                input
                    .raw
                    .dropped_files
                    .iter()
                    .filter_map(|file| file.path.clone())
                    .collect()
            });
            for path in dropped {
                if path.is_dir() {
                    self.set_root(path);
                } else if self.bench.page == workbench::Page::Extensions
                    && path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| {
                            name.ends_with(".vsix") || name.ends_with(".copperline.json")
                        })
                {
                    self.start_extension_import(path, ctx);
                } else {
                    self.open(path);
                }
            }
            self.shortcuts(ctx);
        }
        TopBottomPanel::top("header")
            .exact_height(41.0)
            .frame(
                Frame::new()
                    .fill(self.theme.shell)
                    .inner_margin(Margin::symmetric(6, 3)),
            )
            .show(ctx, |ui| self.header(ui));
        TopBottomPanel::bottom("status")
            .frame(
                Frame::new()
                    .fill(self.theme.shell)
                    .inner_margin(Margin::symmetric(15, 4)),
            )
            .show(ctx, |ui| self.status_bar(ui));
        const PANE_GAP: i8 = 4;
        // Adjacent panes each contribute half of the shared gap.
        let half_gap = PANE_GAP / 2;
        let row_margin = Margin {
            left: half_gap,
            right: half_gap,
            top: PANE_GAP,
            bottom: if self.output_visible {
                half_gap
            } else {
                PANE_GAP
            },
        };
        if self.output_visible {
            TopBottomPanel::bottom("output")
                .resizable(true)
                .min_height(118.0)
                .default_height(190.0)
                .show_separator_line(false)
                .frame(
                    self.theme
                        .pane_frame(
                            self.theme.panel,
                            Margin {
                                top: half_gap,
                                ..Margin::same(PANE_GAP)
                            },
                        )
                        .inner_margin(Margin::symmetric(12, 8)),
                )
                .show(ctx, |ui| self.output_panel(ui));
        }
        // The rail and sidebar share an outline, while keeping their own layouts.
        let workbench_painter = ctx.layer_painter(LayerId::background());
        let navigation_background = workbench_painter.add(Shape::Noop);
        let activity = SidePanel::left("activity")
            .exact_width(49.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(Margin::symmetric(2, 9)))
            .show(ctx, |ui| self.activity(ui))
            .response
            .rect;
        #[cfg(windows)]
        let preview_visible = self.preview_pane
            && self.bench.page == workbench::Page::Editor
            && !self.source_control.showing_diff();
        #[cfg(not(windows))]
        let preview_visible = false;
        let sidebar = if self.explorer && self.bench.page == workbench::Page::Editor {
            let maximum = sidebar_width_limit(ctx.available_rect().width(), preview_visible);
            let response = SidePanel::left("sidebar")
                .default_width(315.0)
                .width_range(168.0..=maximum)
                .show_separator_line(false)
                .frame(Frame::new().inner_margin(Margin::symmetric(13, 11)))
                .show(ctx, |ui| self.sidebar(ui))
                .response;
            Some(response.rect)
        } else {
            None
        };
        let navigation = sidebar.map_or(activity, |rect| activity.union(rect))
            - Margin {
                left: PANE_GAP,
                ..row_margin
            };
        workbench_painter.set(
            navigation_background,
            Shape::Rect(epaint::RectShape::new(
                navigation,
                8.0,
                self.theme.panel,
                Stroke::new(1.0_f32, self.theme.line),
                StrokeKind::Inside,
            )),
        );
        if sidebar.is_some() {
            workbench_painter.vline(
                activity.right() - 0.5,
                navigation.y_range().shrink(1.0),
                Stroke::new(1.0_f32, self.theme.line),
            );
        }
        #[cfg(windows)]
        let preview_rect = if preview_visible {
            let maximum = (ctx.available_rect().width() - 205.0).clamp(230.0, 760.0);
            SidePanel::right("live_preview")
                .default_width(430.0)
                .width_range(230.0..=maximum)
                .show_separator_line(false)
                .frame(
                    self.theme
                        .pane_frame(
                            self.theme.panel,
                            Margin {
                                right: PANE_GAP,
                                ..row_margin
                            },
                        )
                        .inner_margin(8),
                )
                .show(ctx, |ui| self.preview_panel(ui))
                .inner
        } else {
            None
        };
        #[cfg(not(windows))]
        let _ = frame;
        CentralPanel::default()
            .frame(
                self.theme
                    .pane_frame(
                        self.theme.paper,
                        Margin {
                            right: if preview_visible { half_gap } else { PANE_GAP },
                            ..row_margin
                        },
                    )
                    .inner_margin(3),
            )
            .show(ctx, |ui| {
                if self.bench.page != workbench::Page::Editor {
                    Frame::new()
                        .inner_margin(Margin::symmetric(22, 16))
                        .show(ui, |ui| match self.bench.page {
                            workbench::Page::Preferences => self.preferences_view(ui),
                            workbench::Page::Keybindings => self.keybindings_view(ui),
                            workbench::Page::Extensions => self.extensions_view(ui),
                            workbench::Page::Editor => {}
                        });
                    return;
                }
                if self.source_control.showing_diff() {
                    if !self.docs.is_empty() {
                        self.tabs(ui);
                    }
                    self.source_control_diff(ui);
                } else if self.split.is_some() {
                    if !self.docs.is_empty() {
                        self.tabs(ui);
                    }
                    self.split_editor(ui);
                } else if self.active.is_some() {
                    self.tabs(ui);
                    self.breadcrumbs(ui);
                    self.find_bar(ui);
                    self.edit(ui);
                } else {
                    self.welcome(ui);
                }
            });
        if let Some(sidebar) = sidebar {
            // Center the grip on the SidePanel's existing drag target.
            let grip = sidebar.right_center();
            for offset in [-4.0, 0.0, 4.0] {
                workbench_painter.circle_filled(grip + vec2(0.0, offset), 1.1, self.theme.muted);
            }
        }
        self.completion_popup(ctx);
        self.dialogs(ctx);
        if self.active.is_some()
            && self.bench.page == workbench::Page::Editor
            && self.confirm.is_none()
            && self.switcher.is_none()
            && (self.focus_editor || self.set_selection.is_some())
        {
            ctx.request_repaint();
        }
        #[cfg(windows)]
        self.update_webview(ctx, frame, preview_rect);
    }
}

impl Editor {
    fn edit_action(&mut self, action: Action, ctx: &Context) {
        let Some(index) = self.active_index() else {
            return;
        };
        self.show_page(workbench::Page::Editor, ctx);
        let doc = &self.docs[index];
        let (left, right) = editor_selection(doc, ctx);
        if action == Action::SelectAll {
            self.set_selection = Some((0, doc.text.chars().count()));
            return;
        }
        if matches!(action, Action::Undo | Action::Redo) {
            let id = Id::new(("document-editor", doc.id));
            let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
            let cursor = state
                .cursor
                .char_range()
                .unwrap_or_else(|| text::CCursorRange::one(text::CCursor::new(doc.cursor)));
            let mut undoer = state.undoer();
            let old = (cursor, doc.text.clone());
            let next = if action == Action::Undo {
                undoer.undo(&old)
            } else {
                undoer.redo(&old)
            };
            if let Some((selection, source)) = next.cloned() {
                let [start, end] = selection.sorted_cursors();
                state.set_undoer(undoer);
                TextEdit::store_state(ctx, id, state);
                self.docs[index].text = source;
                self.docs[index].revision += 1;
                self.redetect_language(index);
                self.set_selection = Some((start.index, end.index));
                self.refresh_preview();
            }
            return;
        }
        let (left, right) = (
            language::byte_at(&doc.text, left),
            language::byte_at(&doc.text, right),
        );
        let insert = match action {
            Action::Paste => {
                match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
                    Ok(text) => text.replace("\r\n", "\n"),
                    Err(error) => {
                        self.status = format!("Could not paste text: {error}");
                        return;
                    }
                }
            }
            Action::Copy | Action::Cut => {
                if left == right {
                    return;
                }
                ctx.copy_text(doc.text[left..right].to_owned());
                if action == Action::Copy {
                    return;
                }
                String::new()
            }
            _ => return,
        };
        let cursor = doc.text[..left].chars().count() + insert.chars().count();
        let mut source = doc.text.clone();
        source.replace_range(left..right, &insert);
        self.replace_editor_text(source, cursor, ctx);
    }

    fn dispatch(&mut self, action: Action, ctx: &Context) {
        match action {
            Action::New => self.new_document(Language::Text, ""),
            Action::OpenFile => {
                if let Some(paths) = self.dialog().pick_files() {
                    for path in paths {
                        self.open(path);
                    }
                }
            }
            Action::OpenFolder => {
                if let Some(root) = self.dialog().pick_folder() {
                    self.set_root(root);
                }
            }
            Action::Save | Action::SaveAs => {
                if let Some(id) = self.active {
                    self.save(id, action == Action::SaveAs);
                }
            }
            Action::SaveAll => {
                self.save_all();
            }
            Action::Close => {
                if self.source_control.showing_diff() {
                    self.source_control.close_diff();
                } else if let Some(id) = self.active {
                    self.request_close(id);
                }
            }
            Action::CloseAll => self.queue_close_tabs(None, 0),
            Action::ReopenTab => self.reopen_tab(),
            Action::PinTab => self.toggle_current_pin(),
            Action::MoveTabLeft | Action::MoveTabRight => {
                self.move_active_tab(action == Action::MoveTabRight)
            }
            Action::MoveLineUp | Action::MoveLineDown => {
                if let Some(doc) = self.current()
                    && let Some((source, selection)) = workspace::move_lines(
                        &doc.text,
                        editor_selection(doc, ctx),
                        action == Action::MoveLineDown,
                    )
                {
                    self.show_page(workbench::Page::Editor, ctx);
                    self.replace_editor_selection(source, selection, ctx);
                }
            }
            Action::Refresh => {
                self.entries.clear();
                self.index_root = None;
                self.index_rx = None;
                self.file_index.clear();
                self.load_workspace_settings();
            }
            Action::Find => {
                if self.active.is_some() {
                    self.show_page(workbench::Page::Editor, ctx);
                    self.find.open = true;
                    self.find.focus = true;
                    self.completion = None;
                }
            }
            Action::Undo
            | Action::Redo
            | Action::Cut
            | Action::Copy
            | Action::Paste
            | Action::SelectAll => self.edit_action(action, ctx),
            Action::ToggleComment => {
                if let Some(doc) = self.current() {
                    let (start, end) = editor_selection(doc, ctx);
                    if let Some((text, selection)) =
                        workspace::toggle_comment(&doc.text, start, end, doc.language)
                    {
                        self.replace_editor_selection(text, selection, ctx);
                    }
                }
            }
            Action::WorkspaceSearch => {
                self.show_page(workbench::Page::Editor, ctx);
                self.explorer = true;
                self.sidebar_placeholder = None;
                self.search_mode = true;
                self.search_focus = true;
                self.completion = None;
            }
            Action::SourceControl => self.show_placeholder(source_control::TITLE, true, ctx),
            Action::GoTo => {
                if self.active.is_some() {
                    self.show_switcher(":", ctx);
                }
            }
            Action::GoBack | Action::GoForward => self.navigate_editor(action == Action::GoForward),
            Action::GoToDefinition => {
                if let Some(doc) = self.current() {
                    let (document, revision, cursor) = (
                        doc.id,
                        doc.revision,
                        language::byte_at(&doc.text, doc.cursor),
                    );
                    self.completion = None;
                    self.pending_definition = self
                        .request_language_feature(lsp::Feature::Definition, cursor, ctx)
                        .map(|request| (request, document, revision));
                    self.status = if self.pending_definition.is_some() {
                        "Looking up definition…"
                    } else {
                        "Configure a language server and save the file to go to a definition."
                    }
                    .into();
                }
            }
            Action::CommandPalette => self.show_switcher(">", ctx),
            Action::QuickOpen => self.show_switcher("", ctx),
            Action::Complete => {
                if self.active.is_some() {
                    if self.bench.page != workbench::Page::Editor {
                        self.show_page(workbench::Page::Editor, ctx);
                    }
                    self.focus_editor = true;
                    self.manual_completion = true;
                }
            }
            Action::Preview | Action::BrowserPreview => {
                self.show_page(workbench::Page::Editor, ctx);
                self.live_preview(action == Action::BrowserPreview || self.prefs.preview_in_browser)
            }
            Action::StopPreview => self.stop_preview(),
            Action::ToggleExplorer => self.explorer = !self.explorer,
            Action::ToggleOutput => {
                self.output_visible = !self.output_visible;
                if self.output_visible {
                    if self.terminals.is_empty() {
                        self.new_terminal(ctx);
                    }
                    self.terminal_focus = true;
                    self.completion = None;
                } else {
                    self.focus_editor = true;
                }
            }
            Action::NewTerminal => self.new_terminal(ctx),
            Action::OpenRunAndDebug => self.show_placeholder("Run and Debug", true, ctx),
            Action::ToggleWrap => {
                self.prefs.editor.word_wrap = !self.prefs.editor.word_wrap;
                self.save_preferences(ctx);
            }
            Action::ToggleSplit => self.toggle_split(ctx),
            Action::FocusEditorOne | Action::FocusEditorTwo => {
                self.focus_split(action == Action::FocusEditorTwo, ctx)
            }
            Action::ToggleTheme => {
                self.prefs.theme = if self.theme.dark { "light" } else { "dark" }.into();
                self.save_preferences(ctx);
            }
            Action::Preferences => self.show_page(workbench::Page::Preferences, ctx),
            Action::Keybindings => self.show_page(workbench::Page::Keybindings, ctx),
            Action::Extensions => self.show_page(workbench::Page::Extensions, ctx),
            Action::InstallExtension => self.install_extension(ctx),
            Action::OpenSettingsFile => {
                let path = settings::Preferences::path();
                if path.is_file() {
                    self.open(path);
                } else {
                    match self.prefs.save() {
                        Ok(()) => self.open(path),
                        Err(error) => {
                            self.status = format!("Could not create Settings JSON: {error}")
                        }
                    }
                }
            }
            Action::ReloadPreferences => match settings::Preferences::load() {
                Ok(preferences) => {
                    self.prefs = preferences;
                    self.apply_preferences(ctx);
                    self.status = "Preferences reloaded.".into();
                    self.load_workspace_settings();
                }
                Err(error) => self.status = format!("Could not reload Preferences: {error}"),
            },
            Action::About => self.about = true,
            Action::ServerConfig => {
                let path = lsp::config_path();
                let result = (|| -> io::Result<()> {
                    fs::create_dir_all(path.parent().unwrap())?;
                    match fs::OpenOptions::new()
                        .create_new(true)
                        .write(true)
                        .open(&path)
                    {
                        Ok(mut file) => {
                            use io::Write;
                            file.write_all(b"{\n}\n")?;
                        }
                        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                        Err(error) => return Err(error),
                    }
                    Ok(())
                })();
                match result {
                    Ok(()) => self.open(path),
                    Err(error) => {
                        self.status = format!("Could not open language server settings: {error}")
                    }
                }
            }
            Action::ReloadServers => match lsp::read_config() {
                Ok(config) => {
                    self.servers.clear();
                    self.server_configs = config;
                    self.status = "Language server settings reloaded.".into();
                }
                Err(error) => {
                    self.status = format!("Could not load language server settings: {error}")
                }
            },
        }
        ctx.request_repaint();
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if self.source_control.showing_diff()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.source_control.close_diff();
            return;
        }
        let command = Modifiers::COMMAND;
        let shift = command | Modifiers::SHIFT;
        let editor_focused = self.bench.page == workbench::Page::Editor
            && self.active.is_some_and(|id| {
                ctx.memory(|memory| memory.has_focus(Id::new(("document-editor", id))))
            });
        for (shortcut, action) in self.custom_shortcuts(editor_focused) {
            if ctx.input_mut(|input| input.consume_shortcut(&shortcut)) {
                self.invoke(action, ctx);
                return;
            }
        }
        if ctx.input_mut(|input| {
            let translated = input.modifiers.command
                && input.modifiers.shift
                && input.events.iter().any(|event| matches!(event, Event::Cut));
            if translated {
                input.events.retain(|event| !matches!(event, Event::Cut));
            }
            translated
        }) {
            self.dispatch(Action::Extensions, ctx);
            return;
        }
        let terminal_focused = self.output_visible
            && self
                .terminal_id
                .is_some_and(|id| ctx.memory(|memory| memory.has_focus(Id::new(("terminal", id)))));
        if !terminal_focused {
            if self.key_chord.is_some_and(|until| Instant::now() <= until) {
                let action = ctx.input_mut(|input| {
                    if input.consume_key(Modifiers::NONE, Key::S) {
                        input.events.retain(|event| !matches!(event, Event::Text(text) if text.eq_ignore_ascii_case("s")));
                        Some(Action::SaveAll)
                    } else if input.consume_key(command, Key::W) || input.consume_key(Modifiers::NONE, Key::W) {
                        input.events.retain(|event| !matches!(event, Event::Text(text) if text.eq_ignore_ascii_case("w")));
                        Some(Action::CloseAll)
                    }
                    else { None }
                });
                if let Some(action) = action {
                    self.key_chord = None;
                    self.status.clear();
                    self.dispatch(action, ctx);
                    return;
                }
            } else if self.key_chord.take().is_some() && self.status.starts_with("Ctrl+K pressed") {
                self.status.clear();
            }
            if ctx.input_mut(|input| input.consume_key(command, Key::K)) {
                self.key_chord = Some(Instant::now() + Duration::from_secs(2));
                self.status = "Ctrl+K pressed · S saves all · Ctrl+W closes unpinned tabs".into();
                ctx.request_repaint_after(Duration::from_secs(2));
                return;
            }
        }
        for (modifiers, key, action) in [
            (shift, Key::O, Action::OpenFolder),
            (shift, Key::S, Action::SaveAs),
            (shift, Key::F, Action::WorkspaceSearch),
            (shift, Key::G, Action::SourceControl),
            (shift, Key::L, Action::Preview),
            (shift, Key::P, Action::CommandPalette),
            (shift, Key::X, Action::Extensions),
            (shift, Key::T, Action::ReopenTab),
            (shift, Key::PageUp, Action::MoveTabLeft),
            (shift, Key::PageDown, Action::MoveTabRight),
            (shift, Key::Backtick, Action::NewTerminal),
            (Modifiers::NONE, Key::F1, Action::CommandPalette),
            (Modifiers::NONE, Key::F5, Action::OpenRunAndDebug),
            (Modifiers::NONE, Key::F12, Action::GoToDefinition),
            (command, Key::N, Action::New),
            (command, Key::O, Action::OpenFile),
            (command, Key::S, Action::Save),
            (command, Key::W, Action::Close),
            (command, Key::F4, Action::Close),
            (command, Key::F, Action::Find),
            (command, Key::Slash, Action::ToggleComment),
            (command, Key::G, Action::GoTo),
            (command, Key::P, Action::QuickOpen),
            (command, Key::Space, Action::Complete),
            (command, Key::B, Action::ToggleExplorer),
            (command, Key::Comma, Action::Preferences),
            (command, Key::Backslash, Action::ToggleSplit),
            (command, Key::Num1, Action::FocusEditorOne),
            (command, Key::Num2, Action::FocusEditorTwo),
            (command, Key::Backtick, Action::ToggleOutput),
            (Modifiers::ALT, Key::Z, Action::ToggleWrap),
            (Modifiers::ALT, Key::ArrowLeft, Action::GoBack),
            (Modifiers::ALT, Key::ArrowRight, Action::GoForward),
            (Modifiers::ALT, Key::ArrowUp, Action::MoveLineUp),
            (Modifiers::ALT, Key::ArrowDown, Action::MoveLineDown),
        ] {
            if !editor_focused && matches!(action, Action::MoveLineUp | Action::MoveLineDown) {
                continue;
            }
            if self.prefs.keybindings.iter().any(|(id, key)| {
                extension_action(id) == Some(action) && workbench::parse_key(key).is_some()
            }) {
                continue;
            }
            if terminal_focused
                && matches!(
                    action,
                    Action::New
                        | Action::Close
                        | Action::Find
                        | Action::ToggleComment
                        | Action::GoTo
                        | Action::GoBack
                        | Action::GoForward
                        | Action::ToggleExplorer
                        | Action::Complete
                )
            {
                continue;
            }
            if ctx.input_mut(|input| {
                if !input.consume_key(modifiers, key) {
                    return false;
                }
                // Windows can emit text and a key event for the same Alt shortcut.
                if action == Action::ToggleWrap {
                    input.events.retain(|event| !matches!(event, Event::Text(text) if text.eq_ignore_ascii_case("z")));
                }
                true
            }) {
                self.dispatch(action, ctx);
            }
        }
        if editor_focused && self.snippet_session.is_some() {
            let previous = ctx.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::Tab));
            let next =
                previous || ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Tab));
            if next {
                self.advance_snippet(previous);
                return;
            }
            if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
                self.snippet_session = None;
                self.completion = None;
                return;
            }
        }
        let previous =
            ctx.input_mut(|input| input.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab));
        if (previous || ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Tab)))
            && !self.docs.is_empty()
        {
            let count = self.docs.len();
            let next =
                (self.active_index().unwrap_or(0) + if previous { count - 1 } else { 1 }) % count;
            self.activate(self.docs[next].id);
        }
        if self.completion.is_some() {
            let mut accept = false;
            let mut dismiss = false;
            if let Some(completion) = self.completion.as_mut() {
                ctx.input_mut(|input| {
                    dismiss = input.consume_key(Modifiers::NONE, Key::Escape);
                    if !completion.items.is_empty() {
                        let count = completion.items.len();
                        if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                            completion.selected = (completion.selected + 1) % count;
                        }
                        if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                            completion.selected = (completion.selected + count - 1) % count;
                        }
                        accept = input.consume_key(Modifiers::NONE, Key::Tab)
                            || input.consume_key(Modifiers::NONE, Key::Enter);
                    }
                });
            }
            if dismiss {
                self.completion = None;
            }
            if accept {
                self.accept_completion(ctx);
            }
        } else if self.find.open
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.find.open = false;
            self.focus_editor = true;
        }
    }

    fn menu_action_enabled(&self, action: Action) -> bool {
        match action {
            Action::GoBack | Action::GoForward => {
                self.tab_state.can_go(action == Action::GoForward)
            }
            Action::ReopenTab => self.tab_state.can_reopen(),
            Action::MoveTabLeft | Action::MoveTabRight => self.docs.len() > 1,
            Action::FocusEditorOne | Action::FocusEditorTwo => self.split.is_some(),
            Action::CloseAll => !self.docs.is_empty(),
            Action::StopPreview => self.preview.is_some(),
            Action::Close
            | Action::PinTab
            | Action::Save
            | Action::SaveAs
            | Action::Find
            | Action::GoTo
            | Action::GoToDefinition
            | Action::SelectAll
            | Action::Undo
            | Action::Redo
            | Action::Cut
            | Action::Copy
            | Action::Paste
            | Action::ToggleComment
            | Action::Complete => self.active.is_some(),
            _ => true,
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let text = if self.status.is_empty() {
                self.root
                    .as_ref()
                    .and_then(|root| root.file_name())
                    .map_or("Ready".into(), |name| name.to_string_lossy())
            } else {
                self.status.as_str().into()
            };
            let status_width = if self.active.is_some() {
                (ui.available_width() - 300.0).max(120.0)
            } else {
                ui.available_width()
            };
            ui.allocate_ui_with_layout(
                vec2(status_width, 18.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add(
                        Label::new(RichText::new(text).size(12.0).color(self.theme.muted))
                            .truncate(),
                    );
                },
            );
            if let Some(index) = self.active_index() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let doc = &self.docs[index];
                    let name = doc
                        .extension_language
                        .as_deref()
                        .and_then(|id| self.extensions.language(id))
                        .map_or(doc.language.name(), |language| language.name.as_str());
                    ui.label(
                        RichText::new(name)
                            .monospace()
                            .size(11.0)
                            .color(self.theme.muted),
                    )
                    .on_hover_text("Detected language");
                    let byte = language::byte_at(&doc.text, doc.cursor);
                    let before = &doc.text[..byte];
                    let line = before.bytes().filter(|&byte| byte == b'\n').count() + 1;
                    let col = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
                    ui.label(
                        RichText::new(format!("Ln {line}, Col {col}"))
                            .monospace()
                            .size(11.0)
                            .color(self.theme.muted),
                    );
                    ui.label(
                        RichText::new("UTF-8")
                            .monospace()
                            .size(11.0)
                            .color(self.theme.muted),
                    );
                    ui.label(
                        RichText::new(doc.line_ending())
                            .monospace()
                            .size(11.0)
                            .color(self.theme.muted),
                    );
                    let editor = self.editor_settings(doc);
                    ui.label(
                        RichText::new(if editor.indent_with_spaces {
                            format!("Spaces {}", editor.tab_width)
                        } else {
                            "Tabs".into()
                        })
                        .monospace()
                        .size(11.0)
                        .color(self.theme.muted),
                    );
                });
            }
        });
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        if self.sidebar_placeholder == Some(source_control::TITLE) {
            self.source_control_panel(ui);
            return;
        }
        if let Some(section) = self.sidebar_placeholder {
            ui.heading(section);
            ui.add_space(8.0);
            ui.label(RichText::new("This view is a placeholder.").color(self.theme.muted));
            return;
        }
        use collapsing_header::CollapsingState;
        use icons::Icon;

        if self.search_mode {
            ui.strong("Search");
            ui.separator();
            self.workspace_search(ui);
            return;
        }
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            ui.strong("Explorer");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button(Icon::More.text(14.0), |ui| {
                    if ui.button("New file").clicked() {
                        self.new_document(Language::Text, "");
                        ui.close();
                    }
                    if ui.button("Open folder…").clicked() {
                        self.dispatch(Action::OpenFolder, ui.ctx());
                        ui.close();
                    }
                })
                .response
                .on_hover_text("Explorer actions");
            });
        });
        let Some(root) = self.root.clone() else {
            ui.label(RichText::new("Workspace").strong());
            ui.add_space(4.0);
            if ui.button("Open folder…").clicked() {
                self.dispatch(Action::OpenFolder, ui.ctx());
            }
            if !self.docs.is_empty() {
                ui.add_space(12.0);
                ui.label(RichText::new("Open files").color(self.theme.muted).small());
            }
            self.open_editor_rows(ui);
            return;
        };
        let mut open_editors = CollapsingState::load_with_default_open(
            ui.ctx(),
            ui.make_persistent_id("workspace-open-editors"),
            false,
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            icons::disclosure_label(ui, &mut open_editors, "Open Editors", self.theme.muted);
        });
        open_editors.show_body_unindented(ui, |ui| {
            if self.docs.is_empty() {
                ui.label(
                    RichText::new("No open editors")
                        .small()
                        .color(self.theme.muted),
                );
            } else {
                ScrollArea::vertical()
                    .max_height(130.0)
                    .show(ui, |ui| self.open_editor_rows(ui));
            }
        });
        ui.separator();

        let mut folder = CollapsingState::load_with_default_open(
            ui.ctx(),
            ui.make_persistent_id(("explorer-root", &root)),
            true,
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().button_padding = vec2(3.0, 2.0);
                for (icon, description) in [
                    (Icon::CollapseAll, "Collapse folders"),
                    (Icon::Refresh, "Refresh Explorer"),
                    (Icon::NewFile, "New file"),
                ] {
                    if ui
                        .add(Button::new(icon.text(14.0)).frame(false))
                        .on_hover_text(description)
                        .clicked()
                    {
                        match icon {
                            Icon::CollapseAll => self.directories.clear(),
                            Icon::Refresh => self.entries.clear(),
                            Icon::NewFile => self.new_document(Language::Text, ""),
                            _ => unreachable!(),
                        }
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    icons::disclosure_label(
                        ui,
                        &mut folder,
                        &root.file_name().unwrap_or_default().to_string_lossy(),
                        self.theme.muted,
                    );
                })
                .response
                .on_hover_text(display_path(&root).display().to_string());
            });
        });
        let root_open = folder.is_open();
        folder.store(ui.ctx());
        if root_open {
            ScrollArea::vertical().id_salt("file_tree").show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                self.tree(ui, &root, 0);
            });
        }
    }

    fn open_editor_rows(&mut self, ui: &mut Ui) {
        let mut active = None;
        for doc in &self.docs {
            ui.horizontal(|ui| {
                let name = doc.name();
                ui.label(icons::file_icon(&name, Some(doc.language_id()), self.theme.dark).text());
                if ui
                    .add(Button::selectable(Some(doc.id) == self.active, &name).truncate())
                    .on_hover_text(name)
                    .clicked()
                {
                    active = Some(doc.id);
                }
            });
        }
        if let Some(id) = active {
            self.activate(id);
        }
    }

    fn tree(&mut self, ui: &mut Ui, dir: &Path, depth: usize) {
        let entries = self
            .entries
            .entry(dir.to_owned())
            .or_insert_with(|| workspace::entries(dir).unwrap_or_default())
            .clone();
        for entry in entries {
            if entry.name.eq_ignore_ascii_case(".git") {
                continue;
            }
            let open = self.directories.contains(&entry.path);
            let active = self.current().and_then(|doc| doc.path.as_ref()) == Some(&entry.path);
            let (row, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::click());
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, active, &entry.name)
            });
            let painter = ui.painter_at(row);
            if active || response.hovered() {
                painter.rect_filled(row, 4.0, self.theme.tint);
            }
            if active {
                painter.rect_filled(
                    Rect::from_min_size(row.min, vec2(2.0, row.height())),
                    1.0,
                    self.theme.accent,
                );
            }
            let icon = row.left_center() + vec2(12.0 + (depth.min(18) * 12) as f32, 0.0);
            if entry.directory {
                painter.text(
                    icon,
                    Align2::CENTER_CENTER,
                    icons::Icon::chevron(open).glyph(),
                    icons::Icon::font(14.0),
                    self.theme.muted,
                );
            } else {
                icons::file_icon(&entry.name, None, self.theme.dark).paint(&painter, icon);
            }
            let label_x = icon.x + 12.0;
            let label_width = (row.right() - label_x - 3.0).max(0.0);
            let mut label = text::LayoutJob::simple(
                entry.name.clone(),
                FontId::proportional(13.0),
                self.theme.ink,
                label_width,
            );
            label.wrap.max_rows = 1;
            let label = painter.layout_job(label);
            painter.galley(
                pos2(label_x, row.center().y - label.size().y / 2.0),
                label,
                self.theme.ink,
            );
            let click = response.on_hover_text(&entry.name).clicked();
            if entry.directory {
                if click && open {
                    self.directories.remove(&entry.path);
                }
                if click && !open {
                    self.directories.insert(entry.path.clone());
                }
                if self.directories.contains(&entry.path) {
                    self.tree(ui, &entry.path, depth + 1);
                }
            } else if click {
                self.open(entry.path);
            }
        }
    }

    fn workspace_search(&mut self, ui: &mut Ui) {
        let Some(root) = self.root.clone() else {
            ui.label("Open a folder to search its files.");
            return;
        };
        let response = ui.add(
            TextEdit::singleline(&mut self.search_query)
                .hint_text("Search file contents…")
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut self.search_focus) {
            response.request_focus();
        }
        let enter = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        if ui.button("Find in workspace").clicked() || enter {
            self.start_workspace_search(root, ui.ctx());
        }
        if self.search_channel.is_some() {
            ui.spinner();
        }
        let mut target = None;
        ScrollArea::vertical().show(ui, |ui| {
            for result in &self.search_results {
                let label = format!(
                    "{}:{}",
                    result
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                    result.line + 1
                );
                let text = format!("{label}\n{}", result.text);
                if ui
                    .add(Button::new(text).frame(false).wrap())
                    .on_hover_text(display_path(&result.path).display().to_string())
                    .clicked()
                {
                    target = Some((result.path.clone(), result.line));
                }
            }
        });
        if let Some((path, line)) = target {
            let same = self.current().and_then(|doc| doc.path.as_ref()) == Some(&path);
            self.open(path);
            self.jump_to_position(line, 0, same);
        }
    }

    fn start_workspace_search(&mut self, root: PathBuf, ctx: &Context) {
        if self.search_query.trim().is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let query = self.search_query.clone();
        let buffers = self.dirty_buffers();
        let ctx = ctx.clone();
        self.search_channel = Some(rx);
        self.search_results.clear();
        thread::spawn(move || {
            let _ = tx.send(workspace::find(&root, &query, &buffers));
            ctx.request_repaint();
        });
    }

    fn breadcrumbs(&self, ui: &mut Ui) {
        let Some(doc) = self.current() else {
            return;
        };
        let label = doc.path.as_ref().map_or_else(
            || doc.name(),
            |path| {
                let relative = self
                    .root
                    .as_ref()
                    .and_then(|root| path.strip_prefix(root).ok());
                let visible =
                    relative.unwrap_or_else(|| path.file_name().map(Path::new).unwrap_or(path));
                visible
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("  ›  ")
            },
        );
        Frame::new()
            .inner_margin(Margin::symmetric(13, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        icons::file_icon(&doc.name(), Some(doc.language_id()), self.theme.dark)
                            .text(),
                    );
                    let response = ui.add(
                        Label::new(RichText::new(label).size(12.0).color(self.theme.muted))
                            .truncate(),
                    );
                    if let Some(path) = &doc.path {
                        response.on_hover_text(display_path(path).display().to_string());
                    }
                });
            });
    }
}

impl Editor {
    fn find_bar(&mut self, ui: &mut Ui) {
        let Some(index) = self.active_index().filter(|_| self.find.open) else {
            return;
        };
        let mut next = false;
        let mut previous = false;
        let mut replace = false;
        let mut replace_all = false;
        Frame::new()
            .fill(self.theme.panel)
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let query = ui.add(
                        TextEdit::singleline(&mut self.find.query)
                            .hint_text("Find in file…")
                            .desired_width(140.0),
                    );
                    if std::mem::take(&mut self.find.focus) {
                        query.request_focus();
                    }
                    if query.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                        if ui.input(|input| input.modifiers.shift) {
                            previous = true;
                        } else {
                            next = true;
                        }
                    }
                    previous |= ui.button("Previous").clicked();
                    next |= ui.button("Next").clicked();
                    ui.label(
                        RichText::new(format!("{} matches", self.find.matches.len()))
                            .small()
                            .color(self.theme.muted),
                    );
                    ui.add(
                        TextEdit::singleline(&mut self.find.replace)
                            .hint_text("Replace with…")
                            .desired_width(120.0),
                    );
                    replace = ui.button("Replace").clicked();
                    replace_all = ui.button("Replace all").clicked();
                    if ui
                        .add(Button::new("×").frame(false))
                        .on_hover_text("Close find")
                        .clicked()
                    {
                        self.find.open = false;
                        self.focus_editor = true;
                    }
                });
            });
        let doc = &mut self.docs[index];
        let key = (doc.id, doc.revision, self.find.query.clone());
        if self.find.cache.as_ref() != Some(&key) {
            self.find.matches = workspace::local_find(&doc.text, &self.find.query);
            self.find.active = None;
            self.find.cache = Some(key);
        }
        let count = self.find.matches.len();
        if count == 0 {
            return;
        }
        if replace || replace_all {
            let mut cursor = doc.cursor;
            let mut text = doc.text.clone();
            if replace_all {
                for range in self.find.matches.iter().rev() {
                    text.replace_range(range.clone(), &self.find.replace);
                }
            } else {
                let range = self.find.matches[self.find.active.unwrap_or(0)].clone();
                cursor = text[..range.start].chars().count() + self.find.replace.chars().count();
                text.replace_range(range, &self.find.replace);
            }
            self.replace_editor_text(text, cursor, ui.ctx());
            return;
        }
        if next || previous {
            let current_byte = language::byte_at(&doc.text, doc.cursor);
            let selected = match (self.find.active, previous) {
                (Some(current), false) => (current + 1) % count,
                (Some(current), true) => (current + count - 1) % count,
                (None, false) => self
                    .find
                    .matches
                    .iter()
                    .position(|range| range.start >= current_byte)
                    .unwrap_or(0),
                (None, true) => self
                    .find
                    .matches
                    .iter()
                    .rposition(|range| range.start < current_byte)
                    .unwrap_or(count - 1),
            };
            self.find.active = Some(selected);
            let range = self.find.matches[selected].clone();
            self.set_selection = Some((
                doc.text[..range.start].chars().count(),
                doc.text[..range.end].chars().count(),
            ));
            self.focus_editor = true;
            self.completion = None;
        }
    }

    fn edit(&mut self, ui: &mut Ui) {
        let Some(index) = self.active_index() else {
            return;
        };
        let current = &self.docs[index];
        let editor = self.editor_settings(current);
        let id = Id::new(("document-editor", current.id));
        if self.switcher.is_none()
            && self.confirm.is_none()
            && self.set_selection.is_none()
            && ui.memory(|memory| memory.has_focus(id))
            && !ui.ctx().input(|input| {
                input
                    .raw
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::Ime(_)))
            })
        {
            let (start, end) = editor_selection(current, ui.ctx());
            let indent = usize::from(editor.tab_width);
            let paired = ui.input(autoclose::input).and_then(|input| {
                autoclose::edit(&current.text, current.language, (start, end), input)
                    .map(|edit| (input, edit))
            });
            if let Some((input, edit)) = paired {
                ui.input_mut(|state| autoclose::consume(state, input));
                match edit {
                    autoclose::Edit::Replace(text, selection) => {
                        self.replace_editor_selection(text, selection, ui.ctx());
                    }
                    autoclose::Edit::Move(cursor) => {
                        self.set_selection = Some((cursor, cursor));
                    }
                }
            } else if editor.automatic_indentation
                && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter))
            {
                let (text, cursor) = workspace::smart_newline(
                    current,
                    start,
                    end,
                    indent,
                    editor.indent_with_spaces,
                );
                self.replace_editor_text(text, cursor, ui.ctx());
            } else {
                let backwards = ui.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::Tab));
                let forwards = !backwards
                    && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Tab));
                if (backwards || forwards)
                    && let Some((text, selection)) = workspace::indent_selection(
                        current,
                        start,
                        end,
                        indent,
                        editor.indent_with_spaces,
                        backwards,
                    )
                {
                    self.replace_editor_selection(text, selection, ui.ctx());
                }
            }
        }
        let doc = &mut self.docs[index];
        let interactive = ui.memory(|memory| memory.allows_interaction(ui.layer_id()));
        let selection = if interactive {
            self.set_selection.take()
        } else {
            None
        };
        if let Some((start, end)) = selection {
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(text::CCursorRange::two(
                text::CCursor::new(start),
                text::CCursor::new(end),
            )));
            TextEdit::store_state(ui.ctx(), id, state);
        }
        if interactive && std::mem::take(&mut self.focus_editor) {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        let old_cursor = doc.cursor;
        let language = doc.language;
        let mode_id = doc.language_id().to_owned();
        let font_size = f32::from(editor.font_size);
        let line_numbers = editor.line_numbers;
        let edit_commands: Vec<_> = self
            .extensions
            .enabled()
            .flat_map(|package| {
                package
                    .commands
                    .iter()
                    .filter(|command| command.editor_menu)
                    .map(|command| {
                        (
                            package.id.clone(),
                            command.id.clone(),
                            command.title.clone(),
                        )
                    })
            })
            .collect();
        let mut invocation = None;
        let highlighter = &mut self.highlighter;
        let min_height = ui.available_height().max(1.0);
        let width = ui.available_width();
        let wrap = editor.word_wrap;
        let canvas = ui.available_rect_before_wrap();
        let overview = editor.minimap && width >= 580.0 && min_height >= 120.0;
        let divider = canvas.right() - if overview { 92.0 } else { 0.0 };
        let edit_rect = Rect::from_min_max(canvas.min, pos2(divider, canvas.bottom()));
        let width = edit_rect.width();
        let view = ui
            .scope_builder(UiBuilder::new().max_rect(edit_rect), |ui| {
                ScrollArea::new([!wrap, true])
                    .id_salt(("editor-scroll", doc.id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let lines = doc.text.bytes().filter(|&byte| byte == b'\n').count() + 1;
                            let gutter_width = if line_numbers {
                                28.0 + (lines.ilog10() as f32 * 8.0)
                            } else {
                                4.0
                            };
                            let (gutter, _) = ui.allocate_exact_size(
                                vec2(gutter_width, min_height),
                                Sense::hover(),
                            );
                            let mut layouter = |ui: &Ui,
                                                source: &dyn TextBuffer,
                                                wrap_width: f32|
                             -> Arc<Galley> {
                                let mut job = highlighter.job(
                                    doc.id,
                                    doc.revision,
                                    language,
                                    &mode_id,
                                    source.as_str(),
                                    editor,
                                );
                                if wrap {
                                    job.wrap.max_width = wrap_width;
                                }
                                ui.fonts_mut(|fonts| fonts.layout_job(job))
                            };
                            let active_line = ui.painter().add(Shape::Noop);
                            let guides = ui.painter().add(Shape::Noop);
                            let output = TextEdit::multiline(&mut doc.text)
                                .id(id)
                                .code_editor()
                                .frame(false)
                                .font(FontId::monospace(font_size))
                                .margin(Margin::symmetric(4, 10))
                                .desired_width((width - gutter_width - 12.0).max(48.0))
                                .min_size(vec2(0.0, min_height))
                                .layouter(&mut layouter)
                                .show(ui);
                            if editor.indent_guides {
                                ui.painter().set(
                                    guides,
                                    editor_chrome::indentation_guides(
                                        &output.galley,
                                        output.galley_pos,
                                        ui.clip_rect(),
                                        editor.tab_width,
                                        self.theme.line,
                                    ),
                                );
                            }
                            if !edit_commands.is_empty() {
                                output.response.context_menu(|ui| {
                                    for (package, command, title) in &edit_commands {
                                        if ui.button(title).clicked() {
                                            invocation = Some(workbench::Invocation::Extension {
                                                package: package.clone(),
                                                command: command.clone(),
                                            });
                                            ui.close();
                                        }
                                    }
                                });
                            }
                            if line_numbers {
                                paint_line_numbers(
                                    ui,
                                    &output.galley,
                                    gutter.right() - 4.0,
                                    output.galley_pos.y,
                                    self.theme.muted,
                                );
                            }
                            let cursor = output
                                .cursor_range
                                .map(|range| range.primary.index)
                                .unwrap_or(doc.cursor);
                            let cursor = cursor.min(doc.text.chars().count());
                            let caret = output
                                .galley
                                .pos_from_cursor(text::CCursor::new(cursor))
                                .translate(output.galley_pos.to_vec2());
                            if output.response.has_focus() {
                                let from = pos2(gutter.right() + 2.0, caret.top());
                                let to = pos2(ui.clip_rect().right(), caret.bottom());
                                if to.x > from.x {
                                    ui.painter().set(
                                        active_line,
                                        Shape::rect_filled(
                                            Rect::from_min_max(from, to),
                                            0.0,
                                            self.theme.accent.gamma_multiply(0.055),
                                        ),
                                    );
                                }
                            }
                            if selection.is_some() {
                                ui.scroll_to_rect(caret.expand(20.0), None);
                            }
                            let anchor = caret.left_bottom() + vec2(0.0, 3.0);
                            (
                                output.response.changed(),
                                output.response.has_focus(),
                                cursor,
                                anchor,
                                ui.clip_rect(),
                                output.galley,
                            )
                        })
                        .inner
                    })
            })
            .inner;
        if overview {
            let map = Rect::from_min_max(pos2(divider, canvas.top()), canvas.max);
            editor_chrome::minimap(ui, map, &view.inner.5, &view, self.theme);
        }
        let (changed, focused, cursor, anchor, clip, _) = view.inner;
        doc.cursor = cursor;
        if old_cursor != cursor {
            ui.ctx().request_repaint();
        }
        if changed {
            doc.revision += 1;
            self.find.active = None;
            if let Some(session) = &mut self.snippet_session
                && !session.apply_edit(&doc.text)
            {
                self.snippet_session = None;
            }
        }
        let editor = if changed && self.redetect_language(index) {
            ui.ctx().request_repaint();
            self.editor_settings(&self.docs[index])
        } else {
            editor
        };
        let doc = &self.docs[index];
        let manual = std::mem::take(&mut self.manual_completion);
        let in_line_comment = doc.language.line_comment().is_some_and(|prefix| {
            let byte = language::byte_at(&doc.text, cursor);
            doc.text[..byte]
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .trim_start()
                .starts_with(prefix)
        });
        if manual
            || (changed
                && focused
                && editor.automatic_suggestions
                && !in_line_comment
                && self.snippet_session.is_none())
        {
            self.open_completion(cursor, anchor, manual, ui.ctx());
        } else if old_cursor != cursor
            || !clip.expand(6.0).contains(anchor)
            || (!focused && !ui.ctx().is_pointer_over_area())
        {
            self.completion = None;
        } else if let Some(completion) = &mut self.completion {
            completion.anchor = anchor;
        }
        if changed {
            self.refresh_preview();
        }
        if let Some(invocation) = invocation {
            self.invoke(invocation, ui.ctx());
        }
    }

    fn open_completion(&mut self, cursor: usize, anchor: Pos2, manual: bool, ctx: &Context) {
        let Some(doc) = self.current() else {
            return;
        };
        let byte = language::byte_at(&doc.text, cursor);
        let related: Vec<_> = self
            .docs
            .iter()
            .filter(|other| other.id != doc.id && other.language_id() == doc.language_id())
            .take(8)
            .map(|doc| doc.text.as_str())
            .collect();
        let prefix = language::prefix(&doc.text, byte);
        let token_start = doc.text[..byte].rfind(char::is_whitespace).map_or(0, |at| {
            at + doc.text[at..].chars().next().unwrap().len_utf8()
        });
        let current_extension = doc
            .path
            .as_ref()
            .and_then(|path| path.extension())
            .and_then(|ext| ext.to_str());
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        for snippet in self.extensions.enabled().flat_map(|item| &item.snippets) {
            if items.len() == 35 {
                break;
            }
            if !snippet.languages.is_empty()
                && !snippet.languages.iter().any(|language| {
                    language == "*"
                        || language == doc.language_id()
                        || (language == "javascriptreact" && current_extension == Some("jsx"))
                        || (language == "typescriptreact" && current_extension == Some("tsx"))
                })
            {
                continue;
            }
            let label = snippet.prefix.to_lowercase();
            let replacement = [token_start..byte, prefix.clone()]
                .into_iter()
                .find(|range| {
                    let query = &doc.text[range.clone()];
                    (manual || query.chars().count() >= 2)
                        && label.starts_with(&query.to_lowercase())
                });
            if let Some(range) = replacement
                && seen.insert(label)
            {
                items.push(Suggestion {
                    label: snippet.prefix.clone(),
                    insert: snippet.body.clone(),
                    detail: "Extension snippet",
                    range,
                    additional_edits: Vec::new(),
                });
            }
        }
        items.extend(
            language::complete(doc.language, &doc.text, byte, &related, manual)
                .into_iter()
                .filter(|item| !seen.contains(&item.label.to_lowercase()))
                .take(40_usize.saturating_sub(items.len())),
        );
        let (document, revision) = (doc.id, doc.revision);
        let trigger = manual
            || language::prefix(&doc.text, byte).len() >= 2
            || doc.text[..byte].ends_with('.');
        let due =
            (trigger && doc.path.is_some() && self.server_configs.contains_key(doc.language_id()))
                .then(|| {
                    Instant::now()
                        + if manual {
                            Duration::ZERO
                        } else {
                            Duration::from_millis(320)
                        }
                });
        self.completion = (!items.is_empty() || due.is_some()).then_some(Completion {
            items,
            selected: 0,
            document,
            revision,
            cursor,
            anchor,
            request: None,
            due,
        });
        if manual {
            self.send_completion_request(ctx);
        } else if let Some(due) = due {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
    }

    fn send_completion_request(&mut self, ctx: &Context) {
        let Some(completion) = &self.completion else {
            return;
        };
        let Some(doc) = self.current() else {
            return;
        };
        if (doc.id, doc.revision, doc.cursor)
            != (completion.document, completion.revision, completion.cursor)
        {
            return;
        }
        let byte = language::byte_at(&doc.text, completion.cursor);
        let request = self.request_language_feature(lsp::Feature::Completion, byte, ctx);
        if let Some(completion) = &mut self.completion {
            completion.request = request;
            completion.due = None;
        }
    }

    fn request_language_feature(
        &mut self,
        feature: lsp::Feature,
        byte: usize,
        ctx: &Context,
    ) -> Option<u64> {
        let doc = self.current()?;
        let server = doc.path.as_ref().and_then(|path| {
            let key = doc.language_id();
            Some((
                self.root_for(path)?,
                key.to_owned(),
                self.server_configs.get(key)?.clone(),
                path.clone(),
                doc.text.clone(),
            ))
        });
        server.and_then(|(root, key, config, path, text)| {
            self.lsp_serial += 1;
            let request = self.lsp_serial;
            let session = self
                .servers
                .entry((root.clone(), key.clone()))
                .or_insert_with(|| {
                    lsp::Session::start(
                        config.clone(),
                        display_path(&root),
                        self.lsp_tx.clone(),
                        ctx.clone(),
                    )
                });
            let query = || lsp::Query {
                request,
                path: path.clone(),
                language_id: key.clone(),
                text: text.clone(),
                cursor: byte,
            };
            if !session.request(feature, query()) {
                *session = lsp::Session::start(
                    config,
                    display_path(&root),
                    self.lsp_tx.clone(),
                    ctx.clone(),
                );
                return session.request(feature, query()).then_some(request);
            }
            Some(request)
        })
    }

    fn completion_popup(&mut self, ctx: &Context) {
        let Some(completion) = &mut self.completion else {
            return;
        };
        if completion.items.is_empty() && completion.request.is_none() {
            return;
        }
        let mut target = None;
        let view = ctx.content_rect();
        let mut anchor = completion.anchor;
        anchor.x = anchor
            .x
            .clamp(view.left(), (view.right() - 305.0).max(view.left()));
        if anchor.y + 222.0 > view.bottom() {
            anchor.y = (anchor.y - 225.0).max(view.top());
        }
        let window = Area::new(Id::new("completions"))
            .order(Order::Foreground)
            .fixed_pos(anchor)
            .show(ctx, |ui| {
                Frame::popup(ui.style())
                    .fill(self.theme.paper)
                    .stroke(Stroke::new(1.0_f32, self.theme.line))
                    .inner_margin(5)
                    .show(ui, |ui| {
                        ui.set_width(280.0);
                        if completion.request.is_some() && completion.items.is_empty() {
                            ui.label("Waiting for language server…");
                        }
                        ScrollArea::vertical().max_height(198.0).show(ui, |ui| {
                            for (index, choice) in completion.items.iter().enumerate() {
                                let selected = index == completion.selected;
                                let row = ui.horizontal(|ui| {
                                    let head = ui.add(
                                        Button::selectable(
                                            selected,
                                            RichText::new(&choice.label).monospace(),
                                        )
                                        .truncate(),
                                    );
                                    if head.clicked() {
                                        target = Some(index);
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(choice.detail)
                                                .small()
                                                .color(self.theme.muted),
                                        );
                                    });
                                });
                                if selected
                                    && ctx.input(|input| {
                                        input.key_pressed(Key::ArrowUp)
                                            || input.key_pressed(Key::ArrowDown)
                                    })
                                {
                                    row.response.scroll_to_me(None);
                                }
                            }
                        });
                    });
            });
        if let Some(index) = target {
            completion.selected = index;
            self.accept_completion(ctx);
        } else if window.response.clicked_elsewhere() {
            self.completion = None;
        }
    }

    fn accept_completion(&mut self, ctx: &Context) {
        let Some(completion) = self.completion.take() else {
            return;
        };
        let Some(item) = completion.items.get(completion.selected) else {
            return;
        };
        let Some(index) = self.active_index() else {
            return;
        };
        let doc = &self.docs[index];
        if (doc.id, doc.revision, doc.cursor)
            != (completion.document, completion.revision, completion.cursor)
        {
            return;
        }
        if item.detail == "Extension snippet" {
            let (left, right) = editor_selection(doc, ctx);
            let selected =
                &doc.text[language::byte_at(&doc.text, left)..language::byte_at(&doc.text, right)];
            let filepath = doc.path.as_deref().map(display_path).unwrap_or_default();
            let filename = doc.name();
            let Some(before) = doc.text.get(..item.range.start) else {
                return;
            };
            let line_start = before.rsplit('\n').next().unwrap_or_default();
            let line_end = doc.text[item.range.start..]
                .split('\n')
                .next()
                .unwrap_or_default();
            let current_line = format!("{line_start}{line_end}");
            let expansion = snippets::expand(
                &item.insert,
                snippets::Context {
                    filename: &filename,
                    filepath: &filepath.to_string_lossy(),
                    selected_text: selected,
                    current_line: &current_line,
                    line: before.bytes().filter(|&byte| byte == b'\n').count(),
                },
            );
            let offset = before.chars().count();
            let id = doc.id;
            let stops: Vec<_> = expansion
                .stops
                .into_iter()
                .map(|range| range.start + offset..range.end + offset)
                .collect();
            let mut text = doc.text.clone();
            text.replace_range(item.range.clone(), &expansion.text);
            let (start, end) = (stops[0].start, stops[0].end);
            let session = (stops.len() > 1).then(|| snippets::Session {
                document: id,
                stops,
                index: 0,
                snapshot: text.chars().collect(),
            });
            self.replace_editor_selection(text, (start, end), ctx);
            self.snippet_session = session;
            return;
        }
        let (insert, cursor) = if item.detail == "Language server" {
            (item.insert.clone(), item.insert.chars().count())
        } else {
            snippet(&item.insert)
        };
        let mut edits: Vec<_> = item
            .additional_edits
            .iter()
            .map(|(range, text)| (range, text.as_str(), None))
            .collect();
        edits.push((&item.range, &insert, Some(cursor)));
        edits.sort_by_key(|(range, _, _)| (range.start, range.end));
        let mut text = String::with_capacity(doc.text.len() + insert.len());
        let mut previous = 0;
        let mut cursor = 0;
        for (range, edit, caret) in edits {
            let Some(before) = doc.text.get(previous..range.start) else {
                return;
            };
            if doc.text.get(range.clone()).is_none() {
                return;
            }
            text.push_str(before);
            if let Some(caret) = caret {
                cursor = text.chars().count() + caret;
            }
            text.push_str(edit);
            previous = range.end;
        }
        text.push_str(&doc.text[previous..]);
        self.replace_editor_text(text, cursor, ctx);
    }

    fn replace_editor_text(&mut self, text: String, cursor: usize, ctx: &Context) {
        self.replace_editor_selection(text, (cursor, cursor), ctx);
    }

    fn advance_snippet(&mut self, backwards: bool) {
        let Some(session) = &mut self.snippet_session else {
            return;
        };
        if self.active != Some(session.document) {
            self.snippet_session = None;
            return;
        }
        session.index = if backwards {
            session.index.saturating_sub(1)
        } else {
            session.index + 1
        };
        if let Some(next) = session.stops.get(session.index) {
            self.set_selection = Some((next.start, next.end));
            self.focus_editor = true;
        }
        if session.index + 1 >= session.stops.len() {
            self.snippet_session = None;
        }
        self.completion = None;
    }

    fn replace_editor_selection(&mut self, text: String, selection: (usize, usize), ctx: &Context) {
        let Some(index) = self.active_index() else {
            return;
        };
        let doc = &mut self.docs[index];
        let count = text.chars().count();
        let (start, end) = (selection.0.min(count), selection.1.min(count));
        let id = Id::new(("document-editor", doc.id));
        let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
        let before = state
            .cursor
            .char_range()
            .unwrap_or_else(|| text::CCursorRange::one(text::CCursor::new(doc.cursor)));
        let after = text::CCursorRange::two(text::CCursor::new(start), text::CCursor::new(end));
        let mut undoer = state.undoer();
        undoer.add_undo(&(before, doc.text.clone()));
        undoer.add_undo(&(after, text.clone()));
        state.set_undoer(undoer);
        TextEdit::store_state(ctx, id, state);
        doc.text = text;
        doc.revision += 1;
        self.redetect_language(index);
        self.set_selection = Some((start, end));
        self.focus_editor = true;
        self.completion = None;
        self.snippet_session = None;
        self.refresh_preview();
        ctx.request_repaint();
    }

    fn poll_background(&mut self, ctx: &Context) {
        if let Some(due) = self
            .completion
            .as_ref()
            .and_then(|completion| completion.due)
        {
            let remaining = due.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.send_completion_request(ctx);
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        if let Some(receiver) = &self.search_channel
            && let Ok(matches) = receiver.try_recv()
        {
            self.status = format!("Workspace search · {} matches", matches.len());
            self.search_results = matches;
            self.search_channel = None;
        }
        while let Ok(event) = self.lsp_rx.try_recv() {
            match event {
                lsp::Event::Complete(request, mut items) => {
                    if let Some(completion) = self
                        .completion
                        .as_mut()
                        .filter(|completion| completion.request == Some(request))
                    {
                        completion.request = None;
                        let provided: HashSet<_> =
                            items.iter().map(|item| item.label.clone()).collect();
                        items.extend(
                            completion
                                .items
                                .drain(..)
                                .filter(|item| !provided.contains(&item.label)),
                        );
                        completion.items = items;
                        completion.selected = 0;
                    }
                }
                lsp::Event::Failed(error) => {
                    self.status = format!("Language server: {error}");
                    self.pending_definition = None;
                    if let Some(completion) = &mut self.completion {
                        completion.request = None;
                    }
                }
                lsp::Event::Definition(request, definition) => {
                    if self.current().is_some_and(|doc| {
                        self.pending_definition == Some((request, doc.id, doc.revision))
                    }) {
                        self.pending_definition = None;
                        if let Some(definition) = definition {
                            let path = definition.path.canonicalize().unwrap_or(definition.path);
                            let same =
                                self.current().and_then(|doc| doc.path.as_ref()) == Some(&path);
                            self.open(path.clone());
                            if let Some(doc) = self
                                .current()
                                .filter(|doc| doc.path.as_ref() == Some(&path))
                            {
                                let byte = language::lsp_byte(
                                    &doc.text,
                                    definition.line,
                                    definition.column,
                                );
                                if let Some(byte) = byte {
                                    let cursor = doc.text[..byte].chars().count();
                                    if same {
                                        self.select_editor_location(cursor);
                                    } else {
                                        self.set_selection = Some((cursor, cursor));
                                    }
                                } else {
                                    self.jump_to_position(definition.line, 0, same);
                                }
                            }
                        } else {
                            self.status = "No definition found at the cursor.".into();
                        }
                    }
                }
            }
        }
        if self.completion.as_ref().is_some_and(|completion| {
            completion.items.is_empty() && completion.request.is_none() && completion.due.is_none()
        }) {
            self.completion = None;
        }
        if let Some(receiver) = &self.index_rx {
            match receiver.try_recv() {
                Ok(files) => {
                    self.file_index = files;
                    self.index_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.index_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        for terminal in &mut self.terminals {
            terminal.poll();
        }
        if self.output_visible
            && self
                .terminals
                .iter()
                .any(|terminal| terminal.exit.is_none())
        {
            ctx.request_repaint_after(Duration::from_millis(350));
        }
    }

    fn new_terminal(&mut self, ctx: &Context) {
        self.output_visible = true;
        let root = self
            .root
            .clone()
            .or_else(|| {
                self.current()
                    .and_then(|doc| doc.path.as_deref()?.parent().map(Path::to_owned))
            })
            .or_else(|| env::current_dir().ok());
        let Some(root) = root else {
            self.status = "Could not determine a working folder for the terminal.".into();
            return;
        };
        self.terminal_serial += 1;
        match terminal::Terminal::open(self.terminal_serial, &display_path(&root), ctx) {
            Ok(terminal) => {
                self.terminal_id = Some(terminal.id);
                self.terminals.push(terminal);
                self.terminal_focus = true;
                self.completion = None;
            }
            Err(error) => self.status = format!("Could not start terminal: {error}"),
        }
    }

    fn output_panel(&mut self, ui: &mut Ui) {
        let mut add = false;
        let mut remove = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Terminal").strong().color(self.theme.ink));
            ui.separator();
            for terminal in &self.terminals {
                let label = format!("{} {}", terminal.title, terminal.id);
                if ui
                    .selectable_label(self.terminal_id == Some(terminal.id), label)
                    .clicked()
                {
                    self.terminal_id = Some(terminal.id);
                    self.terminal_focus = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(Button::new("×").frame(false))
                    .on_hover_text("Hide terminal panel")
                    .clicked()
                {
                    self.output_visible = false;
                    self.focus_editor = true;
                }
                if self.terminal_id.is_some() {
                    remove = ui.add(Button::new("Close shell").frame(false)).clicked();
                    if ui.add(Button::new("Copy screen").frame(false)).clicked()
                        && let Some(session) = self
                            .terminals
                            .iter()
                            .find(|session| Some(session.id) == self.terminal_id)
                    {
                        session.copy_visible(ui.ctx());
                    }
                }
                add = ui
                    .add(Button::new("+").frame(false))
                    .on_hover_text("New terminal")
                    .clicked();
            });
        });
        if remove {
            self.terminals
                .retain(|terminal| Some(terminal.id) != self.terminal_id);
            self.terminal_id = self.terminals.last().map(|terminal| terminal.id);
            self.terminal_focus = self.terminal_id.is_some();
        }
        if add {
            self.new_terminal(ui.ctx());
        }
        if let Some(terminal) = self
            .terminals
            .iter_mut()
            .find(|terminal| Some(terminal.id) == self.terminal_id)
        {
            if let Some(exit) = &terminal.exit {
                ui.label(RichText::new(format!("Shell exited · {exit}")).color(self.theme.muted));
            }
            terminal.show(ui, std::mem::take(&mut self.terminal_focus), self.theme);
        } else {
            ui.label(RichText::new("Use + to start a shell.").color(self.theme.muted));
        }
    }

    fn show_switcher(&mut self, prefix: &str, ctx: &Context) {
        self.completion = None;
        self.switcher = Some(quick_open::Switcher::new(prefix));
        let root = self.root.clone().or_else(|| {
            self.current()
                .and_then(|doc| doc.path.as_deref()?.parent().map(Path::to_owned))
        });
        if root == self.index_root {
            return;
        }
        self.file_index.clear();
        self.index_rx = None;
        self.index_root.clone_from(&root);
        if let Some(root) = root {
            let (output, receiver) = mpsc::channel();
            self.index_rx = Some(receiver);
            let ctx = ctx.clone();
            thread::spawn(move || {
                let _ = output.send(quick_open::index(&root));
                ctx.request_repaint();
            });
        }
    }

    fn switcher_dialog(&mut self, ctx: &Context) {
        enum Target {
            Command(workbench::Invocation),
            File(PathBuf),
            Line(usize, usize),
        }
        let command_mode =
            ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::P));
        if command_mode {
            self.show_switcher(">", ctx);
        }
        let Some(switcher) = self.switcher.as_mut() else {
            return;
        };
        let mut target = None;
        let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        let enter = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
        let up = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp));
        let down = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown));

        let modal_id = Id::new("workspace_switcher");
        let area = Modal::default_area(modal_id)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 118.0))
            .default_size(vec2(520.0, 370.0));
        let modal = Modal::new(modal_id).area(area).show(ctx, |ui| {
            ui.set_width(520.0);
            let placeholder = if switcher.query.starts_with('>') {
                "Run a command"
            } else if switcher.query.starts_with(':') {
                "Go to line"
            } else {
                "Search files by name or path"
            };
            let id = Id::new("workspace_switcher_input");
            let opening = switcher.focus && !ui.is_sizing_pass();
            if opening {
                switcher.focus = false;
                let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(
                        switcher.query.chars().count(),
                    ))));
                TextEdit::store_state(ctx, id, state);
            } else if switcher.focus {
                ctx.request_repaint();
            }
            let field = ui.add(
                TextEdit::singleline(&mut switcher.query)
                    .id(id)
                    .hint_text(placeholder)
                    .desired_width(f32::INFINITY),
            );
            if opening {
                field.request_focus();
            }
            if field.changed() {
                switcher.selected = 0;
            }

            let mut matches = Vec::<(usize, String, String, Target)>::new();
            if let Some(query) = switcher.query.strip_prefix('>') {
                let query = query.trim().to_lowercase();
                for &(action, name, shortcut) in COMMANDS {
                    if action == Action::CommandPalette {
                        continue;
                    }
                    if let Some(score) = quick_open::score(name, &query) {
                        matches.push((
                            score,
                            name.into(),
                            shortcut.into(),
                            Target::Command(workbench::Invocation::Core(action)),
                        ));
                    }
                }
                for package in self.extensions.enabled() {
                    for command in &package.commands {
                        if let Some(score) = quick_open::score(&command.title, &query) {
                            matches.push((
                                score,
                                command.title.clone(),
                                package.name.clone(),
                                Target::Command(workbench::Invocation::Extension {
                                    package: package.id.clone(),
                                    command: command.id.clone(),
                                }),
                            ));
                        }
                    }
                }
            } else if let Some(line) = switcher.query.strip_prefix(':') {
                let (number, column) = line.trim().split_once(':').unwrap_or((line.trim(), "1"));
                if let (Some(line), Some(column)) = (
                    number.parse::<usize>().ok().filter(|&line| line > 0),
                    column.parse::<usize>().ok().filter(|&column| column > 0),
                ) {
                    matches.push((
                        0,
                        format!("Go to line {line}, column {column}"),
                        String::new(),
                        Target::Line(line - 1, column - 1),
                    ));
                } else {
                    ui.label(
                        RichText::new("Enter a line number or line:column.")
                            .color(self.theme.muted),
                    );
                }
            } else {
                let query = switcher.query.trim().to_lowercase();
                let mut seen = HashSet::new();
                let open = self.docs.iter().rev().filter_map(|doc| doc.path.as_ref());
                for path in open.chain(&self.file_index) {
                    if !seen.insert(path) {
                        continue;
                    }
                    let display = self
                        .index_root
                        .as_ref()
                        .and_then(|root| path.strip_prefix(root).ok())
                        .unwrap_or(path);
                    if let Some(score) = quick_open::score(&display.to_string_lossy(), &query) {
                        let name = path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        let parent = display
                            .parent()
                            .map(|parent| display_path(parent).display().to_string())
                            .unwrap_or_default();
                        matches.push((score, name, parent, Target::File(path.clone())));
                    }
                }
                if self.index_rx.is_some() {
                    ui.spinner();
                }
                if matches.is_empty() && self.index_rx.is_none() {
                    ui.label(
                        RichText::new(if self.index_root.is_none() {
                            "Open a folder to browse its files."
                        } else {
                            "No matching files."
                        })
                        .color(self.theme.muted),
                    );
                }
            }

            matches.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
            });
            matches.truncate(75);
            if !matches.is_empty() {
                if down {
                    switcher.selected = (switcher.selected + 1) % matches.len();
                }
                if up {
                    switcher.selected = (switcher.selected + matches.len() - 1) % matches.len();
                }
                switcher.selected = switcher.selected.min(matches.len() - 1);
            }
            let height = (matches.len().min(10) as f32 * 32.0).max(35.0);
            ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (index, (_, name, detail, result)) in matches.into_iter().enumerate() {
                        let selected = index == switcher.selected;
                        let (rect, response) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                        if selected || response.hovered() {
                            ui.painter().rect_filled(rect, 4.0, self.theme.tint);
                        }
                        let text_rect = rect.shrink2(vec2(9.0, 0.0));
                        let font = FontId::proportional(13.0);
                        let painter = ui.painter_at(text_rect);
                        let detail = painter.layout_no_wrap(detail, font.clone(), self.theme.muted);
                        let detail_left = text_rect.right() - detail.size().x.min(200.0);
                        painter
                            .with_clip_rect(Rect::from_min_max(
                                pos2(detail_left, text_rect.top()),
                                text_rect.max,
                            ))
                            .galley(
                                pos2(detail_left, text_rect.center().y - detail.size().y / 2.0),
                                detail,
                                self.theme.muted,
                            );
                        painter
                            .with_clip_rect(Rect::from_min_max(
                                text_rect.min,
                                pos2(detail_left - 8.0, text_rect.bottom()),
                            ))
                            .text(
                                text_rect.left_center(),
                                Align2::LEFT_CENTER,
                                &name,
                                font,
                                self.theme.ink,
                            );
                        response.widget_info(|| {
                            WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, &name)
                        });
                        if selected && (up || down) {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() || (enter && selected) {
                            target = Some(result);
                        }
                    }
                });
        });
        if escape || modal.backdrop_response.clicked() {
            self.switcher = None;
            self.focus_editor = true;
        } else if let Some(target) = target {
            self.switcher = None;
            match target {
                Target::Command(action) => self.invoke(action, ctx),
                Target::File(path) => self.open(path),
                Target::Line(line, column) => self.jump_to_position(line, column, true),
            }
        }
    }

    fn dialogs(&mut self, ctx: &Context) {
        if self.about {
            let mut close = false;
            let modal = Modal::new(Id::new("copperline_about")).show(ctx, |ui| {
                ui.heading("Copperline");
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.hyperlink_to(
                    "Icons by Microsoft · CC BY 4.0",
                    "https://github.com/microsoft/vscode-codicons",
                );
                ui.collapsing("Seti file icon notices", |ui| {
                    ui.set_max_width(470.0);
                    ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        ui.label(include_str!("../assets/seti/ThirdPartyNotices.txt"));
                        ui.separator();
                        ui.label(include_str!("../assets/seti/LICENSE.txt"));
                    });
                });
                close = ui.button("Close").clicked();
            });
            if close || modal.should_close() {
                self.about = false;
                self.focus_editor = true;
            }
            return;
        }
        if let Some(confirm) = self.confirm {
            let mut choice = None;
            Modal::new(Id::new("save_changes")).show(ctx, |ui| {
                ui.set_min_width(285.0);
                ui.heading("Save changes?");
                match confirm {
                    Confirm::Tab(id) => {
                        if let Some(doc) = self.docs.iter().find(|doc| doc.id == id) {
                            ui.label(doc.name());
                        }
                    }
                    Confirm::Quit => {
                        ui.label("Your open tabs contain unsaved edits.");
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("Save").fill(self.theme.tint)).clicked() {
                        choice = Some(0);
                    }
                    if ui.button("Discard").clicked() {
                        choice = Some(1);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(2);
                    }
                });
            });
            if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
                choice = Some(2);
            }
            if let Some(choice) = choice {
                let continue_close = match (choice, confirm) {
                    (0, Confirm::Tab(id)) => self.save(id, false),
                    (0, Confirm::Quit) => self.save_all(),
                    (1, _) => true,
                    _ => false,
                };
                if continue_close {
                    match confirm {
                        Confirm::Tab(id) => self.close(id),
                        Confirm::Quit => {
                            self.quitting = true;
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    }
                }
                self.confirm = None;
                self.continue_tab_close(confirm, continue_close);
            }
            return;
        }
        if self.switcher.is_some() {
            self.switcher_dialog(ctx);
        }
    }
}
