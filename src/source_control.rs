use crate::{Action, Editor, Theme, git, icons::Icon};
use eframe::egui::*;
use std::{
    io,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub const TITLE: &str = "Source Control";
const REFRESH: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct State {
    folder: Option<PathBuf>,
    status: Option<git::Status>,
    pending: Option<mpsc::Receiver<Update>>,
    refreshed: Option<Instant>,
    message: String,
    draft: String,
    diff: Option<Diff>,
}

enum Update {
    Status(io::Result<git::Status>),
    Operation {
        result: io::Result<()>,
        status: io::Result<git::Status>,
        committed_message: Option<String>,
    },
    Diff(io::Result<String>),
}

struct Diff {
    name: String,
    staged: bool,
    lines: Option<Vec<String>>,
}

impl State {
    pub fn close_diff(&mut self) {
        self.diff = None;
    }

    pub fn showing_diff(&self) -> bool {
        self.diff.is_some()
    }

    fn set_folder(&mut self, folder: Option<&Path>) {
        if self.folder.as_deref() != folder {
            *self = Self {
                folder: folder.map(Path::to_owned),
                ..Self::default()
            };
        }
    }

    fn poll(&mut self, ctx: &Context, visible: bool) {
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(update) => {
                    self.pending = None;
                    match update {
                        Update::Status(status) => self.set_status(status),
                        Update::Operation {
                            result,
                            status,
                            committed_message,
                        } => {
                            self.set_status(status);
                            match result {
                                Ok(()) => {
                                    if let Some(message) = committed_message {
                                        if self.draft.trim() == message {
                                            self.draft.clear();
                                        }
                                        self.message = "Commit created.".into();
                                    }
                                }
                                Err(error) => self.message = format!("Git action failed: {error}"),
                            }
                        }
                        Update::Diff(content) => {
                            if let Some(diff) = &mut self.diff {
                                let text = match content {
                                    Ok(text) if text.is_empty() => "No diff. Refresh Source Control to check for newer changes.".into(),
                                    Ok(text) => text,
                                    Err(error) => format!("Could not read changes: {error}"),
                                };
                                diff.lines = Some(text.lines().map(str::to_owned).collect());
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.message = "The Git operation stopped unexpectedly.".into();
                }
            }
        }
        if visible && let Some(folder) = self.folder.clone() {
            let remaining = self.refreshed.map_or(Duration::ZERO, |last| {
                REFRESH.saturating_sub(last.elapsed())
            });
            if remaining.is_zero() {
                self.start(ctx, move || Update::Status(git::status(&folder)));
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
    }

    fn set_status(&mut self, status: io::Result<git::Status>) {
        self.refreshed = Some(Instant::now());
        match status {
            Ok(status) => {
                if self.status.is_none() {
                    self.message.clear();
                }
                self.status = Some(status);
            }
            Err(error) => {
                self.status = None;
                self.message = if error.kind() == io::ErrorKind::NotFound {
                    "Git is unavailable. Install Git and add it to PATH.".into()
                } else {
                    error.to_string()
                };
            }
        }
    }

    fn start(&mut self, ctx: &Context, task: impl FnOnce() -> Update + Send + 'static) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        self.pending = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(task());
            ctx.request_repaint();
        });
    }

    fn run(&mut self, ctx: &Context, operation: git::Operation) {
        if let Some(status) = &self.status {
            let root = status.root.clone();
            let unborn = status.unborn;
            let committed_message = match &operation {
                git::Operation::Commit(message) => Some(message.clone()),
                _ => None,
            };
            self.close_diff();
            self.message.clear();
            self.start(ctx, move || {
                let result = git::apply(&root, unborn, operation);
                let status = git::status(&root);
                Update::Operation {
                    result,
                    status,
                    committed_message,
                }
            });
        }
    }
}

impl Editor {
    pub fn poll_source_control(&mut self, ctx: &Context) {
        let folder = self.root.as_deref().or_else(|| {
            let active = self.active?;
            self.docs
                .iter()
                .find(|doc| doc.id == active)?
                .path
                .as_deref()?
                .parent()
        });
        let visible = self.explorer
            && self.sidebar_placeholder == Some(TITLE)
            && self.bench.page == crate::workbench::Page::Editor;
        self.source_control.set_folder(folder);
        self.source_control.poll(ctx, visible);
    }

    pub fn source_control_panel(&mut self, ui: &mut Ui) {
        let state = &mut self.source_control;
        let idle = state.pending.is_none();
        let mut refresh = false;
        ui.horizontal(|ui| {
            ui.strong(TITLE);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                refresh = ui
                    .add_enabled(
                        idle && state.folder.is_some(),
                        Button::new("↻").frame(false),
                    )
                    .on_hover_text("Refresh Git status")
                    .clicked();
            });
        });
        if refresh {
            state.message.clear();
            state.refreshed = None;
            state.poll(ui.ctx(), true);
        }
        if state.folder.is_none() {
            ui.label("Open a folder or a file in a Git repository.");
            if ui.button("Open folder…").clicked() {
                self.dispatch(Action::OpenFolder, ui.ctx());
            }
            return;
        }
        if !state.message.is_empty() {
            ui.label(
                RichText::new(state.message.as_str())
                    .small()
                    .color(self.theme.muted),
            );
        }
        let Some(status) = &state.status else {
            if !idle {
                ui.label("Reading Git status…");
            }
            return;
        };
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(Icon::SourceControl.glyph())
                    .font(Icon::font(15.0))
                    .color(self.theme.accent),
            );
            let repo = status
                .root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            ui.add(Label::new(format!("{repo} · {}", status.branch)).truncate())
                .on_hover_text(status.root.display().to_string());
        });
        ui.add_space(4.0);
        ui.add(
            TextEdit::multiline(&mut state.draft)
                .hint_text("Commit message")
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        let can_commit = idle
            && !state.draft.trim().is_empty()
            && !status.staged.is_empty()
            && status.conflicts.is_empty();
        let mut commit_button =
            Button::new("Commit Staged").min_size(vec2(ui.available_width(), 28.0));
        if can_commit {
            commit_button = commit_button.fill(self.theme.tint);
        }
        let mut request = ui
            .add_enabled(can_commit, commit_button)
            .clicked()
            .then(|| Selection::Operation(git::Operation::Commit(state.draft.trim().into())));
        ui.add_space(6.0);
        if status.staged.is_empty() && status.working.is_empty() && status.conflicts.is_empty() {
            ui.label("Working tree clean.");
        }
        ScrollArea::vertical()
            .id_salt("source-control-changes")
            .show(ui, |ui| {
                for (group, changes) in [
                    (Group::Conflicts, &status.conflicts),
                    (Group::Staged, &status.staged),
                    (Group::Working, &status.working),
                ] {
                    if !changes.is_empty()
                        && let Some(clicked) = change_group(ui, self.theme, group, changes, idle)
                    {
                        request = Some(clicked);
                    }
                }
            });
        match request {
            Some(Selection::Operation(operation)) => state.run(ui.ctx(), operation),
            Some(Selection::Open(path)) => {
                let path = status.root.join(path);
                self.open(path);
            }
            Some(Selection::Diff(change, staged)) => {
                let root = status.root.clone();
                state.diff = Some(Diff {
                    name: change.path.display().to_string(),
                    staged,
                    lines: None,
                });
                self.completion = None;
                self.snippet_session = None;
                state.start(ui.ctx(), move || {
                    Update::Diff(git::diff(&root, &change, staged))
                });
            }
            None => {}
        }
    }

    pub fn source_control_diff(&mut self, ui: &mut Ui) -> bool {
        let Some(diff) = &self.source_control.diff else {
            return false;
        };
        let mut close = false;
        Frame::new().inner_margin(12).show(ui, |ui| {
            ui.horizontal(|ui| {
                close = ui.button("Close diff").clicked();
                ui.add(
                    Label::new(
                        RichText::new(format!(
                            "{} · {}",
                            if diff.staged {
                                "Staged"
                            } else {
                                "Working tree"
                            },
                            diff.name
                        ))
                        .strong(),
                    )
                    .truncate(),
                );
            });
            ui.separator();
            if let Some(lines) = &diff.lines {
                let row_height = ui.text_style_height(&TextStyle::Monospace);
                ui.spacing_mut().item_spacing.y = 0.0;
                ScrollArea::both()
                    .id_salt((&diff.name, diff.staged))
                    .show_rows(ui, row_height, lines.len(), |ui, rows| {
                        for line in &lines[rows] {
                            let color = if line.starts_with("+++")
                                || line.starts_with("---")
                                || line.starts_with("@@")
                            {
                                self.theme.muted
                            } else if line.starts_with('+') {
                                self.theme.accent
                            } else if line.starts_with('-') {
                                self.theme.copper
                            } else {
                                self.theme.ink
                            };
                            ui.add(
                                Label::new(RichText::new(line).monospace().color(color))
                                    .wrap_mode(TextWrapMode::Extend),
                            );
                        }
                    });
            } else {
                ui.label("Reading diff…");
            }
        });
        if close {
            self.source_control.close_diff();
        }
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Conflicts,
    Staged,
    Working,
}

enum Selection {
    Operation(git::Operation),
    Diff(git::Change, bool),
    Open(PathBuf),
}

fn change_group(
    ui: &mut Ui,
    theme: Theme,
    group: Group,
    changes: &[git::Change],
    enabled: bool,
) -> Option<Selection> {
    let (title, button, verb) = match group {
        Group::Conflicts => ("Merge Conflicts", "+", "Mark resolved"),
        Group::Staged => ("Staged Changes", "−", "Unstage"),
        Group::Working => ("Changes", "+", "Stage"),
    };
    let operation = |changes| {
        if group == Group::Staged {
            git::Operation::Unstage(changes)
        } else {
            git::Operation::Stage(changes)
        }
    };
    let mut selected = None;
    ui.separator();
    let header_id = ui.make_persistent_id(title);
    let mut section =
        collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), header_id, true);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        crate::icons::disclosure_label(ui, &mut section, title, theme.muted);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if group != Group::Conflicts
                && ui
                    .add_enabled(enabled, Button::new(button).frame(false))
                    .on_hover_text(format!("{verb} all files in this group"))
                    .clicked()
            {
                selected = Some(Selection::Operation(operation(changes.to_vec())));
            }
            ui.label(RichText::new(changes.len().to_string()).color(theme.muted));
        });
    });
    section.show_body_unindented(ui, |ui| {
        for change in changes {
            ui.push_id(&change.path, |ui| {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 22.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if ui
                            .add_enabled(enabled, Button::new(button).frame(false))
                            .on_hover_text(verb)
                            .clicked()
                        {
                            selected = Some(Selection::Operation(operation(vec![change.clone()])));
                        }
                        let code = if change.code == '?' { 'U' } else { change.code };
                        ui.label(RichText::new(code.to_string()).monospace().color(
                            if matches!(code, 'D' | '!') {
                                theme.copper
                            } else {
                                theme.accent
                            },
                        ));
                        let name = change
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy();
                        let entry = ui
                            .with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add_enabled(enabled, Button::new(name).frame(false).truncate())
                            })
                            .inner
                            .on_hover_text(change.path.display().to_string());
                        if entry.clicked() {
                            selected =
                                Some(Selection::Diff(change.clone(), group == Group::Staged));
                        }
                        if enabled && change.code != 'D' {
                            entry.context_menu(|ui| {
                                if ui.button("Open working file").clicked() {
                                    selected = Some(Selection::Open(change.path.clone()));
                                    ui.close();
                                }
                            });
                        }
                    },
                );
            });
        }
    });
    selected
}
