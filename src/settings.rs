use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

type Settings = Map<String, Value>;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub theme: String,
    #[serde(flatten)]
    pub editor: EditorSettings,
    pub preview_in_browser: bool,
    pub keybindings: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Map::is_empty")]
    vscode_settings: Settings,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EditorSettings {
    pub font_size: u8,
    pub line_height: f32,
    pub line_numbers: bool,
    pub word_wrap: bool,
    pub automatic_suggestions: bool,
    pub automatic_indentation: bool,
    pub indent_with_spaces: bool,
    pub tab_width: u8,
    pub indent_guides: bool,
    pub minimap: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            editor: EditorSettings::default(),
            preview_in_browser: false,
            keybindings: BTreeMap::new(),
            vscode_settings: Map::new(),
        }
    }
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_size: 13,
            line_height: 0.0,
            line_numbers: true,
            word_wrap: false,
            automatic_suggestions: true,
            automatic_indentation: true,
            indent_with_spaces: true,
            tab_width: 4,
            indent_guides: true,
            minimap: true,
        }
    }
}

impl Preferences {
    pub fn load() -> io::Result<Self> {
        Self::load_from(&Self::path())
    }

    fn load_from(path: &Path) -> io::Result<Self> {
        let (native, profile): (Settings, Settings) = read_optional_object(path)?
            .into_iter()
            .partition(|(key, _)| {
                matches!(
                    key.as_str(),
                    "theme"
                        | "fontSize"
                        | "lineHeight"
                        | "lineNumbers"
                        | "wordWrap"
                        | "automaticSuggestions"
                        | "automaticIndentation"
                        | "indentWithSpaces"
                        | "tabWidth"
                        | "indentGuides"
                        | "minimap"
                        | "previewInBrowser"
                        | "keybindings"
                        | "vscodeSettings"
                )
            });
        let mut preferences: Self =
            serde_json::from_value(Value::Object(native)).map_err(io::Error::other)?;
        preferences.editor.font_size = preferences.editor.font_size.clamp(10, 28);
        preferences.editor.tab_width = preferences.editor.tab_width.clamp(1, 8);
        preferences.apply_import(profile, []);
        Ok(preferences)
    }

    pub fn path() -> PathBuf {
        directory().join("settings.json")
    }

    pub fn save(&self) -> io::Result<()> {
        write(&Self::path(), self)
    }

    pub fn import_vscode(
        &mut self,
        path: &Path,
        available_themes: impl IntoIterator<Item = (String, String)>,
    ) -> io::Result<usize> {
        let mut settings = read_object(path)?;
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("code-workspace"))
        {
            settings = match settings.remove("settings") {
                Some(Value::Object(settings)) => settings,
                None => Map::new(),
                _ => {
                    return Err(io::Error::other(
                        "The workspace settings field must contain an object.",
                    ));
                }
            };
        }
        let count = settings.len();
        self.apply_import(settings, available_themes);
        Ok(count)
    }

    pub fn for_language(&self, workspace: &Settings, language: &str) -> EditorSettings {
        let mut editor = self.editor;
        editor.apply(workspace);
        // A language override wins over general settings. Single-language blocks also
        // take precedence over compound selectors that include the same language.
        for single_language in [false, true] {
            editor.apply_language(&self.vscode_settings, language, single_language);
            editor.apply_language(workspace, language, single_language);
        }
        editor
    }

    fn apply_import(
        &mut self,
        settings: Settings,
        available_themes: impl IntoIterator<Item = (String, String)>,
    ) {
        self.editor.apply(&settings);
        if let Some(color) = settings.get("workbench.colorTheme").and_then(Value::as_str) {
            if let Some((id, _)) = available_themes
                .into_iter()
                .find(|(_, label)| label.eq_ignore_ascii_case(color))
            {
                self.theme = id;
            } else if color.to_ascii_lowercase().starts_with("dark") {
                self.theme = "dark".into();
            } else if color.to_ascii_lowercase().starts_with("light") {
                self.theme = "light".into();
            }
        }
        self.vscode_settings.extend(settings);
    }
}

impl EditorSettings {
    pub fn row_height(self) -> f32 {
        let font = f32::from(self.font_size);
        let height = if self.line_height <= 0.0 {
            font + 6.0
        } else {
            self.line_height
        };
        height.round().clamp(font + 2.0, 120.0)
    }

    fn apply(&mut self, settings: &Settings) {
        if let Some(font) = settings.get("editor.fontSize").and_then(Value::as_f64) {
            self.font_size = font.clamp(10.0, 28.0).round() as u8;
        }
        if let Some(width) = settings.get("editor.tabSize").and_then(Value::as_u64) {
            self.tab_width = width.clamp(1, 8) as u8;
        }
        if let Some(height) = settings.get("editor.lineHeight").and_then(Value::as_f64) {
            let height = if height < 8.0 {
                height * f64::from(self.font_size)
            } else {
                height
            };
            self.line_height = height.clamp(0.0, 120.0) as f32;
        }
        if let Some(enabled) = settings
            .get("editor.guides.indentation")
            .and_then(Value::as_bool)
        {
            self.indent_guides = enabled;
        }
        if let Some(enabled) = settings
            .get("editor.minimap.enabled")
            .and_then(Value::as_bool)
        {
            self.minimap = enabled;
        }
        if let Some(spaces) = settings.get("editor.insertSpaces").and_then(Value::as_bool) {
            self.indent_with_spaces = spaces;
        }
        if let Some(wrap @ ("off" | "on" | "wordWrapColumn" | "bounded")) =
            settings.get("editor.wordWrap").and_then(Value::as_str)
        {
            self.word_wrap = wrap != "off";
        }
        if let Some(numbers @ ("off" | "on" | "relative" | "interval")) =
            settings.get("editor.lineNumbers").and_then(Value::as_str)
        {
            self.line_numbers = numbers != "off";
        }
        if let Some(indent @ ("none" | "keep" | "brackets" | "advanced" | "full")) =
            settings.get("editor.autoIndent").and_then(Value::as_str)
        {
            self.automatic_indentation = indent != "none";
        }
        if let Some(suggestions) = settings.get("editor.quickSuggestions") {
            let setting = suggestions.get("other").unwrap_or(suggestions);
            match setting {
                Value::Bool(enabled) => self.automatic_suggestions = *enabled,
                Value::String(mode) if mode == "off" => self.automatic_suggestions = false,
                Value::String(mode) if matches!(mode.as_str(), "on" | "inline") => {
                    self.automatic_suggestions = true
                }
                _ => {}
            }
        }
    }

    fn apply_language(&mut self, settings: &Settings, language: &str, single_language: bool) {
        for (selector, value) in settings {
            if let Some(ids) = selector
                .strip_prefix('[')
                .and_then(|key| key.strip_suffix(']'))
                && (if single_language {
                    ids.trim() == language
                } else {
                    ids.contains("][") && ids.split("][").any(|id| id.trim() == language)
                })
                && let Some(overrides) = value.as_object()
            {
                self.apply(overrides);
            }
        }
    }
}

pub fn workspace_settings(root: &Path) -> io::Result<Settings> {
    read_optional_object(&root.join(".vscode").join("settings.json"))
}

fn read_optional_object(path: &Path) -> io::Result<Settings> {
    match read_object(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
        result => result,
    }
}

fn read_object(path: &Path) -> io::Result<Settings> {
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(32 * 1024 * 1024 + 1)
        .read_to_end(&mut data)?;
    if data.len() > 32 * 1024 * 1024 {
        return Err(io::Error::other("The settings file is too large."));
    }
    let source = std::str::from_utf8(&data).map_err(io::Error::other)?;
    let options = jsonc_parser::ParseOptions {
        allow_comments: true,
        allow_trailing_commas: true,
        allow_loose_object_property_names: false,
        allow_missing_commas: false,
        allow_single_quoted_strings: false,
        allow_hexadecimal_numbers: false,
        allow_unary_plus_numbers: false,
        allow_bare_decimal_point_numbers: false,
        allow_non_finite_numbers: false,
        allow_extended_string_escapes: false,
    };
    let value = jsonc_parser::parse_to_serde_value::<Value>(
        source.trim_start_matches('\u{feff}'),
        &options,
    )
    .map_err(|error| io::Error::other(format!("{}: {error}", path.display())))?;
    match value {
        Value::Object(settings) => Ok(settings),
        _ => Err(io::Error::other("Settings JSON must contain an object.")),
    }
}

pub fn directory() -> PathBuf {
    env::var_os("APPDATA")
        .or_else(|| env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(env::temp_dir)
        .join("Copperline")
}

pub fn read_or_default<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::File::open(path) {
        Ok(file) => {
            let mut data = Vec::new();
            file.take(32 * 1024 * 1024 + 1).read_to_end(&mut data)?;
            if data.len() > 32 * 1024 * 1024 {
                return Err(io::Error::other("The settings file is too large."));
            }
            serde_json::from_slice(&data).map_err(io::Error::other)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

pub fn write(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    if bytes.len() >= 32 * 1024 * 1024 {
        return Err(io::Error::other("The settings file is too large."));
    }
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("A configuration directory is required."))?;
    fs::create_dir_all(dir)?;
    let mut pending = tempfile::NamedTempFile::new_in(dir)?;
    pending.write_all(&bytes)?;
    pending.write_all(b"\n")?;
    pending.as_file().sync_all()?;
    pending.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn imports_and_round_trips_an_open_ended_jsonc_settings_file() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("settings.jsonc");
        fs::write(
            &input,
            concat!(
                "\u{feff}",
                r#"{
            // User settings plus a third-party extension setting.
            "editor.fontSize": 16.5,
            "editor.quickSuggestions": { "other": false, "strings": "inline", },
            "example.settings": { "items": [null, true, "https://example.test/a/*b*/", "\uD83D\uDE00",], },
            "[rust]": { "editor.tabSize": 2 },
        }"#
            ),
        )?;
        let mut preferences = Preferences::default();
        assert_eq!(preferences.import_vscode(&input, [])?, 4);
        assert_eq!(preferences.editor.font_size, 17);
        assert!(!preferences.editor.automatic_suggestions);
        assert_eq!(
            preferences.vscode_settings["example.settings"]["items"],
            json!([null, true, "https://example.test/a/*b*/", "😀"])
        );

        let saved = temp.path().join("copperline.json");
        write(&saved, &preferences)?;
        assert_eq!(Preferences::load_from(&saved)?, preferences);
        Ok(())
    }

    #[test]
    fn resolves_workspace_and_language_layers() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("demo.code-workspace");
        fs::write(
            &input,
            r#"{
            "folders": [{"path": "."}],
            "settings": {
                "editor.tabSize": 2,
                "[rust][cpp]": { "editor.tabSize": 3, "editor.lineNumbers": "off" },
                "[rust]": { "editor.tabSize": 6 },
            },
        }"#,
        )?;
        let mut preferences = Preferences::default();
        assert_eq!(preferences.import_vscode(&input, [])?, 3);
        let config = temp.path().join(".vscode");
        fs::create_dir(&config)?;
        fs::write(
            config.join("settings.json"),
            r#"{
            "editor.tabSize": 4,
            "[rust][cpp]": { "editor.tabSize": 5 },
            "[cpp]": { "editor.insertSpaces": false },
        }"#,
        )?;
        let workspace = workspace_settings(temp.path())?;
        assert_eq!(preferences.for_language(&workspace, "rust").tab_width, 6);
        let cpp = preferences.for_language(&workspace, "cpp");
        assert_eq!(cpp.tab_width, 5);
        assert!(!cpp.line_numbers);
        assert!(!cpp.indent_with_spaces);
        assert_eq!(preferences.for_language(&workspace, "html").tab_width, 4);
        assert_eq!(preferences.editor.tab_width, 2);
        Ok(())
    }

    #[test]
    fn loads_legacy_settings_and_rejects_invalid_imports_without_changes() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("settings.json");
        fs::write(
            &input,
            r#"{"theme":"light", "tabWidth":2, "keybindings":{"example":"Ctrl+J"},}"#,
        )?;
        let mut preferences = Preferences::load_from(&input)?;
        assert_eq!(preferences.theme, "light");
        assert_eq!(preferences.editor.tab_width, 2);
        assert_eq!(preferences.keybindings["example"], "Ctrl+J");
        let before = preferences.clone();
        for invalid in [
            r#"{"editor.tabSize":7 "x":5}"#,
            "[]",
            "{'editor.tabSize':7}",
        ] {
            fs::write(&input, invalid)?;
            assert!(preferences.import_vscode(&input, []).is_err());
            assert_eq!(preferences, before);
        }
        Ok(())
    }
}
