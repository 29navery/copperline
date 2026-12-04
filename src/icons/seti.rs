use eframe::egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, RichText};
use serde::Deserialize;
use std::{collections::HashMap, path::Path, sync::OnceLock};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Theme {
    icon_definitions: HashMap<String, Definition>,
    #[serde(flatten)]
    dark: Associations,
    light: Associations,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Definition {
    font_character: String,
    font_color: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Associations {
    file: String,
    file_names: HashMap<String, String>,
    file_extensions: HashMap<String, String>,
    language_ids: HashMap<String, String>,
}

impl Associations {
    fn definition(&self, filename: &str, language_id: Option<&str>) -> &str {
        let filename = filename.to_ascii_lowercase();
        self.file_names
            .get(&filename)
            .or_else(|| {
                filename
                    .match_indices('.')
                    .find_map(|(dot, _)| self.file_extensions.get(&filename[dot + 1..]))
            })
            .or_else(|| language_id.and_then(|id| self.language_ids.get(id)))
            .unwrap_or(&self.file)
    }
}

pub struct FileIcon {
    glyph: char,
    color: Color32,
}

impl FileIcon {
    fn font() -> FontId {
        FontId::new(18.0, FontFamily::Name("Seti".into()))
    }

    pub fn paint(&self, painter: &Painter, center: Pos2) {
        painter.text(
            center,
            Align2::CENTER_CENTER,
            self.glyph,
            Self::font(),
            self.color,
        );
    }

    pub fn text(&self) -> RichText {
        RichText::new(self.glyph)
            .font(Self::font())
            .color(self.color)
    }
}

pub fn file_icon(filename: &str, language_id: Option<&str>, dark: bool) -> FileIcon {
    let theme = theme();
    let associations = if dark { &theme.dark } else { &theme.light };
    let extension = filename
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    let language = match extension.as_deref() {
        Some("jsx") => "javascriptreact",
        Some("tsx") => "typescriptreact",
        Some("scss") => "scss",
        Some("sass") => "sass",
        Some("less") => "less",
        Some("luau") => "lua",
        _ => language_id.unwrap_or_else(|| {
            crate::language::Language::detect(Some(Path::new(filename)), "").lsp_id()
        }),
    };
    let definition = &theme.icon_definitions[associations.definition(filename, Some(language))];
    let glyph = u32::from_str_radix(definition.font_character.trim_start_matches('\\'), 16)
        .ok()
        .and_then(char::from_u32)
        .expect("Seti Unicode glyph");
    let color = definition
        .font_color
        .as_deref()
        .and_then(crate::highlight::parse_color)
        .unwrap_or(if dark {
            Color32::LIGHT_GRAY
        } else {
            Color32::DARK_GRAY
        });
    FileIcon { glyph, color }
}

fn theme() -> &'static Theme {
    static SETI: OnceLock<Theme> = OnceLock::new();
    SETI.get_or_init(|| {
        serde_json::from_str(include_str!("../../assets/seti/vs-seti-icon-theme.json"))
            .expect("bundled Seti icon theme")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_seti_names_extensions_and_theme_colors() {
        let theme = theme();
        assert_ne!(
            file_icon("tsconfig.json", Some("json"), true).glyph,
            file_icon("data.json", Some("json"), true).glyph
        );
        assert_eq!(
            theme.dark.definition("INDEX.HTML", None),
            theme.dark.definition("index.html", None)
        );
        assert_eq!(
            file_icon("untitled", Some("rust"), true).glyph,
            file_icon("foo.rs", None, true).glyph
        );
        assert_ne!(
            file_icon("index.html", None, true).color,
            file_icon("index.html", None, false).color
        );
    }
}
