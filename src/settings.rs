use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub theme: String,
    pub font_size: u8,
    pub line_numbers: bool,
    pub word_wrap: bool,
    pub automatic_suggestions: bool,
    pub automatic_indentation: bool,
    pub indent_with_spaces: bool,
    pub tab_width: u8,
    pub preview_in_browser: bool,
    pub keybindings: BTreeMap<String, String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            font_size: 14,
            line_numbers: true,
            word_wrap: false,
            automatic_suggestions: true,
            automatic_indentation: true,
            indent_with_spaces: true,
            tab_width: 4,
            preview_in_browser: false,
            keybindings: BTreeMap::new(),
        }
    }
}

impl Preferences {
    pub fn load() -> io::Result<Self> {
        let mut preferences: Self = read_or_default(&Self::path())?;
        preferences.font_size = preferences.font_size.clamp(10, 28);
        preferences.tab_width = preferences.tab_width.clamp(1, 8);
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
    ) -> io::Result<()> {
        let source = crate::workspace::read_text(path)?;
        let value: serde_json::Value =
            json5::from_str(source.trim_start_matches('\u{feff}')).map_err(io::Error::other)?;
        if !value.is_object() {
            return Err(io::Error::other("Settings JSON should contain an object."));
        }
        if let Some(font) = value["editor.fontSize"].as_u64() {
            self.font_size = font.clamp(10, 28) as u8;
        }
        if let Some(width) = value["editor.tabSize"].as_u64() {
            self.tab_width = width.clamp(1, 8) as u8;
        }
        if let Some(spaces) = value["editor.insertSpaces"].as_bool() {
            self.indent_with_spaces = spaces;
        }
        if let Some(wrap) = value["editor.wordWrap"].as_str() {
            self.word_wrap = wrap != "off";
        }
        if let Some(numbers) = value["editor.lineNumbers"].as_str() {
            self.line_numbers = numbers != "off";
        }
        if let Some(indent) = value["editor.autoIndent"].as_str() {
            self.automatic_indentation = indent != "none";
        }
        if let Some(suggest) = value["editor.quickSuggestions"].as_bool() {
            self.automatic_suggestions = suggest;
        } else if let Some(suggest) = value["editor.quickSuggestions"]["other"].as_str() {
            self.automatic_suggestions = suggest != "off";
        }
        if let Some(color) = value["workbench.colorTheme"].as_str() {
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
        Ok(())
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
