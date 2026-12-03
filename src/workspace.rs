use crate::language::Language;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;

pub struct Document {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub text: String,
    pub saved: String,
    pub language: Language,
    pub extension_language: Option<String>,
    pub language_manual: bool,
    pub cursor: usize,
    pub revision: u64,
    crlf: bool,
    bom: bool,
}

impl Document {
    pub fn line_ending(&self) -> &'static str {
        if self.crlf { "CRLF" } else { "LF" }
    }
    pub fn language_id(&self) -> &str {
        self.extension_language
            .as_deref()
            .unwrap_or_else(|| self.language.lsp_id())
    }
    pub fn new(id: u64, language: Language) -> Self {
        Self {
            id,
            path: None,
            text: String::new(),
            saved: String::new(),
            language,
            extension_language: None,
            language_manual: false,
            cursor: 0,
            revision: 0,
            crlf: false,
            bom: false,
        }
    }

    pub fn open(id: u64, path: PathBuf) -> io::Result<Self> {
        let raw = read_text(&path)?;
        let bom = raw.starts_with('\u{feff}');
        let crlf = raw.contains("\r\n");
        let text = raw
            .strip_prefix('\u{feff}')
            .unwrap_or(&raw)
            .replace("\r\n", "\n");
        Ok(Self {
            id,
            language: Language::detect(&path),
            extension_language: None,
            language_manual: false,
            path: Some(path),
            saved: text.clone(),
            text,
            crlf,
            bom,
            cursor: 0,
            revision: 0,
        })
    }

    pub fn name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|path| path.file_name())
            .map_or_else(
                || format!("Untitled {}", self.id),
                |name| name.to_string_lossy().into_owned(),
            )
    }

    pub fn dirty(&self) -> bool {
        self.text != self.saved
    }

    pub fn save(&mut self, path: PathBuf) -> io::Result<()> {
        let mut output = String::new();
        if self.bom {
            output.push('\u{feff}');
        }
        if self.crlf {
            output.push_str(&self.text.replace('\n', "\r\n"));
        } else {
            output.push_str(&self.text);
        }
        let path = if path.exists() {
            path.canonicalize()?
        } else {
            path
        };
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        if let Ok(metadata) = fs::metadata(&path) {
            if metadata.permissions().readonly() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "The file is read-only.",
                ));
            }
            temp.as_file().set_permissions(metadata.permissions())?;
        }
        temp.write_all(output.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(&path).map_err(|error| error.error)?;
        if self.path.as_ref() != Some(&path) && !self.language_manual {
            let detected = Language::detect(&path);
            if detected != Language::Text {
                self.language = detected;
            }
        }
        self.path = Some(path.canonicalize().unwrap_or(path));
        self.saved.clone_from(&self.text);
        Ok(())
    }
}

pub fn read_text(path: &Path) -> io::Result<String> {
    if fs::metadata(path)?.len() > MAX_TEXT_BYTES {
        return Err(io::Error::other(
            "Text files over 2 MiB are unavailable in the editor.",
        ));
    }
    let content = fs::read_to_string(path)?;
    if content.contains('\0') {
        return Err(io::Error::other(
            "This file appears to contain binary data.",
        ));
    }
    Ok(content)
}

#[derive(Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub directory: bool,
}

pub fn entries(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries: Vec<_> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let kind = entry.file_type().ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            (kind.is_file() || kind.is_dir()).then(|| Entry {
                path: entry.path(),
                name,
                directory: kind.is_dir(),
            })
        })
        .collect();
    entries.sort_by_cached_key(|entry| (!entry.directory, entry.name.to_lowercase()));
    Ok(entries)
}

pub struct Match {
    pub path: PathBuf,
    pub line: usize,
    pub text: String,
}

pub fn find(
    root: &Path,
    query: &str,
    buffers: &std::collections::HashMap<PathBuf, String>,
) -> Vec<Match> {
    let query = query.to_lowercase();
    let mut found = Vec::new();
    let mut stack = vec![root.to_owned()];
    let mut examined = 0;
    while let Some(dir) = stack.pop() {
        let Ok(files) = entries(&dir) else {
            continue;
        };
        for entry in files {
            if entry.directory {
                if !matches!(
                    entry.name.as_str(),
                    ".git" | "node_modules" | "target" | ".venv" | "dist" | "build"
                ) {
                    stack.push(entry.path);
                }
                continue;
            }
            if examined == 4000 || found.len() >= 200 {
                return found;
            }
            examined += 1;
            let disk;
            let text = if let Some(text) = buffers.get(&entry.path) {
                text
            } else {
                let Ok(text) = read_text(&entry.path) else {
                    continue;
                };
                disk = text;
                &disk
            };
            for (line, text) in text.lines().enumerate() {
                if text.to_lowercase().contains(&query) {
                    found.push(Match {
                        path: entry.path.clone(),
                        line,
                        text: text.trim().chars().take(180).collect(),
                    });
                    if found.len() == 200 {
                        return found;
                    }
                }
            }
        }
    }
    found
}

pub fn local_find(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let mut folded = String::new();
    let mut offsets = Vec::new();
    for (byte, c) in text.char_indices() {
        offsets.push((folded.len(), byte));
        folded.extend(c.to_lowercase());
    }
    offsets.push((folded.len(), text.len()));
    folded
        .match_indices(&query.to_lowercase())
        .filter_map(|(start, found)| {
            let index = |offset| {
                offsets
                    .binary_search_by_key(&offset, |&(index, _)| index)
                    .ok()
                    .map(|i| offsets[i].1)
            };
            Some(index(start)?..index(start + found.len())?)
        })
        .collect()
}

pub fn toggle_comment(
    text: &str,
    start: usize,
    end: usize,
    language: Language,
) -> Option<(String, (usize, usize))> {
    let (open, close) = match language {
        Language::Html | Language::Xml | Language::Markdown => ("<!-- ", " -->"),
        Language::Css => ("/* ", " */"),
        Language::Lua | Language::Luau | Language::Sql => ("-- ", ""),
        Language::Python | Language::Shell | Language::Toml | Language::Yaml => ("# ", ""),
        Language::Text | Language::Json => return None,
        _ => ("// ", ""),
    };
    let start = crate::language::byte_at(text, start);
    let end = crate::language::byte_at(text, end);
    let first = text[..start].rfind('\n').map_or(0, |byte| byte + 1);
    let last = if end > start && text[..end].ends_with('\n') {
        end - 1
    } else {
        end
    };
    let last = text[last..]
        .find('\n')
        .map_or(text.len(), |size| last + size);
    let lines = &text[first..last];
    let uncomment = lines.split('\n').map(str::trim_start).all(|line| {
        line.is_empty()
            || line
                .strip_prefix(open)
                .is_some_and(|rest| rest.ends_with(close))
    });
    let mut result = text[..first].to_owned();
    let mut caret = None;
    let mut offset = first;
    for (index, line) in lines.split('\n').enumerate() {
        if index > 0 {
            result.push('\n');
        }
        let body = line.trim_start_matches([' ', '\t']);
        let indent = line.len() - body.len();
        let (prefix, content, suffix) = if body.is_empty() && lines.contains('\n') {
            ("", body, "")
        } else if uncomment
            && let Some(content) = body
                .strip_prefix(open)
                .and_then(|rest| rest.strip_suffix(close))
        {
            ("", content, "")
        } else if body
            .strip_prefix(open)
            .is_some_and(|rest| rest.ends_with(close))
        {
            ("", body, "")
        } else {
            (open, body, close)
        };
        if start == end && start >= offset && start <= offset + line.len() {
            let column = start - offset;
            let position = if column < indent {
                column
            } else if uncomment && content != body {
                indent
                    + column
                        .saturating_sub(indent + open.len())
                        .min(content.len())
            } else {
                column + prefix.len()
            };
            let new_line = format!("{}{prefix}{content}{suffix}", &line[..indent]);
            caret = Some(
                result.chars().count()
                    + new_line[..new_line.floor_char_boundary(position)]
                        .chars()
                        .count(),
            );
        }
        result.push_str(&line[..indent]);
        result.push_str(prefix);
        result.push_str(content);
        result.push_str(suffix);
        offset += line.len() + 1;
    }
    let selection = caret.map_or_else(
        || (text[..first].chars().count(), result.chars().count()),
        |caret| (caret, caret),
    );
    result.push_str(&text[last..]);
    Some((result, selection))
}

pub fn smart_newline(
    document: &Document,
    start: usize,
    end: usize,
    width: usize,
    spaces: bool,
) -> (String, usize) {
    let left = crate::language::byte_at(&document.text, start);
    let right = crate::language::byte_at(&document.text, end);
    let line = document.text[..left]
        .rsplit('\n')
        .next()
        .unwrap_or_default();
    let prefix = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    let before = line.trim_end();
    let after = &document.text[right..];
    let closing = match before.chars().next_back() {
        Some('{') => Some('}'),
        Some('[') => Some(']'),
        Some('(') => Some(')'),
        _ => None,
    };
    let is_braced_language = !matches!(document.language, Language::Text | Language::Markdown);
    let pair = closing.filter(|_| is_braced_language);
    let block_indent = (document.language == Language::Python && before.ends_with(':'))
        || (matches!(document.language, Language::Lua | Language::Luau)
            && (before.ends_with(" then") || before.ends_with(" do")));
    let html_pair = document.language == Language::Html
        && before.ends_with('>')
        && after.starts_with("</")
        && before
            .rsplit('<')
            .next()
            .is_some_and(|tag| !tag.starts_with(['/', '!', '?']));
    let indent = if pair.is_some() || block_indent || html_pair {
        if spaces {
            " ".repeat(width)
        } else {
            "\t".into()
        }
    } else {
        String::new()
    };
    let mut insertion = format!("\n{prefix}{indent}");
    let cursor = start + insertion.chars().count();
    if html_pair || pair.is_some_and(|close| after.starts_with(close)) {
        insertion.push_str(&format!("\n{prefix}"));
    }
    let mut text = document.text.clone();
    text.replace_range(left..right, &insertion);
    (text, cursor)
}

pub fn move_lines(
    text: &str,
    (start, end): (usize, usize),
    down: bool,
) -> Option<(String, (usize, usize))> {
    let left = crate::language::byte_at(text, start);
    let right = crate::language::byte_at(text, end);
    let first = text[..left].rfind('\n').map_or(0, |at| at + 1);
    let inner_end = if right > left && text[..right].ends_with('\n') {
        right - 1
    } else {
        right
    };
    let last = text[inner_end..]
        .find('\n')
        .map_or(text.len(), |offset| inner_end + offset);
    let (outside_start, outside_end, before, after, shift) = if down {
        if last == text.len() {
            return None;
        }
        let next = text[last + 1..]
            .find('\n')
            .map_or(text.len(), |offset| last + 1 + offset);
        let adjacent = &text[last + 1..next];
        (
            first,
            next,
            adjacent,
            &text[first..last],
            (adjacent.chars().count() + 1) as isize,
        )
    } else {
        if first == 0 {
            return None;
        }
        let previous = text[..first - 1].rfind('\n').map_or(0, |at| at + 1);
        let adjacent = &text[previous..first - 1];
        (
            previous,
            last,
            &text[first..last],
            adjacent,
            -((adjacent.chars().count() + 1) as isize),
        )
    };
    let result = format!(
        "{}{before}\n{after}{}",
        &text[..outside_start],
        &text[outside_end..]
    );
    let limit = result.chars().count();
    Some((
        result,
        (
            start.saturating_add_signed(shift).min(limit),
            end.saturating_add_signed(shift).min(limit),
        ),
    ))
}

pub fn indent_selection(
    document: &Document,
    start: usize,
    end: usize,
    width: usize,
    spaces: bool,
    backwards: bool,
) -> Option<(String, (usize, usize))> {
    let left = crate::language::byte_at(&document.text, start);
    let right = crate::language::byte_at(&document.text, end);
    let first = document.text[..left].rfind('\n').map_or(0, |at| at + 1);
    if start == end && !backwards {
        let column = document.text[first..left]
            .chars()
            .fold(0, |column, character| {
                if character == '\t' {
                    column + (width - column % width)
                } else {
                    column + 1
                }
            });
        let addition = if spaces {
            " ".repeat(width - column % width)
        } else {
            "\t".into()
        };
        let mut text = document.text.clone();
        text.insert_str(left, &addition);
        let caret = start + addition.len();
        return Some((text, (caret, caret)));
    }
    let last = if right > left && document.text[..right].ends_with('\n') {
        right - 1
    } else {
        right
    };
    let last = document.text[last..]
        .find('\n')
        .map_or(document.text.len(), |size| last + size);
    let addition = if spaces {
        " ".repeat(width)
    } else {
        "\t".into()
    };
    let mut output = document.text[..first].to_owned();
    for (index, line) in document.text[first..last].split('\n').enumerate() {
        if index > 0 {
            output.push('\n');
        }
        if backwards {
            let drop = if line.starts_with('\t') {
                1
            } else {
                line.bytes()
                    .take(width)
                    .take_while(|&byte| byte == b' ')
                    .count()
            };
            output.push_str(&line[drop..]);
        } else {
            output.push_str(&addition);
            output.push_str(line);
        }
    }
    let anchor = document.text[..first].chars().count();
    let count = output.chars().count();
    let selection = if start == end {
        let offset = last - first - (output.len() - first);
        let caret = start.saturating_sub(offset).max(anchor);
        (caret, caret)
    } else {
        (anchor, count)
    };
    output.push_str(&document.text[last..]);
    (output != document.text).then_some((output, selection))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_lines_by_unicode_characters_and_stops_at_boundaries() {
        let original = "é\nsecond\nthird";
        let (text, range) = move_lines(original, (2, 8), false).unwrap();
        assert_eq!((text.as_str(), range), ("second\né\nthird", (0, 6)));
        assert_eq!(
            move_lines(&text, range, true).unwrap(),
            (original.to_owned(), (2, 8))
        );
        assert!(move_lines(original, (0, 1), false).is_none());
        assert!(move_lines(original, (14, 14), true).is_none());
    }

    #[test]
    fn saving_preserves_windows_line_endings_and_bom() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("example.rs");
        fs::write(&path, "\u{feff}fn main() {\r\n}\r\n").unwrap();
        let mut doc = Document::open(1, path.clone()).unwrap();
        assert_eq!(doc.text, "fn main() {\n}\n");
        doc.text = "fn main() {\n    println!(\"Hello\");\n}\n".into();
        doc.save(path.clone()).unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "\u{feff}fn main() {\r\n    println!(\"Hello\");\r\n}\r\n"
        );
        assert!(!doc.dirty());
    }

    #[test]
    fn line_comment_respects_multiline_selection_boundary() {
        let text = "    α();\n    β();\n";
        let (commented, selected) =
            toggle_comment(text, 0, "    α();\n".chars().count(), Language::Rust).unwrap();
        assert_eq!(commented, "    // α();\n    β();\n");
        assert_eq!(
            toggle_comment(&commented, selected.0, selected.1, Language::Rust)
                .unwrap()
                .0,
            text
        );
    }

    #[test]
    fn newline_indents_between_braces_and_places_the_cursor_inside() {
        let mut doc = Document::new(1, Language::Rust);
        doc.text = "fn main() {}".into();
        let (result, cursor) = smart_newline(&doc, 11, 11, 4, true);
        assert_eq!(result, "fn main() {\n    \n}");
        assert_eq!(cursor, 16);
    }
}
