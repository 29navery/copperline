use eframe::egui::{
    Align2, Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Label, RichText,
    Sense, Ui, WidgetInfo, WidgetType, collapsing_header::CollapsingState,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub enum Icon {
    Files,
    Search,
    SourceControl,
    Debug,
    Extensions,
    Settings,
    Back,
    Forward,
    Sidebar,
    Terminal,
    Split,
    Preview,
    Minimize,
    Maximize,
    Restore,
    Close,
    Menu,
    More,
    Prompt,
    Play,
    ChevronDown,
    ChevronRight,
    NewFile,
    Refresh,
    CollapseAll,
}

impl Icon {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Files => "\u{eaf0}",
            Self::Search => "\u{ea6d}",
            Self::SourceControl => "\u{ea68}",
            Self::Debug => "\u{eb91}",
            Self::Extensions => "\u{eae6}",
            Self::Settings => "\u{eaf8}",
            Self::Back => "\u{ea9b}",
            Self::Forward => "\u{ea9c}",
            Self::Sidebar => "\u{ebf3}",
            Self::Terminal => "\u{ebf2}",
            Self::Split => "\u{eb56}",
            Self::Preview => "\u{eb2f}",
            Self::Minimize => "\u{eaba}",
            Self::Maximize => "\u{eab9}",
            Self::Restore => "\u{eabb}",
            Self::Close => "\u{eab8}",
            Self::Menu => "\u{eb94}",
            Self::More => "\u{ea7c}",
            Self::Prompt => "\u{ea85}",
            Self::Play => "\u{eb2c}",
            Self::ChevronDown => "\u{eab4}",
            Self::ChevronRight => "\u{eab6}",
            Self::NewFile => "\u{ea7f}",
            Self::Refresh => "\u{eb37}",
            Self::CollapseAll => "\u{eac5}",
        }
    }

    pub fn font(size: f32) -> FontId {
        FontId::new(size, FontFamily::Name("Codicons".into()))
    }

    pub fn chevron(open: bool) -> Self {
        if open {
            Self::ChevronDown
        } else {
            Self::ChevronRight
        }
    }

    pub fn text(self, size: f32) -> RichText {
        RichText::new(self.glyph()).font(Self::font(size))
    }
}

pub fn disclosure_label(ui: &mut Ui, state: &mut CollapsingState, label: &str, muted: Color32) {
    let icon = state.show_toggle_button(ui, move |ui, openness, response| {
        ui.painter().text(
            response.rect.center(),
            Align2::CENTER_CENTER,
            Icon::chevron(openness >= 0.5).glyph(),
            Icon::font(14.0),
            muted,
        );
    });
    let verb = if state.is_open() {
        "Collapse"
    } else {
        "Expand"
    };
    icon.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{verb} {label}")));
    icon.on_hover_text(format!("{verb} {label}"));
    if ui
        .add(
            Label::new(RichText::new(label).strong())
                .sense(Sense::click())
                .truncate(),
        )
        .clicked()
    {
        state.toggle(ui);
    }
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    #[cfg(windows)]
    install_windows_fonts(&mut fonts);
    fonts.font_data.insert(
        "Codicons".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/codicons/codicon.ttf"
        ))),
    );
    fonts
        .families
        .insert(FontFamily::Name("Codicons".into()), vec!["Codicons".into()]);
    fonts.font_data.insert(
        "Seti".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/seti/seti.ttf"
        ))),
    );
    fonts
        .families
        .insert(FontFamily::Name("Seti".into()), vec!["Seti".into()]);
    ctx.set_fonts(fonts);
}

#[cfg(windows)]
fn install_windows_fonts(fonts: &mut FontDefinitions) {
    let Some(windows) = std::env::var_os("WINDIR") else {
        return;
    };
    let directory = std::path::PathBuf::from(windows).join("Fonts");
    // Insert in reverse fallback order. These fonts are loaded from Windows at runtime.
    for (family, name, filename) in [
        (FontFamily::Monospace, "Courier New", "cour.ttf"),
        (FontFamily::Monospace, "Consolas", "consola.ttf"),
        (FontFamily::Proportional, "Segoe UI", "segoeui.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(directory.join(filename)) {
            fonts
                .font_data
                .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, name.into());
        }
    }
}

mod seti;
pub use seti::file_icon;
