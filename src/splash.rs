use crate::{Action, Editor, icons::Icon};
use eframe::egui::*;

impl Editor {
    pub(super) fn welcome(&mut self, ui: &mut Ui) {
        let canvas = ui.available_rect_before_wrap();
        let texture = self.artwork.splash.size_vec2();
        let aspect = texture.x / texture.y;
        let size = (canvas.height() * 0.32)
            .min(canvas.width() * 0.80 / aspect)
            .min(305.0);
        let row_height = (canvas.height() * 0.036).clamp(24.0, 32.0);
        let gap = (canvas.height() * 0.035).clamp(12.0, 34.0);
        let top = canvas.center().y - (size + gap + 3.0 * row_height) / 2.0;
        let logo = Rect::from_center_size(
            pos2(canvas.center().x, top + size / 2.0),
            vec2(size * aspect, size),
        );
        ui.painter().image(
            self.artwork.splash.id(),
            logo,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::from_black_alpha(64), // 25% opacity
        );

        let width = (canvas.width() - 24.0).clamp(0.0, 306.0);
        for (index, (icon, title, action)) in [
            (Icon::Menu, "Show All Commands", Action::CommandPalette),
            (Icon::Prompt, "Toggle Terminal", Action::ToggleOutput),
            (Icon::Play, "Run and Debug", Action::OpenRunAndDebug),
        ]
        .into_iter()
        .enumerate()
        {
            let row = Rect::from_min_size(
                pos2(
                    canvas.center().x - width / 2.0,
                    logo.bottom() + gap + index as f32 * row_height,
                ),
                vec2(width, row_height),
            );
            let response = ui.interact(row, ui.id().with(("splash-action", index)), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
            let painter = ui.painter_at(row);
            if response.hovered() || response.has_focus() {
                painter.rect_filled(row, 4.0, self.theme.panel);
            }
            painter.text(
                row.left_center() + vec2(6.0, 0.0),
                Align2::LEFT_CENTER,
                icon.glyph(),
                Icon::font(15.0),
                self.theme.muted,
            );
            let title_end = painter
                .text(
                    row.left_center() + vec2(29.0, 0.0),
                    Align2::LEFT_CENTER,
                    title,
                    FontId::proportional(13.0),
                    self.theme.ink,
                )
                .right();
            let font = FontId::proportional(11.0);
            let keys: Vec<_> = self
                .shortcut_text(action)
                .split('+')
                .map(|key| painter.layout_no_wrap(key.into(), font.clone(), self.theme.ink))
                .collect();
            let key_width = keys.iter().map(|key| key.size().x + 10.0).sum::<f32>()
                + 10.0 * keys.len().saturating_sub(1) as f32;
            let mut x = row.right() - 5.0 - key_width;
            if x > title_end + 10.0 {
                for (index, key) in keys.into_iter().enumerate() {
                    if index > 0 {
                        painter.text(
                            pos2(x + 5.0, row.center().y),
                            Align2::CENTER_CENTER,
                            "+",
                            font.clone(),
                            self.theme.muted,
                        );
                        x += 10.0;
                    }
                    let badge = Rect::from_min_size(
                        pos2(x, row.center().y - 8.5),
                        vec2(key.size().x + 10.0, 17.0),
                    );
                    painter.rect(
                        badge,
                        3.0,
                        self.theme.panel,
                        Stroke::new(1.0_f32, self.theme.line),
                        StrokeKind::Inside,
                    );
                    painter.galley(badge.center() - key.size() / 2.0, key, self.theme.ink);
                    x = badge.right();
                }
            }
            if response.clicked() {
                self.dispatch(action, ui.ctx());
            }
        }
    }
}
