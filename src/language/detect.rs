use super::Language;

const SAMPLE_BYTES: usize = 8192;

pub(super) fn from_text(text: &str) -> Language {
    use Language::*;

    let text = text.trim_start_matches('\u{feff}');
    let sample = &text[..text.floor_char_boundary(SAMPLE_BYTES.min(text.len()))];
    let sample = sample.trim();
    if sample.is_empty() {
        return Text;
    }
    let first = sample.lines().next().unwrap_or_default().trim();
    if let Some(command) = first.strip_prefix("#!") {
        for token in command.split_whitespace() {
            let executable = token.rsplit('/').next().unwrap_or(token);
            let name = executable.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
            match name {
                "python" | "pypy" => return Python,
                "node" | "nodejs" => return JavaScript,
                "deno" | "ts-node" => return TypeScript,
                "sh" | "bash" | "dash" | "zsh" | "ksh" | "fish" => return Shell,
                "lua" | "luajit" => return Lua,
                "luau" => return Luau,
                _ => {}
            }
        }
    }

    let lower = sample.to_ascii_lowercase();
    let markup = lower
        .strip_prefix("<!--")
        .and_then(|comment| comment.split_once("-->"))
        .map_or(lower.as_str(), |(_, rest)| rest.trim_start());
    if markup.starts_with("<!doctype html")
        || [
            "html", "head", "body", "div", "span", "p", "a", "h1", "h2", "h3", "main", "section",
            "article", "form", "script", "style", "button", "input", "img", "ul", "ol", "li",
            "table", "nav", "footer",
        ]
        .iter()
        .any(|tag| starts_tag(markup, tag))
    {
        return Html;
    }
    if markup.starts_with("<?xml")
        || starts_tag(markup, "svg")
        || (markup.starts_with('<') && markup.contains("</"))
    {
        return Xml;
    }

    let line = |prefix: &str| {
        sample
            .lines()
            .any(|line| line.trim_start().starts_with(prefix))
    };
    let object_key = sample.strip_prefix('{').is_some_and(|body| {
        let body = body.trim_start();
        body.starts_with('"')
            && body
                .split_once(':')
                .is_some_and(|(key, _)| key.trim_end().ends_with('"'))
    });
    if object_key
        || (sample.starts_with(['{', '['])
            && serde_json::from_str::<serde_json::Value>(sample).is_ok())
    {
        return Json;
    }
    if line("--!strict") || line("--!nonstrict") || (line("export type ") && line("local ")) {
        return Luau;
    }
    if line("fn ")
        || line("pub fn ")
        || line("use std::")
        || line("let mut ")
        || sample.contains("println!(")
    {
        return Rust;
    }
    if sample.contains("std::")
        || sample.contains("#include <iostream>")
        || sample.contains("#include <vector>")
        || (line("class ") && (line("public:") || line("private:")))
        || line("template <")
        || line("template<")
    {
        return Cpp;
    }
    if line("#include") || (sample.contains("int main(") && sample.contains('{')) {
        return C;
    }
    if line("using System")
        || sample.contains("Console.WriteLine(")
        || (line("namespace ") && sample.contains("string[] args"))
    {
        return CSharp;
    }
    if line("import java.")
        || sample.contains("public static void main(String")
        || sample.contains("System.out.println(")
        || line("public class ")
    {
        return Java;
    }
    if (line("package ") && (line("func ") || line("import \"")))
        || line("func main()")
        || sample.contains("fmt.Println(")
    {
        return Go;
    }
    if sample.lines().map(str::trim).any(|line| {
        (line.starts_with("def ") || line.starts_with("async def "))
            && line.contains('(')
            && (line.ends_with(':') || line.contains("):"))
    }) || sample.contains("if __name__ ==")
        || (line("from ") && sample.contains(" import "))
    {
        return Python;
    }
    if line("local function ")
        || (line("local ") && sample.contains('='))
        || (line("function ") && line("end"))
    {
        return Lua;
    }
    if line("print(") && !sample.contains(';') {
        return Python;
    }
    if line("import type ")
        || line("declare const ")
        || ((line("interface ") || line("export interface ") || line("namespace "))
            && sample.contains('{'))
        || ((line("type ") || line("export type ")) && sample.contains('='))
        || sample.lines().map(str::trim).any(|line| {
            ["const ", "let "]
                .iter()
                .any(|prefix| line.starts_with(prefix))
                && line.split_once('=').is_some_and(|(name, _)| {
                    name.split_once(':').is_some_and(|(name, ty)| {
                        !name.trim().contains(['{', '[']) && !ty.trim().is_empty()
                    })
                })
        })
    {
        return TypeScript;
    }
    if sample.contains("console.log(")
        || sample.contains("=>")
        || line("export default ")
        || line("import {")
        || (line("function ") || line("const ") || line("let ") || line("var "))
            && (sample.contains(';') || sample.contains('{'))
    {
        return JavaScript;
    }
    if (lower.starts_with("select ") && (lower.contains(" from ") || lower.contains("\nfrom ")))
        || (lower.starts_with("update ") && lower.contains(" set "))
        || [
            "create table ",
            "insert into ",
            "delete from ",
            "alter table ",
        ]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
    {
        return Sql;
    }
    if let Some((selector, declarations)) = sample.split_once('{')
        && !selector.trim().is_empty()
        && declarations.split_once('}').is_some_and(|(body, _)| {
            body.split(';').any(|part| {
                part.split_once(':').is_some_and(|(property, value)| {
                    let property = property.trim();
                    !property.is_empty()
                        && !value.trim().is_empty()
                        && property
                            .bytes()
                            .all(|c| c.is_ascii_lowercase() || c == b'-')
                })
            })
        })
    {
        return Css;
    }
    if sample.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("```")
            || line.split_once(' ').is_some_and(|(prefix, _)| {
                !prefix.is_empty() && prefix.len() <= 6 && prefix.bytes().all(|c| c == b'#')
            })
    }) {
        return Markdown;
    }
    if first.starts_with('[')
        && first.ends_with(']')
        && sample.lines().any(|line| line.contains('='))
    {
        return Toml;
    }
    if line("set -e") || line("set -u") || (first.starts_with("if [ ") && sample.contains("; then"))
    {
        return Shell;
    }
    if sample
        .lines()
        .filter(|line| {
            line.split_once(':').is_some_and(|(key, value)| {
                let key = key.trim();
                !key.is_empty()
                    && key
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                    && (value.is_empty() || value.starts_with(char::is_whitespace))
            })
        })
        .take(2)
        .count()
        == 2
    {
        return Yaml;
    }
    Text
}

#[cfg(test)]
mod tests {
    use super::Language::{self, *};
    use std::path::Path;

    #[test]
    fn recognizes_content_in_untitled_buffers() {
        for (text, expected) in [
            ("<!-- page -->\n<!doctype HTML>\n<html>", Html),
            ("<svg viewBox=\"0 0 8 8\"/>", Xml),
            ("body { color: red; }", Css),
            ("const answer = () => 42;", JavaScript),
            ("const answer: number = 42;", TypeScript),
            ("fn main() { println!(\"hi\"); }", Rust),
            ("#include <stdio.h>\nint main() {}", C),
            ("#include <vector>\nint main() {}", Cpp),
            ("using System;\nConsole.WriteLine(42);", CSharp),
            ("public class Example {}", Java),
            ("local function foo()\nend", Lua),
            ("--!strict\nlocal x: number = 1", Luau),
            ("def main():\n    print('hello')", Python),
            ("package main\nfunc main() {}", Go),
            ("{\"nested\": [1, 2]}", Json),
            ("# Notes\n\nSome prose", Markdown),
            ("#!/usr/bin/env bash\nprintf 'hello'", Shell),
            ("SELECT * FROM example", Sql),
            ("[package]\nname = 'demo'", Toml),
            ("name: demo\nversion: 1", Yaml),
            ("Here are some notes about this project.", Text),
            ("type your notes here", Text),
        ] {
            assert_eq!(Language::detect(None, text), expected, "{text}");
        }
    }

    #[test]
    fn respects_known_filenames_and_uses_content_for_ambiguous_ones() {
        assert_eq!(
            Language::detect(Some(Path::new("index.TSX")), "function main() {}"),
            TypeScript
        );
        assert_eq!(Language::detect(Some(Path::new(".bashrc")), ""), Shell);
        assert_eq!(
            Language::detect(
                Some(Path::new("tools")),
                "#!/usr/bin/env python3.12\nprint(42)"
            ),
            Python
        );
        assert_eq!(
            Language::detect(
                Some(Path::new("widget.h")),
                "class Widget {\npublic:\n    int id;\n};"
            ),
            Cpp
        );
        assert_eq!(Language::detect(None, &"€".repeat(3000)), Text);
    }
}

fn starts_tag(markup: &str, tag: &str) -> bool {
    markup
        .strip_prefix('<')
        .and_then(|markup| markup.strip_prefix(tag))
        .is_some_and(|after| {
            after.starts_with(['>', '/']) || after.starts_with(char::is_whitespace)
        })
}
