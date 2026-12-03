use crate::settings;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

pub const MAX_PACKAGE_BYTES: u64 = 96 * 1024 * 1024;
const MAX_ASSET_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Copperline,
    Vsix,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub format: Format,
    #[serde(default = "enabled")]
    pub enabled: bool,
    pub snippets: Vec<Snippet>,
    pub languages: Vec<Language>,
    pub themes: Vec<Theme>,
    pub grammars: Vec<Grammar>,
    pub commands: Vec<Command>,
    pub keybindings: Vec<Keybinding>,
    pub unsupported: Vec<String>,
}

fn enabled() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snippet {
    pub prefix: String,
    pub body: String,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Language {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub filenames: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub name: String,
    #[serde(default = "enabled")]
    pub dark: bool,
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    #[serde(default)]
    pub token_colors: Vec<TokenColor>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TokenColor {
    pub scope: String,
    pub foreground: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Grammar {
    pub language: String,
    pub patterns: Vec<Pattern>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Pattern {
    pub scope: String,
    pub pattern: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    pub id: String,
    pub title: String,
    pub script: String,
    #[serde(default)]
    pub editor_menu: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Keybinding {
    pub key: String,
    pub command: String,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Registry {
    pub installed: Vec<Extension>,
}

impl Registry {
    pub fn load() -> io::Result<Self> {
        settings::read_or_default(&Self::path())
    }

    fn path() -> PathBuf {
        settings::directory().join("extensions.json")
    }

    pub fn enabled(&self) -> impl Iterator<Item = &Extension> {
        self.installed.iter().filter(|extension| extension.enabled)
    }

    pub fn theme(&self, id: &str) -> Option<&Theme> {
        let (extension, theme) = id.split_once("::")?;
        self.enabled()
            .find(|item| item.id == extension)?
            .themes
            .iter()
            .find(|item| item.name == theme)
    }

    pub fn language_for_path(&self, path: &Path) -> Option<&Language> {
        let file = path.file_name()?.to_str()?.to_ascii_lowercase();
        self.enabled()
            .flat_map(|extension| &extension.languages)
            .find(|language| {
                language
                    .filenames
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&file))
                    || language
                        .extensions
                        .iter()
                        .any(|extension| file.ends_with(&extension.to_ascii_lowercase()))
            })
    }

    pub fn language(&self, id: &str) -> Option<&Language> {
        self.enabled()
            .flat_map(|extension| &extension.languages)
            .find(|language| language.id == id)
    }

    pub fn save(&self) -> io::Result<()> {
        settings::write(&Self::path(), self)
    }
}

pub fn load_package(path: &Path) -> io::Result<Extension> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > MAX_PACKAGE_BYTES {
        return Err(io::Error::other(
            "Extension packages must be 96 MiB or smaller.",
        ));
    }
    let mut extension = if path
        .extension()
        .is_some_and(|value| value.eq_ignore_ascii_case("vsix"))
    {
        return load_vsix(file);
    } else if path
        .extension()
        .is_some_and(|value| value.eq_ignore_ascii_case("json"))
    {
        let source = read_text(file, MAX_ASSET_BYTES)?;
        let value: Value = json5::from_str(&source).map_err(io::Error::other)?;
        if value["apiVersion"].as_u64() != Some(1) {
            return Err(io::Error::other(
                "Copperline extensions must declare apiVersion 1.",
            ));
        }
        let mut extension: Extension = serde_json::from_value(value).map_err(io::Error::other)?;
        extension.format = Format::Copperline;
        extension.unsupported.clear();
        extension
    } else {
        return Err(io::Error::other(
            "Choose a .vsix or .copperline.json extension package.",
        ));
    };
    validate(&mut extension)?;
    Ok(extension)
}

pub fn load_vsix<R: Read + io::Seek>(input: R) -> io::Result<Extension> {
    let mut archive = zip::ZipArchive::new(input).map_err(io::Error::other)?;
    let mut extension = read_vsix(&mut archive)?;
    validate(&mut extension)?;
    Ok(extension)
}

fn validate(extension: &mut Extension) -> io::Result<()> {
    extension.id.make_ascii_lowercase();
    if !identifier(&extension.id) || extension.version.trim().is_empty() {
        return Err(io::Error::other(
            "The package needs an identifier and version.",
        ));
    }
    if extension.name.trim().is_empty() {
        extension.name.clone_from(&extension.id);
    }
    extension.enabled = true;
    extension.snippets.retain(|snippet| {
        !snippet.prefix.trim().is_empty()
            && snippet.prefix.len() <= 120
            && snippet.body.len() <= 32_768
    });
    extension.snippets.truncate(3000);
    extension
        .languages
        .retain(|language| identifier(&language.id));
    extension.languages.truncate(200);
    for language in &mut extension.languages {
        language.extensions.retain(|extension| {
            extension.starts_with('.')
                && extension.len() > 1
                && extension.len() <= 64
                && !extension.contains(['/', '\\'])
        });
        language
            .filenames
            .retain(|name| !name.is_empty() && !name.contains(['/', '\\']));
    }
    extension
        .themes
        .retain(|theme| !theme.name.trim().is_empty() && !theme.name.contains("::"));
    extension.themes.truncate(70);
    for theme in &mut extension.themes {
        theme.token_colors.truncate(1200);
    }
    extension
        .grammars
        .retain(|grammar| identifier(&grammar.language));
    extension.grammars.truncate(80);
    for grammar in &mut extension.grammars {
        grammar.patterns.retain(|pattern| {
            !pattern.scope.is_empty()
                && pattern.scope.len() <= 240
                && pattern.pattern.len() <= 1500
                && regex::RegexBuilder::new(&pattern.pattern)
                    .size_limit(128 * 1024)
                    .build()
                    .is_ok()
        });
        grammar.patterns.truncate(90);
    }
    extension
        .grammars
        .retain(|grammar| !grammar.patterns.is_empty());
    let mut commands = HashSet::new();
    extension.commands.retain(|command| {
        identifier(&command.id)
            && commands.insert(command.id.clone())
            && !command.title.trim().is_empty()
            && !command.script.is_empty()
            && command.script.len() <= 32_768
    });
    extension.commands.truncate(80);
    extension
        .keybindings
        .retain(|binding| identifier(&binding.command) && binding.key.len() <= 40);
    extension.keybindings.truncate(150);
    if extension.snippets.is_empty()
        && extension.languages.is_empty()
        && extension.themes.is_empty()
        && extension.grammars.is_empty()
        && extension.commands.is_empty()
        && extension.keybindings.is_empty()
    {
        let details = extension.unsupported.join(", ");
        return Err(io::Error::other(if details.is_empty() {
            "This package has no supported contributions.".into()
        } else {
            format!("This package has no supported contributions. Unavailable: {details}.")
        }));
    }
    Ok(())
}

fn read_vsix<R: Read + io::Seek>(archive: &mut zip::ZipArchive<R>) -> io::Result<Extension> {
    let manifest = read_asset(archive, "package.json")?;
    let publisher = manifest["publisher"]
        .as_str()
        .ok_or_else(|| io::Error::other("The VSIX manifest has no publisher."))?;
    let name = manifest["name"]
        .as_str()
        .ok_or_else(|| io::Error::other("The VSIX manifest has no package name."))?;
    let mut extension = Extension {
        id: format!("{publisher}.{name}"),
        name: manifest["displayName"].as_str().unwrap_or(name).into(),
        version: manifest["version"].as_str().unwrap_or("").into(),
        description: manifest["description"].as_str().unwrap_or("").into(),
        format: Format::Vsix,
        ..Extension::default()
    };
    if manifest.get("main").is_some() || manifest.get("browser").is_some() {
        extension
            .unsupported
            .push("VS Code JavaScript extension host".into());
    }
    let contributes = &manifest["contributes"];
    if let Some(sections) = contributes.as_object() {
        for key in sections.keys().filter(|key| {
            !matches!(
                key.as_str(),
                "snippets" | "themes" | "languages" | "grammars" | "keybindings"
            )
        }) {
            extension.unsupported.push(key.clone());
        }
    }
    for item in array(&contributes["languages"]).iter().take(200) {
        let Some(id) = item["id"].as_str() else {
            continue;
        };
        extension.languages.push(Language {
            id: id.into(),
            name: array(&item["aliases"])
                .first()
                .and_then(Value::as_str)
                .unwrap_or(id)
                .into(),
            extensions: strings(&item["extensions"]),
            filenames: strings(&item["filenames"]),
        });
    }
    for item in array(&contributes["snippets"]).iter().take(50) {
        let Some(path) = item["path"].as_str() else {
            continue;
        };
        let Ok(data) = read_asset(archive, path) else {
            note(&mut extension, "unreadable snippet files");
            continue;
        };
        let Some(snippets) = data.as_object() else {
            continue;
        };
        for snippet in snippets.values() {
            let body = snippet["body"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| strings(&snippet["body"]).join("\n"));
            if body.is_empty() {
                continue;
            }
            let languages: Vec<_> = item["language"]
                .as_str()
                .into_iter()
                .chain(
                    snippet["scope"]
                        .as_str()
                        .into_iter()
                        .flat_map(|scope| scope.split(',')),
                )
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect();
            for prefix in strings(&snippet["prefix"]) {
                if extension.snippets.len() >= 3000 {
                    break;
                }
                extension.snippets.push(Snippet {
                    prefix,
                    body: body.clone(),
                    languages: languages.clone(),
                    description: snippet["description"].as_str().unwrap_or("").into(),
                });
            }
        }
    }
    for item in array(&contributes["themes"]).iter().take(30) {
        let Some(path) = item["path"].as_str() else {
            continue;
        };
        let Ok(theme) = read_theme(archive, path, 0) else {
            note(&mut extension, "unreadable theme files");
            continue;
        };
        let Some(name) = item["label"].as_str().or_else(|| item["id"].as_str()) else {
            continue;
        };
        extension.themes.push(Theme {
            name: name.into(),
            dark: matches!(
                item["uiTheme"].as_str(),
                Some("vs-dark" | "hc-black") | None
            ),
            ..theme
        });
    }
    for item in array(&contributes["grammars"]).iter().take(30) {
        let (Some(language), Some(path)) = (item["language"].as_str(), item["path"].as_str())
        else {
            continue;
        };
        let Ok(source) = read_asset(archive, path) else {
            note(&mut extension, "unreadable or non-JSON grammars");
            continue;
        };
        let mut patterns = Vec::new();
        collect_patterns(&source, &source["repository"], 0, &mut 1800, &mut patterns);
        if patterns.is_empty() {
            note(&mut extension, "unsupported grammar rules");
        }
        extension.grammars.push(Grammar {
            language: language.into(),
            patterns,
        });
    }
    for item in array(&contributes["keybindings"]).iter().take(150) {
        let Some(command) = item["command"].as_str() else {
            continue;
        };
        let key = item[if cfg!(windows) {
            "win"
        } else if cfg!(target_os = "macos") {
            "mac"
        } else {
            "linux"
        }]
        .as_str()
        .or_else(|| item["key"].as_str());
        let when = item["when"].as_str().unwrap_or("");
        if let Some(key) = key
            && crate::extension_action(command).is_some()
            && crate::workbench::parse_key(key).is_some()
            && matches!(
                when,
                "" | "editorTextFocus" | "editorTextFocus && !editorReadonly"
            )
        {
            extension.keybindings.push(Keybinding {
                key: key.into(),
                command: command.into(),
            });
        } else {
            note(
                &mut extension,
                "unsupported keybinding commands or conditions",
            );
        }
    }
    Ok(extension)
}

fn read_theme<R: Read + io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    path: &str,
    depth: u8,
) -> io::Result<Theme> {
    if depth > 5 {
        return Err(io::Error::other("Theme inheritance is too deep."));
    }
    let source = read_asset(archive, path)?;
    let mut theme = match source["include"].as_str() {
        Some(include) => read_theme(archive, &relative_asset(path, include)?, depth + 1)?,
        None => Theme {
            name: String::new(),
            dark: true,
            colors: BTreeMap::new(),
            token_colors: Vec::new(),
        },
    };
    if let Some(colors) = source["colors"].as_object() {
        theme.colors.extend(
            colors
                .iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.into()))),
        );
    }
    let external;
    let tokens = if let Some(file) = source["tokenColors"].as_str() {
        external = read_asset(archive, &relative_asset(path, file)?).unwrap_or(Value::Null);
        &external
    } else {
        &source["tokenColors"]
    };
    for token in array(tokens).iter().take(1200) {
        let Some(color) = token["settings"]["foreground"].as_str() else {
            continue;
        };
        for scope in strings(&token["scope"]) {
            if theme.token_colors.len() < 2400 {
                theme.token_colors.push(TokenColor {
                    scope,
                    foreground: color.into(),
                });
            }
        }
    }
    Ok(theme)
}

fn collect_patterns(
    source: &Value,
    repository: &Value,
    depth: u8,
    remaining: &mut usize,
    result: &mut Vec<Pattern>,
) {
    if depth > 10 || result.len() >= 90 || *remaining == 0 {
        return;
    }
    *remaining -= 1;
    if let (Some(pattern), Some(scope)) = (source["match"].as_str(), source["name"].as_str()) {
        result.push(Pattern {
            scope: scope.into(),
            pattern: pattern.into(),
        });
    }
    if let Some(name) = source["include"]
        .as_str()
        .and_then(|include| include.strip_prefix('#'))
    {
        collect_patterns(&repository[name], repository, depth + 1, remaining, result);
    }
    for pattern in array(&source["patterns"]).iter().take(250) {
        collect_patterns(pattern, repository, depth + 1, remaining, result);
    }
}

fn read_asset<R: Read + io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    path: &str,
) -> io::Result<Value> {
    let path = format!("extension/{}", relative_asset("", path)?);
    let file = archive.by_name(&path).map_err(io::Error::other)?;
    if file.size() > MAX_ASSET_BYTES as u64 {
        return Err(io::Error::other("Extension asset exceeds 2 MiB."));
    }
    let source = read_text(file, MAX_ASSET_BYTES)?;
    json5::from_str(&source).map_err(io::Error::other)
}

fn read_text(reader: impl Read, limit: usize) -> io::Result<String> {
    let mut source = String::new();
    reader.take(limit as u64 + 1).read_to_string(&mut source)?;
    if source.len() > limit {
        return Err(io::Error::other(
            "Extension asset exceeds the allowed size.",
        ));
    }
    Ok(source.trim_start_matches('\u{feff}').to_owned())
}

fn relative_asset(parent: &str, child: &str) -> io::Result<String> {
    if child.starts_with('/') || child.contains(['\\', ':', '\0']) {
        return Err(io::Error::other("Invalid extension asset path."));
    }
    let mut parts: Vec<_> = parent
        .rsplit_once('/')
        .map(|(dir, _)| dir.split('/').collect())
        .unwrap_or_default();
    for part in child.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.pop().is_none() => {
                return Err(io::Error::other(
                    "Extension asset path escaped the package.",
                ));
            }
            ".." => {}
            _ => parts.push(part),
        }
    }
    Ok(parts.join("/"))
}

fn identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn strings(value: &Value) -> Vec<String> {
    match value.as_str() {
        Some(value) => vec![value.to_owned()],
        None => array(value)
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
    }
}

fn note(extension: &mut Extension, text: &str) {
    if !extension.unsupported.iter().any(|item| item == text) {
        extension.unsupported.push(text.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    #[test]
    fn installs_supported_vsix_contributions_without_loading_its_entry_point() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, contents) in [
            (
                "package.json",
                r#"{
                "publisher":"Example", "name":"demo", "displayName":"Demo", "version":"1.0.0", "main":"./out/extension.js",
                "contributes": {
                    "languages":[{"id":"demo","aliases":["Demo Language"],"extensions":[".demo"]}],
                    "snippets":[{"language":"demo","path":"./snippets/demo.json"}],
                    "themes":[{"label":"Demo Dark","path":"./themes/dark.json","uiTheme":"vs-dark"}],
                    "grammars":[{"language":"demo","path":"./syntaxes/demo.json"}],
                    "keybindings":[{"command":"actions.find","key":"ctrl+alt+f","when":"editorTextFocus"}],
                    "commands":[{"command":"demo.run","title":"Run demo"}]
                }
            }"#,
            ),
            (
                "snippets/demo.json",
                r#"{ // JSONC accepted
                "greeting":{"prefix":["hi", "hello"],"body":["hello ${1:name}", "$0"],},
            }"#,
            ),
            (
                "themes/dark.json",
                r##"{"include":"./base.json", "colors":{"editor.background":"#101010"}, "tokenColors":[{"scope":"keyword","settings":{"foreground":"#fedcba"}}]}"##,
            ),
            (
                "themes/base.json",
                r##"{"colors":{"editor.foreground":"#ffffff"}}"##,
            ),
            (
                "syntaxes/demo.json",
                r##"{"patterns":[{"include":"#keyword"}],"repository":{"keyword":{"name":"keyword.control.demo","match":"\\bhello\\b"}}}"##,
            ),
            ("out/extension.js", "throw new Error('must not execute');"),
        ] {
            zip.start_file(
                format!("extension/{name}"),
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
            zip.write_all(contents.as_bytes()).unwrap();
        }
        let package = load_vsix(zip.finish().unwrap()).unwrap();
        assert_eq!(package.id, "example.demo");
        assert_eq!(package.snippets.len(), 2);
        assert_eq!(package.themes[0].colors["editor.foreground"], "#ffffff");
        assert_eq!(package.themes[0].token_colors.len(), 1);
        assert_eq!(package.grammars[0].patterns.len(), 1);
        assert_eq!(package.keybindings.len(), 1);
        assert!(package.commands.is_empty());
        assert!(
            package
                .unsupported
                .iter()
                .any(|feature| feature.contains("JavaScript extension host"))
        );
        let registry = Registry {
            installed: vec![package],
        };
        assert_eq!(
            registry
                .language_for_path(Path::new("example.DEMO"))
                .unwrap()
                .id,
            "demo"
        );
    }

    #[test]
    fn starter_extension_validates_and_runs_a_native_command() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/editor-tools.copperline.json");
        let extension = load_package(&path).unwrap();
        let command = &extension.commands[0];
        let state = crate::extension_runtime::EditorState {
            text: "hello".into(),
            selection: (0, 5),
            has_editor: true,
            ..Default::default()
        };
        assert_eq!(
            crate::extension_runtime::run(&command.script, state)
                .unwrap()
                .state
                .text,
            "[hello]"
        );
    }
}
