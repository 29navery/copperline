use eframe::egui::{Context, FontData, FontDefinitions, FontFamily, FontId};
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
        }
    }

    pub fn font(size: f32) -> FontId {
        FontId::new(size, FontFamily::Name("Codicons".into()))
    }
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Codicons".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/codicons/codicon.ttf"
        ))),
    );
    fonts
        .families
        .insert(FontFamily::Name("Codicons".into()), vec!["Codicons".into()]);
    ctx.set_fonts(fonts);
}
