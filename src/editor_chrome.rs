use crate::Theme;
use eframe::egui::{containers::scroll_area::ScrollAreaOutput, *};

pub fn indentation_guides(
    galley: &Galley,
    origin: Pos2,
    clip: Rect,
    tab_width: u8,
    color: Color32,
) -> Shape {
    let mut guides = Vec::new();
    let first = galley
        .rows
        .partition_point(|row| origin.y + row.rect().bottom() < clip.top());
    let tab_width = usize::from(tab_width.max(1));
    let mut logical_start = first == 0 || galley.rows[first - 1].ends_with_newline;
    for row in &galley.rows[first..] {
        let rect = row.rect().translate(origin.to_vec2());
        if rect.top() > clip.bottom() {
            break;
        }
        if logical_start {
            let mut column = 0;
            let mut start = 0.0;
            for glyph in &row.glyphs {
                if column % tab_width == 0 {
                    start = rect.left() + glyph.pos.x;
                }
                match glyph.chr {
                    ' ' => column += 1,
                    '\t' => column += tab_width - column % tab_width,
                    _ => break,
                }
                if column % tab_width == 0 && start >= clip.left() && start <= clip.right() {
                    guides.push(Shape::line_segment(
                        [pos2(start, rect.top()), pos2(start, rect.bottom())],
                        Stroke::new(1.0_f32, color),
                    ));
                }
            }
        }
        logical_start = row.ends_with_newline;
    }
    Shape::Vec(guides)
}

pub fn minimap<T>(
    ui: &mut Ui,
    rect: Rect,
    galley: &Galley,
    scroll: &ScrollAreaOutput<T>,
    theme: Theme,
) {
    let response = ui.interact(
        rect,
        scroll.id.with("code-overview"),
        Sense::click_and_drag(),
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, "Code overview"));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme.panel);
    painter.vline(
        rect.left(),
        rect.y_range(),
        Stroke::new(1.0_f32, theme.line),
    );
    let map = rect.shrink2(vec2(7.0, 5.0));
    let map_height = (galley.rows.len() as f32 * 2.5).min(map.height());
    let content_height = galley.size().y.max(1.0);
    let scale = map_height / content_height;
    let total_height = scroll.content_size.y.max(scroll.inner_rect.height());
    let viewport = Rect::from_min_max(
        pos2(
            map.left(),
            map.top() + map_height * scroll.state.offset.y / total_height,
        ),
        pos2(
            map.right(),
            map.top()
                + map_height
                    * ((scroll.state.offset.y + scroll.inner_rect.height()) / total_height)
                        .min(1.0),
        ),
    );
    painter.rect_filled(viewport, 3.0, theme.tint);

    // Sample tall buffers at the resolution of the overview.
    let step = galley
        .rows
        .len()
        .div_ceil(map_height.max(1.0) as usize)
        .max(1);
    for row in galley.rows.iter().step_by(step) {
        let Some(first) = row.glyphs.iter().find(|glyph| !glyph.chr.is_whitespace()) else {
            continue;
        };
        let last = row
            .glyphs
            .iter()
            .rfind(|glyph| !glyph.chr.is_whitespace())
            .unwrap_or(first);
        let left = map.left() + (first.pos.x * 0.14).min(map.width());
        let right = map.left() + (last.max_x() * 0.14).min(map.width());
        if right > left {
            let y = map.top() + row.rect().center().y * scale;
            let ink = row
                .visuals
                .mesh
                .vertices
                .get(first.first_vertex as usize)
                .map_or(theme.muted, |vertex| vertex.color);
            painter.hline(
                left..=right,
                y,
                Stroke::new(1.0_f32, ink.gamma_multiply(0.68)),
            );
        }
    }
    if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let ratio = ((pointer.y - map.top()) / map_height.max(1.0)).clamp(0.0, 1.0);
        let mut state = scroll.state;
        state.offset.y = (ratio * total_height - scroll.inner_rect.height() / 2.0)
            .clamp(0.0, total_height - scroll.inner_rect.height());
        state.store(ui.ctx(), scroll.id);
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::Language;

    #[test]
    fn editor_layout_keeps_extra_spacing_on_blank_lines() {
        let ctx = Context::default();
        let mut highlighter = crate::highlight::Highlighter::new();
        let editor = crate::settings::EditorSettings::default();
        let _ = ctx.run(Default::default(), |ctx| {
            let job = highlighter.job(
                1,
                0,
                Language::Rust,
                "rust",
                "fn main() {\n\n    call();\n}",
                editor,
            );
            let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
            assert_eq!(galley.rows.len(), 4);
            for pair in galley.rows.windows(2) {
                assert!((pair[1].pos.y - pair[0].pos.y - editor.row_height()).abs() <= 1.0);
            }
        });
    }
}
