use std::{collections::HashSet, ops::Range, path::Path};

mod detect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Text,
    Html,
    Css,
    JavaScript,
    TypeScript,
    Rust,
    C,
    Cpp,
    CSharp,
    Java,
    Lua,
    Luau,
    Python,
    Go,
    Json,
    Markdown,
    Shell,
    Sql,
    Toml,
    Yaml,
    Xml,
}

impl Language {
    pub fn line_comment(self) -> Option<&'static str> {
        match self {
            Self::Lua | Self::Luau | Self::Sql => Some("--"),
            Self::Python | Self::Shell | Self::Toml | Self::Yaml => Some("#"),
            Self::Text | Self::Json | Self::Html | Self::Xml | Self::Markdown | Self::Css => None,
            _ => Some("//"),
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|language| language.lsp_id() == id)
    }
    pub const ALL: &[Self] = &[
        Self::Text,
        Self::Html,
        Self::Css,
        Self::JavaScript,
        Self::TypeScript,
        Self::Rust,
        Self::C,
        Self::Cpp,
        Self::CSharp,
        Self::Java,
        Self::Lua,
        Self::Luau,
        Self::Python,
        Self::Go,
        Self::Json,
        Self::Markdown,
        Self::Shell,
        Self::Sql,
        Self::Toml,
        Self::Yaml,
        Self::Xml,
    ];

    pub fn detect(path: Option<&Path>, text: &str) -> Self {
        if let Some(path) = path {
            let named = Self::from_filename(path);
            if named != Self::Text {
                if named == Self::C
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("h"))
                    && detect::from_text(text) == Self::Cpp
                {
                    return Self::Cpp;
                }
                return named;
            }
        }
        detect::from_text(text)
    }

    fn from_filename(path: &Path) -> Self {
        match path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "readme" | "changelog" | "contributing" => return Self::Markdown,
            ".bashrc" | ".bash_profile" | ".profile" | ".zshrc" | ".zprofile" => {
                return Self::Shell;
            }
            "cargo.lock" | "pyproject.toml" => return Self::Toml,
            "deno.lock" | ".eslintrc" | ".babelrc" | "composer.lock" => return Self::Json,
            _ => {}
        }
        match path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "html" | "htm" => Self::Html,
            "css" | "scss" => Self::Css,
            "js" | "jsx" | "mjs" | "cjs" => Self::JavaScript,
            "ts" | "tsx" | "mts" | "cts" => Self::TypeScript,
            "rs" => Self::Rust,
            "c" | "h" => Self::C,
            "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => Self::Cpp,
            "cs" => Self::CSharp,
            "java" => Self::Java,
            "lua" => Self::Lua,
            "luau" => Self::Luau,
            "py" | "pyw" | "pyi" => Self::Python,
            "go" => Self::Go,
            "json" | "jsonc" | "code-workspace" => Self::Json,
            "md" | "markdown" => Self::Markdown,
            "sh" | "bash" | "zsh" => Self::Shell,
            "sql" => Self::Sql,
            "toml" => Self::Toml,
            "yml" | "yaml" => Self::Yaml,
            "xml" | "svg" => Self::Xml,
            _ => Self::Text,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "Plain text",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Rust => "Rust",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::CSharp => "C#",
            Self::Java => "Java",
            Self::Lua => "Lua",
            Self::Luau => "Luau",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::Json => "JSON",
            Self::Markdown => "Markdown",
            Self::Shell => "Shell",
            Self::Sql => "SQL",
            Self::Toml => "TOML",
            Self::Yaml => "YAML",
            Self::Xml => "XML",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Text => "plaintext",
            Self::CSharp => "csharp",
            Self::Cpp => "cpp",
            Self::Shell => "shellscript",
            _ => self.extension(),
        }
    }

    pub fn lsp_id(self) -> &'static str {
        match self {
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Rust => "rust",
            Self::Python => "python",
            Self::Markdown => "markdown",
            Self::Yaml => "yaml",
            _ => self.id(),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Html => "html",
            Self::Css => "css",
            Self::JavaScript => "js",
            Self::TypeScript => "ts",
            Self::Rust => "rs",
            Self::C => "c",
            Self::Cpp => "cpp",
            Self::CSharp => "cs",
            Self::Java => "java",
            Self::Lua => "lua",
            Self::Luau => "luau",
            Self::Python => "py",
            Self::Go => "go",
            Self::Json => "json",
            Self::Markdown => "md",
            Self::Shell => "sh",
            Self::Sql => "sql",
            Self::Toml => "toml",
            Self::Yaml => "yml",
            Self::Xml => "xml",
        }
    }

    pub fn syntax_extension(self) -> &'static str {
        match self {
            Self::Luau => "lua",
            Self::TypeScript => "js",
            _ => self.extension(),
        }
    }

    pub fn starters(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Html => &[
                (
                    "html:5",
                    "<!doctype html>\n<html lang=\"en\">\n<head>\n    <meta charset=\"utf-8\">\n    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n    <title>Untitled</title>\n</head>\n<body>\n    $0\n</body>\n</html>",
                ),
                ("link:css", "<link rel=\"stylesheet\" href=\"$0\">"),
                ("script:src", "<script src=\"$0\"></script>"),
                (
                    "meta:viewport",
                    "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
                ),
            ],
            Self::Css => &[
                (
                    "flex",
                    "display: flex;\n    align-items: center;\n    gap: $0;",
                ),
                (
                    "grid",
                    "display: grid;\n    grid-template-columns: repeat($0, 1fr);",
                ),
                ("@media", "@media (min-width: $0) {\n    \n}"),
            ],
            Self::JavaScript => &[
                ("console.log", "console.log($0);"),
                ("function", "function $0() {\n    \n}"),
                ("arrow", "($0) => {\n    \n}"),
                ("fetch", "const response = await fetch($0);"),
                ("import", "import { $0 } from '';"),
                ("event", "addEventListener('$0', (event) => {\n    \n});"),
            ],
            Self::TypeScript => &[
                ("interface", "interface $0 {\n    \n}"),
                ("type", "type $0 = {\n    \n};"),
                ("function", "function $0(): void {\n    \n}"),
                ("console.log", "console.log($0);"),
                ("import", "import { $0 } from '';"),
            ],
            Self::Rust => &[
                ("main", "fn main() {\n    $0\n}"),
                ("println!", "println!(\"$0\");"),
                ("fn", "fn $0() {\n    \n}"),
                ("test", "#[test]\nfn $0() {\n    \n}"),
                ("derive", "#[derive($0)]"),
                ("match", "match $0 {\n    _ => {},\n}"),
            ],
            Self::C => &[
                (
                    "main",
                    "#include <stdio.h>\n\nint main(void) {\n    $0\n    return 0;\n}",
                ),
                ("printf", "printf(\"$0\");"),
                ("include", "#include <$0>"),
            ],
            Self::Cpp => &[
                (
                    "main",
                    "#include <iostream>\n\nint main() {\n    $0\n    return 0;\n}",
                ),
                ("cout", "std::cout << $0 << '\\n';"),
                ("class", "class $0 {\npublic:\n    \n};"),
            ],
            Self::CSharp => &[
                ("Console.WriteLine", "Console.WriteLine($0);"),
                ("class", "public class $0\n{\n    \n}"),
                ("foreach", "foreach (var item in $0)\n{\n    \n}"),
            ],
            Self::Java => &[
                (
                    "main",
                    "public static void main(String[] args) {\n    $0\n}",
                ),
                ("System.out.println", "System.out.println($0);"),
                ("class", "public class $0 {\n    \n}"),
            ],
            Self::Lua => &[
                ("function", "local function $0()\n    \nend"),
                ("require", "local module = require($0)"),
                ("pairs", "for key, value in pairs($0) do\n    \nend"),
            ],
            Self::Luau => &[
                ("function", "local function $0()\n    \nend"),
                ("service", "local service = game:GetService(\"$0\")"),
                ("strict", "--!strict\n$0"),
                ("type", "export type $0 = {\n    \n}"),
            ],
            Self::Python => &[
                ("def", "def $0():\n    pass"),
                ("main", "if __name__ == \"__main__\":\n    $0"),
                ("print", "print($0)"),
            ],
            Self::Go => &[
                ("main", "package main\n\nfunc main() {\n    $0\n}"),
                ("func", "func $0() {\n    \n}"),
            ],
            Self::Markdown => &[
                ("link", "[$0](https://)"),
                ("code", "```$0\n\n```"),
                ("task", "- [ ] $0"),
            ],
            Self::Shell => &[
                ("shebang", "#!/usr/bin/env bash\n$0"),
                ("for", "for item in $0; do\n    \ndone"),
            ],
            Self::Sql => &[
                ("select", "SELECT $0\nFROM table_name;"),
                ("join", "JOIN $0 ON "),
            ],
            _ => &[],
        }
    }

    fn vocabulary(self) -> &'static str {
        match self {
            Self::Text | Self::Markdown => "",
            Self::Html => {
                "a article aside audio body button canvas code details div em fieldset figcaption figure footer form h1 h2 h3 h4 h5 h6 head header html iframe img input label legend li link main meta nav ol option p picture pre section select small source span strong style summary table tbody td textarea th thead time title tr ul video"
            }
            Self::Css => {
                "align-content align-items align-self animation aspect-ratio background background-color background-image border border-radius box-shadow box-sizing color content cursor display filter flex flex-direction flex-grow flex-wrap font-family font-size font-weight gap grid grid-area grid-template-columns height inset justify-content letter-spacing line-height list-style margin margin-inline max-width min-height object-fit opacity outline overflow padding pointer-events position text-align text-decoration transform transition visibility white-space width z-index absolute auto block center column fixed hidden inherit inline inline-block none relative rem repeat rgba row solid sticky transparent var"
            }
            Self::JavaScript | Self::TypeScript => {
                "Array Boolean Date Error JSON Map Math Number Object Promise RegExp Set String Symbol WeakMap async await break case catch class const continue debugger default delete document else export extends false finally for from function globalThis if import instanceof let localStorage new null navigator of return static super switch this throw true try typeof undefined var void while window yield addEventListener appendChild createElement getElementById querySelector querySelectorAll setInterval setTimeout interface keyof never readonly satisfies type unknown"
            }
            Self::Rust => {
                "Self String Option Result Some None Ok Err Box Vec HashMap HashSet Arc Rc Iterator IntoIterator Debug Clone Copy Default Display Send Sync as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type unsafe use where while eprintln! format! dbg! assert! vec! todo! unwrap expect collect iter iter_mut map filter enumerate"
            }
            Self::C => {
                "alignas auto bool break calloc case char const constexpr continue default do double else enum extern false float for free goto if inline int long malloc nullptr realloc register restrict return short signed sizeof static struct switch typedef union unsigned void volatile while true printf fprintf scanf memset memcpy strlen stdio.h stdlib.h string.h stdint.h"
            }
            Self::Cpp => {
                "alignas auto bool break case char class concept const constexpr continue default delete do double else enum explicit extern false float for friend goto if inline int long namespace new nullptr private protected public return short signed sizeof static std struct switch template typedef typename union unsigned using virtual void volatile while true cout cin cerr vector string unique_ptr shared_ptr optional variant move unordered_map"
            }
            Self::CSharp => {
                "abstract async await bool break byte case catch char class const continue decimal default delegate double else enum event false finally float foreach for if in int interface internal is lock long namespace new null object override partial private protected public readonly record ref return sealed short static string struct switch this throw true try using var virtual void while Console DateTime Dictionary Enumerable IEnumerable List String Task ValueTask WriteLine"
            }
            Self::Java => {
                "abstract assert boolean break byte case catch char class continue default double else enum extends final finally float for if implements import instanceof int interface long native new null package private protected public record return short static super switch synchronized this throw throws transient try var void volatile while ArrayList Arrays Collections HashMap HashSet List Map Optional Set String StringBuilder System println"
            }
            Self::Lua => {
                "and break do else elseif end false for function goto if in local nil not or repeat return then true until while assert error ipairs next pairs pcall print require select tonumber tostring type unpack coroutine math io os string table utf8"
            }
            Self::Luau => {
                "and break do else elseif end false for function if in local nil not or repeat return then true until while assert error ipairs next pairs pcall print require select tonumber tostring type unpack coroutine math os string table utf8 warn game workspace script Vector3 CFrame Color3 Instance Enum RunService Players ReplicatedStorage task typeof export continue GetService FindFirstChild WaitForChild Connect"
            }
            Self::Python => {
                "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield bool dict enumerate filter float int len list map open print range set sorted str super tuple zip"
            }
            Self::Go => {
                "append bool break byte case chan const continue defer delete else error fallthrough false float64 for func go goto if import int interface len make map new nil package panic range recover return select string struct switch true type var fmt Println"
            }
            Self::Json => "true false null",
            Self::Yaml => "true false null yes no",
            Self::Toml => "true false",
            Self::Shell => {
                "alias case cd command declare do done echo elif else esac export fi for function if local printf read return set shift source then trap unset while"
            }
            Self::Sql => {
                "ALTER AS ASC BEGIN BY CASE COMMIT COUNT CREATE DELETE DESC DISTINCT DROP ELSE END EXISTS FROM GROUP HAVING IN INDEX INNER INSERT INTO IS JOIN LEFT LIMIT NOT NULL OFFSET ON ORDER OUTER PRIMARY REFERENCES RIGHT ROLLBACK SELECT SET TABLE THEN UNION UNIQUE UPDATE VALUES WHERE WITH"
            }
            Self::Xml => "xml version encoding xmlns schemaLocation",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub label: String,
    pub insert: String,
    pub detail: &'static str,
    pub range: Range<usize>,
    pub additional_edits: Vec<(Range<usize>, String)>,
}

pub fn byte_at(text: &str, character: usize) -> usize {
    text.char_indices()
        .nth(character)
        .map_or(text.len(), |(byte, _)| byte)
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '!' | '@')
}

pub fn prefix(text: &str, cursor: usize) -> Range<usize> {
    let start = text[..cursor].rfind(|c| !word_char(c)).map_or(0, |byte| {
        byte + text[byte..].chars().next().unwrap().len_utf8()
    });
    start..cursor
}

pub fn complete(
    language: Language,
    text: &str,
    cursor: usize,
    related: &[&str],
    manual: bool,
) -> Vec<Suggestion> {
    let mut range = prefix(text, cursor);
    if language == Language::Html && text[..range.start].ends_with(':') {
        range.start = prefix(text, range.start - 1).start;
    }
    let query = text[range.clone()].to_lowercase();
    let tag = language == Language::Html && text[..range.start].ends_with('<');
    let closing_tag = language == Language::Html && text[..range.start].ends_with("</");
    if !manual
        && query.chars().count() < 2
        && !tag
        && !closing_tag
        && !(language == Language::Html && query == "!")
    {
        return Vec::new();
    }
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |label: &str, insert: String, detail, range: Range<usize>| {
        if items.len() < 40
            && label.to_lowercase().starts_with(&query)
            && seen.insert(label.to_owned())
        {
            items.push(Suggestion {
                label: label.to_owned(),
                insert,
                detail,
                range,
                additional_edits: Vec::new(),
            });
        }
    };
    if language == Language::Html && !tag && !closing_tag {
        let context = text[..range.start].rsplit(['<', '>']).next().unwrap_or("");
        if text[..range.start]
            .rfind(['<', '>'])
            .is_some_and(|position| text.as_bytes()[position] == b'<')
            && context.contains(char::is_whitespace)
        {
            for attribute in "alt aria-label class data- disabled for height href id lang loading name placeholder rel role src style tabindex target title type value width".split_whitespace() {
                let insert = if attribute == "disabled" || text[cursor..].starts_with('=') { attribute.into() } else { format!("{attribute}=\"$0\"") };
                add(attribute, insert, "HTML attribute", range.clone());
            }
            return items;
        }
    }
    if language == Language::Css {
        let declaration = text[..range.start]
            .rsplit(['{', '}', ';'])
            .next()
            .unwrap_or("");
        if let Some((property, _)) = declaration.split_once(':') {
            let values = match property.trim() {
                "display" => {
                    "block contents flex flow-root grid inline inline-block inline-flex inline-grid none table"
                }
                "position" => "absolute fixed relative static sticky",
                "flex-direction" => "column column-reverse row row-reverse",
                "align-items" | "justify-content" => {
                    "baseline center end flex-end flex-start space-around space-between space-evenly start stretch"
                }
                "overflow" | "overflow-x" | "overflow-y" => "auto clip hidden scroll visible",
                "color" | "background-color" => {
                    "black blue currentColor gray green inherit red transparent white"
                }
                _ => "auto inherit initial none revert unset var",
            };
            for value in values.split_whitespace() {
                add(value, value.to_owned(), "CSS value", range.clone());
            }
            return items;
        }
    }
    if !tag && !closing_tag {
        if language == Language::Html && query == "!" {
            add(
                "!",
                Language::Html.starters()[0].1.into(),
                "HTML document",
                range.clone(),
            );
        }
        for &(label, insert) in language.starters() {
            add(label, insert.into(), "Snippet", range.clone());
        }
    }
    if matches!(
        language,
        Language::JavaScript | Language::TypeScript | Language::CSharp | Language::Java
    ) && text[..range.start].ends_with('.')
    {
        let member_start = text[..range.start]
            .rfind(|c: char| !c.is_alphanumeric() && c != '_' && c != '.')
            .map_or(0, |byte| {
                byte + text[byte..].chars().next().unwrap().len_utf8()
            });
        let receiver = &text[member_start..range.start];
        for &(label, insert) in language.starters() {
            if let Some(member) = label.strip_prefix(receiver) {
                add(
                    member,
                    insert[receiver.len()..].into(),
                    "Member snippet",
                    range.clone(),
                );
            }
        }
    }
    for word in language.vocabulary().split_whitespace() {
        if language == Language::Html && !closing_tag {
            let open = if tag { "" } else { "<" };
            let insert = match word {
                "img" => format!("{open}img src=\"$0\" alt=\"\">"),
                "a" => format!("{open}a href=\"$0\"></a>"),
                "input" | "meta" | "link" | "source" => format!("{open}{word} $0>"),
                _ => format!("{open}{word}>$0</{word}>"),
            };
            add(word, insert, "HTML tag", range.clone());
        } else if closing_tag {
            add(word, format!("{word}>"), "Closing tag", range.clone());
        } else if word != query {
            add(word, word.to_owned(), "Language", range.clone());
        }
    }
    if !tag && !closing_tag && !query.is_empty() {
        for source in std::iter::once(text).chain(related.iter().copied()) {
            for word in source.split(|c| !word_char(c)).take(20_000) {
                if word.len() > query.len() && word.len() <= 96 {
                    add(word, word.to_owned(), "Open files", range.clone());
                }
            }
        }
    }
    items
}

pub fn lsp_position(text: &str, byte: usize) -> (usize, usize) {
    let before = &text[..byte];
    (
        before.bytes().filter(|&c| c == b'\n').count(),
        before
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .encode_utf16()
            .count(),
    )
}

pub fn lsp_byte(text: &str, line: usize, column: usize) -> Option<usize> {
    let mut offset = 0;
    for row in text.split('\n').take(line) {
        offset += row.len() + 1;
    }
    let row = text.get(offset..)?.split('\n').next()?;
    let mut units = 0;
    for (byte, c) in row.char_indices() {
        if units == column {
            return Some(offset + byte);
        }
        units += c.len_utf16();
    }
    (units == column).then_some(offset + row.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_completion_only_replaces_the_tag_name() {
        let items = complete(Language::Html, "🌿 <bu", "🌿 <bu".len(), &[], false);
        let item = items.iter().find(|item| item.label == "button").unwrap();
        assert_eq!(&"🌿 <bu"[item.range.clone()], "bu");
        assert_eq!(item.insert, "button>$0</button>");
    }

    #[test]
    fn utf16_positions_round_trip() {
        let text = "first\n🌿a";
        assert_eq!(lsp_position(text, text.len()), (1, 3));
        assert_eq!(lsp_byte(text, 1, 3), Some(text.len()));
        assert_eq!(lsp_byte(text, 1, 1), None);
        assert_eq!(lsp_byte(text, 2, 0), None);
    }

    #[test]
    fn css_value_completion_leaves_the_property_in_place() {
        let text = "body { display: fl";
        let results = complete(Language::Css, text, text.len(), &[], false);
        assert_eq!(&text[results[0].range.clone()], "fl");
        assert_eq!(results[0].insert, "flex");
    }

    #[test]
    fn requested_languages_have_built_in_suggestions() {
        for (language, input, expected) in [
            (Language::Html, "<bu", "button"),
            (Language::Css, "back", "background"),
            (Language::JavaScript, "console.lo", "log"),
            (Language::TypeScript, "inter", "interface"),
            (Language::Rust, "print", "println!"),
            (Language::C, "prin", "printf"),
            (Language::Cpp, "cou", "cout"),
            (Language::CSharp, "Console.Wr", "WriteLine"),
            (Language::Java, "System.out.pr", "println"),
            (Language::Lua, "fun", "function"),
            (Language::Luau, "serv", "service"),
            (Language::Python, "pri", "print"),
            (Language::Go, "fun", "func"),
        ] {
            assert!(
                complete(language, input, input.len(), &[], false)
                    .iter()
                    .any(|item| item.label == expected),
                "{language:?}: {expected}"
            );
        }
    }
}
