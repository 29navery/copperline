use crate::{Editor, paint_line_numbers, workbench::Page};
use eframe::egui::*;

pub struct Split {
    pub other: Option<u64>,
    pub right_focused: bool,
    ratio: f32,
}

impl Editor {
    pub fn toggle_split(&mut self, ctx: &Context) {
        if let Some(split) = self.split.take() {
            if self.active.is_none()
                && let Some(id) = split.other
            {
                self.activate(id);
            }
        } else {
            let other = self
                .docs
                .iter()
                .rev()
                .find(|doc| Some(doc.id) != self.active)
                .map(|doc| doc.id);
            self.split = Some(Split {
                other,
                right_focused: false,
                ratio: 0.5,
            });
        }
        self.show_page(Page::Editor, ctx);
    }

    pub fn focus_split(&mut self, right: bool, ctx: &Context) {
        let Some(split) = &self.split else {
            return;
        };
        if split.right_focused != right {
            if let Some(id) = split.other {
                self.activate(id);
            } else {
                self.depart_editor_location();
                let split = self.split.as_mut().unwrap();
                split.other = self.active.take();
                split.right_focused = right;
                self.set_selection = None;
            }
        }
        self.show_page(Page::Editor, ctx);
    }

    pub fn split_editor(&mut self, ui: &mut Ui) {
        let Some(split) = self.split.as_mut() else {
            return;
        };
        let size = ui.available_size().max(vec2(1.0, 1.0));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let vertical = rect.width() < 430.0 && rect.height() >= 172.0;
        let extent = if vertical {
            rect.height()
        } else {
            rect.width()
        };
        let start = if vertical { rect.top() } else { rect.left() };
        let min = 0.26_f32.max((96.0 / extent).min(0.5));
        let position = start + extent * split.ratio.clamp(min, 1.0 - min);
        let (first, divider, second) = pane_rects(rect, position, vertical);
        let response = ui
            .interact(divider, Id::new("editor-split-divider"), Sense::drag())
            .on_hover_cursor(if vertical {
                CursorIcon::ResizeVertical
            } else {
                CursorIcon::ResizeHorizontal
            });
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let position = if vertical { pointer.y } else { pointer.x };
            split.ratio = ((position - start) / extent).clamp(min, 1.0 - min);
            ui.ctx().request_repaint();
        }
        ui.painter().rect_filled(
            divider,
            0.0,
            if response.hovered() || response.dragged() {
                self.theme.accent
            } else {
                self.theme.line
            },
        );
        let right_focused = split.right_focused;
        let other = split.other;
        let mut focus = None;
        for (right, rect) in [(false, first), (true, second)] {
            let current = right_focused == right;
            let id = if current { self.active } else { other };
            let mut pane = ui.new_child(
                UiBuilder::new()
                    .id_salt(("split-pane", right))
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            pane.set_clip_rect(rect.intersect(ui.clip_rect()));
            let title = id
                .and_then(|id| self.docs.iter().find(|doc| doc.id == id))
                .map_or_else(|| "Empty editor".into(), |doc| doc.name());
            let title = format!("{}  ·  {title}", if right { "2" } else { "1" });
            Frame::new()
                .fill(if current {
                    self.theme.tint
                } else {
                    self.theme.panel
                })
                .inner_margin(Margin::symmetric(7, 2))
                .show(&mut pane, |ui| {
                    ui.set_min_width((rect.width() - 14.0).max(0.0));
                    if ui
                        .add(
                            Button::new(RichText::new(title).color(if current {
                                self.theme.accent
                            } else {
                                self.theme.ink
                            }))
                            .frame(false)
                            .truncate(),
                        )
                        .clicked()
                    {
                        focus = Some((right, None));
                    }
                });
            if current && id.is_some() {
                self.find_bar(&mut pane);
                self.edit(&mut pane);
            } else if let Some(id) = id {
                if let Some(cursor) = self.inactive_editor(&mut pane, id) {
                    focus = Some((right, Some(cursor)));
                }
            } else if pane.button("Open a file…").clicked() {
                focus = Some((right, None));
                self.show_switcher("", pane.ctx());
            }
        }
        if let Some((right, cursor)) = focus {
            self.focus_split(right, ui.ctx());
            if let Some(cursor) = cursor {
                self.set_selection = Some((cursor, cursor));
            }
        }
    }

    fn inactive_editor(&mut self, ui: &mut Ui, id: u64) -> Option<usize> {
        let doc = self.docs.iter().find(|doc| doc.id == id)?;
        let width = ui.available_width();
        let height = ui.available_height();
        let editor = self.editor_settings(doc);
        let wrap = editor.word_wrap;
        let line_numbers = editor.line_numbers;
        let lines = doc.text.bytes().filter(|&byte| byte == b'\n').count() + 1;
        let gutter = if line_numbers {
            28.0 + lines.ilog10() as f32 * 8.0
        } else {
            4.0
        };
        ScrollArea::new([!wrap, true])
            .id_salt(("editor-scroll", id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut job = self.highlighter.job(
                    doc.id,
                    doc.revision,
                    doc.language,
                    doc.language_id(),
                    &doc.text,
                    editor,
                );
                if wrap {
                    job.wrap.max_width = (width - gutter - 20.0).max(44.0);
                }
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                let (rect, response) = ui.allocate_exact_size(
                    vec2(
                        width.max(galley.size().x + gutter + 20.0),
                        height.max(galley.size().y + 18.0),
                    ),
                    Sense::click(),
                );
                let origin = rect.min + vec2(gutter + 12.0, 10.0);
                if editor.indent_guides {
                    ui.painter().add(crate::editor_chrome::indentation_guides(
                        &galley,
                        origin,
                        ui.clip_rect(),
                        editor.tab_width,
                        self.theme.line,
                    ));
                }
                if line_numbers {
                    paint_line_numbers(
                        ui,
                        &galley,
                        rect.left() + gutter - 4.0,
                        origin.y,
                        self.theme.muted,
                    );
                }
                let cursor = response
                    .clicked()
                    .then(|| {
                        response
                            .interact_pointer_pos()
                            .map(|pointer| galley.cursor_from_pos(pointer - origin).index)
                    })
                    .flatten();
                ui.painter().galley(origin, galley, self.theme.ink);
                cursor
            })
            .inner
    }
}

fn pane_rects(rect: Rect, position: f32, vertical: bool) -> (Rect, Rect, Rect) {
    let half_divider = 3.0;
    if vertical {
        let first_end = pos2(rect.right(), position - half_divider);
        let second_start = pos2(rect.left(), position + half_divider);
        (
            Rect::from_min_max(rect.min, first_end),
            Rect::from_min_max(
                pos2(rect.left(), first_end.y),
                pos2(rect.right(), second_start.y),
            ),
            Rect::from_min_max(second_start, rect.max),
        )
    } else {
        let first_end = pos2(position - half_divider, rect.bottom());
        let second_start = pos2(position + half_divider, rect.top());
        (
            Rect::from_min_max(rect.min, first_end),
            Rect::from_min_max(
                pos2(first_end.x, rect.top()),
                pos2(second_start.x, rect.bottom()),
            ),
            Rect::from_min_max(second_start, rect.max),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::Language;

    #[test]
    fn switching_and_closing_panes_preserves_both_buffers() {
        let ctx = Context::default();
        let mut editor = Editor::new(&ctx, Vec::new());
        editor.new_document(Language::Text, "first");
        let first = editor.active.unwrap();
        editor.new_document(Language::Text, "second");
        let second = editor.active.unwrap();
        editor.toggle_split(&ctx);
        editor.focus_split(true, &ctx);
        assert_eq!(editor.active, Some(first));
        assert_eq!(editor.split.as_ref().unwrap().other, Some(second));
        editor.replace_editor_text("changed".into(), 3, &ctx);
        editor.focus_split(false, &ctx);
        assert_eq!(editor.current().unwrap().text, "second");
        editor.toggle_split(&ctx);
        assert!(editor.split.is_none());
        editor.activate(first);
        assert_eq!(editor.current().unwrap().text, "changed");
    }

    #[test]
    fn divider_keeps_complementary_panes_inside_compact_view() {
        let rect = Rect::from_min_size(pos2(10.0, 5.0), vec2(390.0, 300.0));
        let (first, divider, second) = pane_rects(rect, 155.0, true);
        assert_eq!(first.bottom(), divider.top());
        assert_eq!(divider.bottom(), second.top());
        assert_eq!(first.union(divider).union(second), rect);
    }

    #[test]
    fn minimum_viewport_keeps_ribbon_and_both_panes_visible() {
        let ctx = Context::default();
        let mut editor = Editor::new(&ctx, Vec::new());
        editor.prefs.editor.word_wrap = true;
        editor.new_document(Language::Rust, "fn first() {}\n");
        editor.new_document(Language::Rust, "fn second() {}\n");
        editor.toggle_split(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(740.0, 480.0));
        let mut frame = eframe::Frame::_new_kittest();
        let output = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..RawInput::default()
            },
            |ctx| {
                eframe::App::update(&mut editor, ctx, &mut frame);
            },
        );
        fn collect(shape: &Shape, clip: Rect, visible: &mut Vec<String>) {
            match shape {
                Shape::Text(text)
                    if clip
                        .expand(1.0)
                        .contains_rect(text.galley.rect.translate(text.pos.to_vec2())) =>
                {
                    visible.push(text.galley.job.text.clone());
                }
                Shape::Vec(shapes) => {
                    for child in shapes {
                        collect(child, clip, visible);
                    }
                }
                _ => {}
            }
        }
        let mut visible = Vec::new();
        for clipped in &output.shapes {
            collect(
                &clipped.shape,
                screen.intersect(clipped.clip_rect),
                &mut visible,
            );
        }
        for expected in [
            if cfg!(windows) {
                crate::icons::Icon::Menu.glyph()
            } else {
                crate::icons::Icon::More.glyph()
            },
            "Search files",
            "1  ·  Untitled 2",
            "2  ·  Untitled 1",
        ] {
            assert!(
                visible.iter().any(|label| label == expected),
                "{expected} is clipped or missing: {visible:?}"
            );
        }
    }
}
