use crate::{Confirm, Editor, display_path, workspace::Document};
use eframe::egui::*;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
};

#[derive(Clone, PartialEq, Eq)]
pub struct Place {
    id: u64,
    path: Option<PathBuf>,
    pub cursor: usize,
}

impl Place {
    pub fn of(doc: &Document) -> Self {
        Self {
            id: doc.id,
            path: doc.path.clone(),
            cursor: doc.cursor,
        }
    }
}

#[derive(Default)]
pub struct State {
    pinned: HashSet<u64>,
    closed: Vec<Place>,
    back: Vec<Place>,
    forward: Vec<Place>,
    traversing: bool,
    queued: VecDeque<u64>,
    reveal: Option<u64>,
}

impl State {
    pub fn departure(&mut self, from: Place) {
        if !self.traversing {
            push(&mut self.back, from);
            self.forward.clear();
        }
    }

    pub fn activated(&mut self, id: u64) {
        self.reveal = Some(id);
    }

    pub fn closed(&mut self, doc: &Document) {
        self.pinned.remove(&doc.id);
        if doc.path.is_some() {
            push(&mut self.closed, Place::of(doc));
        }
    }

    pub fn cancel_close(&mut self) {
        self.queued.clear();
    }

    pub fn can_go(&self, forward: bool) -> bool {
        !(if forward { &self.forward } else { &self.back }).is_empty()
    }

    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }
}

fn push(list: &mut Vec<Place>, location: Place) {
    if list.last() == Some(&location) {
        return;
    }
    if list.len() == 120 {
        list.remove(0);
    }
    list.push(location);
}

enum TabAction {
    Activate(u64),
    Close(u64),
    CloseOthers(u64),
    CloseRight(usize),
    Pin(u64),
    Reopen,
    CopyPath(PathBuf),
}

impl Editor {
    pub fn depart_editor_location(&mut self) {
        if let Some(doc) = self.current() {
            let mut location = Place::of(doc);
            if let Some((_, cursor)) = self.set_selection {
                location.cursor = cursor;
            }
            self.tab_state.departure(location);
        }
    }

    pub fn select_editor_location(&mut self, cursor: usize) {
        if self.current().is_some_and(|doc| doc.cursor != cursor) {
            self.depart_editor_location();
        }
        self.set_selection = Some((cursor, cursor));
        self.focus_editor = true;
        self.completion = None;
        self.snippet_session = None;
    }

    fn restore_place(&mut self, place: &Place) -> bool {
        if self.docs.iter().any(|doc| doc.id == place.id) {
            self.activate(place.id);
        } else if let Some(path) = &place.path {
            self.open(path.clone());
            if !self
                .current()
                .is_some_and(|doc| doc.path.as_ref() == Some(path))
            {
                return false;
            }
        } else {
            return false;
        }
        let Some(doc) = self.current() else {
            return false;
        };
        let cursor = place.cursor.min(doc.text.chars().count());
        self.set_selection = Some((cursor, cursor));
        true
    }

    pub fn navigate_editor(&mut self, forward: bool) {
        let from = self.current().map(Place::of);
        loop {
            let list = if forward {
                &mut self.tab_state.forward
            } else {
                &mut self.tab_state.back
            };
            let Some(place) = list.pop() else {
                break;
            };
            if from.as_ref() == Some(&place) {
                continue;
            }
            self.tab_state.traversing = true;
            let restored = self.restore_place(&place);
            self.tab_state.traversing = false;
            if restored {
                if let Some(from) = from {
                    push(
                        if forward {
                            &mut self.tab_state.back
                        } else {
                            &mut self.tab_state.forward
                        },
                        from,
                    );
                }
                break;
            }
        }
    }

    pub fn reopen_tab(&mut self) {
        while let Some(place) = self.tab_state.closed.pop() {
            if self.restore_place(&place) {
                break;
            }
        }
    }

    pub fn toggle_current_pin(&mut self) {
        if let Some(id) = self.active {
            self.toggle_pin(id);
        }
    }

    fn toggle_pin(&mut self, id: u64) {
        let Some(index) = self.docs.iter().position(|doc| doc.id == id) else {
            return;
        };
        if !self.tab_state.pinned.remove(&id) {
            self.tab_state.pinned.insert(id);
        }
        let tab = self.docs.remove(index);
        let boundary = self
            .docs
            .partition_point(|doc| self.tab_state.pinned.contains(&doc.id));
        self.docs.insert(boundary, tab);
        self.tab_state.reveal = Some(id);
    }

    pub fn move_active_tab(&mut self, right: bool) {
        let Some(index) = self.active_index() else {
            return;
        };
        let target = if right {
            (index + 1).min(self.docs.len() - 1)
        } else {
            index.saturating_sub(1)
        };
        self.move_tab(index, target);
    }

    fn move_tab(&mut self, from: usize, to: usize) {
        let pinned = self
            .docs
            .partition_point(|doc| self.tab_state.pinned.contains(&doc.id));
        let to = if from < pinned {
            to.min(pinned - 1)
        } else {
            to.max(pinned)
        };
        if from == to {
            return;
        }
        let doc = self.docs.remove(from);
        self.tab_state.reveal = Some(doc.id);
        self.docs.insert(to, doc);
    }

    pub fn queue_close_tabs(&mut self, keep: Option<u64>, first: usize) {
        self.tab_state.queued = self
            .docs
            .iter()
            .skip(first)
            .filter(|doc| Some(doc.id) != keep && !self.tab_state.pinned.contains(&doc.id))
            .map(|doc| doc.id)
            .collect();
        self.advance_close_tabs();
    }

    pub fn advance_close_tabs(&mut self) {
        while self.confirm.is_none() {
            let Some(id) = self.tab_state.queued.pop_front() else {
                break;
            };
            self.request_close(id);
        }
    }

    pub fn tabs(&mut self, ui: &mut Ui) {
        let mut action = None;
        let mut rects = Vec::new();
        let mut dragged = None;
        let mut names = HashMap::new();
        for doc in &self.docs {
            *names.entry(doc.name()).or_insert(0) += 1;
        }
        Frame::new()
            .fill(self.theme.panel)
            .stroke(Stroke::new(1.0_f32, self.theme.line))
            .show(ui, |ui| {
                ScrollArea::horizontal()
                    .id_salt("editor_tabs")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (index, doc) in self.docs.iter().enumerate() {
                                let active = self.active == Some(doc.id);
                                let pinned = self.tab_state.pinned.contains(&doc.id);
                                let name = doc.name();
                                let label = if names[&name] > 1 {
                                    let folder = doc
                                        .path
                                        .as_deref()
                                        .and_then(|path| path.parent()?.file_name())
                                        .unwrap_or_default()
                                        .to_string_lossy();
                                    format!("{name} · {folder}")
                                } else {
                                    name
                                };
                                let font = FontId::proportional(13.0);
                                let width = ui.fonts_mut(|fonts| {
                                    fonts
                                        .layout_no_wrap(label.clone(), font.clone(), self.theme.ink)
                                        .size()
                                        .x
                                });
                                let total_width =
                                    (width + if pinned { 78.0 } else { 58.0 }).clamp(108.0, 244.0);
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(total_width, 32.0), Sense::hover());
                                rects.push(rect);
                                let label_rect =
                                    Rect::from_min_max(rect.min, rect.max - vec2(27.0, 0.0));
                                let close_rect = Rect::from_min_max(
                                    pos2(label_rect.right(), rect.top()),
                                    rect.max,
                                )
                                .shrink2(vec2(3.0, 4.0));
                                let response = ui.interact(
                                    label_rect,
                                    Id::new(("editor-tab", doc.id)),
                                    Sense::click_and_drag(),
                                );
                                let close = ui.interact(
                                    close_rect,
                                    Id::new(("editor-tab-close", doc.id)),
                                    Sense::click(),
                                );
                                let painter = ui.painter();
                                if active || response.hovered() || close.hovered() {
                                    painter.rect_filled(
                                        rect,
                                        CornerRadius {
                                            nw: 5,
                                            ne: 5,
                                            ..Default::default()
                                        },
                                        if active {
                                            self.theme.paper
                                        } else {
                                            self.theme.tint
                                        },
                                    );
                                }
                                if active {
                                    painter.line_segment(
                                        [rect.left_top(), rect.right_top()],
                                        Stroke::new(2.0_f32, self.theme.copper),
                                    );
                                }
                                painter.line_segment(
                                    [rect.right_top(), rect.right_bottom()],
                                    Stroke::new(1.0_f32, self.theme.line),
                                );
                                let badge_x = if pinned { 32.0 } else { 15.0 };
                                crate::icons::file_icon(
                                    &doc.name(),
                                    Some(doc.language_id()),
                                    self.theme.dark,
                                )
                                .paint(
                                    &painter.with_clip_rect(label_rect),
                                    rect.left_center() + vec2(badge_x, 0.0),
                                );
                                let offset = badge_x + 13.0;
                                let text_pos = rect.left_center() + vec2(offset, 0.0);
                                painter
                                    .with_clip_rect(label_rect.shrink2(vec2(2.0, 0.0)))
                                    .text(
                                        text_pos,
                                        Align2::LEFT_CENTER,
                                        &label,
                                        font,
                                        if active {
                                            self.theme.ink
                                        } else {
                                            self.theme.muted
                                        },
                                    );
                                if pinned {
                                    let at = rect.left_center() + vec2(16.0, 0.0);
                                    let stroke = Stroke::new(1.3_f32, self.theme.accent);
                                    painter.line_segment(
                                        [at + vec2(-3.0, -3.0), at + vec2(3.0, -3.0)],
                                        stroke,
                                    );
                                    painter.line_segment(
                                        [at + vec2(-3.0, 1.0), at + vec2(3.0, 1.0)],
                                        stroke,
                                    );
                                    painter.line_segment(
                                        [at + vec2(0.0, -3.0), at + vec2(0.0, 5.0)],
                                        stroke,
                                    );
                                }
                                if doc.dirty() && !close.hovered() {
                                    painter.circle_filled(
                                        close_rect.center(),
                                        3.0,
                                        self.theme.copper,
                                    );
                                } else if !pinned || close.hovered() {
                                    if close.hovered() {
                                        painter.rect_filled(close_rect, 4.0, self.theme.tint);
                                    }
                                    let c = close_rect.center();
                                    let cross = Stroke::new(1.25_f32, self.theme.muted);
                                    painter.line_segment(
                                        [c - vec2(3.0, 3.0), c + vec2(3.0, 3.0)],
                                        cross,
                                    );
                                    painter.line_segment(
                                        [c + vec2(-3.0, 3.0), c + vec2(3.0, -3.0)],
                                        cross,
                                    );
                                }
                                response.widget_info(|| {
                                    WidgetInfo::selected(
                                        WidgetType::SelectableLabel,
                                        true,
                                        active,
                                        &label,
                                    )
                                });
                                close.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::Button,
                                        true,
                                        format!("Close {label}"),
                                    )
                                });
                                if self.tab_state.reveal == Some(doc.id) {
                                    response.scroll_to_me(None);
                                }
                                if response.clicked() {
                                    action = Some(TabAction::Activate(doc.id));
                                }
                                if response.middle_clicked() || close.clicked() {
                                    action = Some(TabAction::Close(doc.id));
                                }
                                if response.drag_stopped() {
                                    dragged = Some(index);
                                }
                                if let Some(path) = &doc.path {
                                    response
                                        .clone()
                                        .on_hover_text(display_path(path).display().to_string());
                                }
                                response.context_menu(|ui| {
                                    let mut item = |label: &str, value: TabAction, ui: &mut Ui| {
                                        if ui.button(label).clicked() {
                                            action = Some(value);
                                            ui.close();
                                        }
                                    };
                                    item(
                                        if pinned { "Unpin tab" } else { "Pin tab" },
                                        TabAction::Pin(doc.id),
                                        ui,
                                    );
                                    item("Close tab", TabAction::Close(doc.id), ui);
                                    item("Close other tabs", TabAction::CloseOthers(doc.id), ui);
                                    item(
                                        "Close tabs to the right",
                                        TabAction::CloseRight(index + 1),
                                        ui,
                                    );
                                    if self.tab_state.can_reopen() {
                                        item("Reopen closed tab", TabAction::Reopen, ui);
                                    }
                                    if let Some(path) = &doc.path {
                                        item(
                                            "Copy file path",
                                            TabAction::CopyPath(path.clone()),
                                            ui,
                                        );
                                    }
                                });
                            }
                        });
                    });
            });
        self.tab_state.reveal = None;
        if let Some(from) = dragged
            && let Some(pos) = ui.input(|input| input.pointer.latest_pos())
            && let Some(to) = rects.iter().position(|rect| rect.contains(pos))
        {
            self.move_tab(from, to);
        }
        match action {
            Some(TabAction::Activate(id)) => self.activate(id),
            Some(TabAction::Close(id)) => self.request_close(id),
            Some(TabAction::CloseOthers(id)) => self.queue_close_tabs(Some(id), 0),
            Some(TabAction::CloseRight(index)) => self.queue_close_tabs(None, index),
            Some(TabAction::Pin(id)) => self.toggle_pin(id),
            Some(TabAction::Reopen) => self.reopen_tab(),
            Some(TabAction::CopyPath(path)) => ui
                .ctx()
                .copy_text(display_path(&path).display().to_string()),
            None => {}
        }
    }

    pub fn continue_tab_close(&mut self, confirm: Confirm, accepted: bool) {
        if matches!(confirm, Confirm::Tab(_)) && accepted {
            self.advance_close_tabs();
        } else {
            self.tab_state.cancel_close();
        }
    }
}
