use crate::language::{Language, byte_at};
use eframe::egui::{Event, InputState, Key, Modifiers};

#[derive(Clone, Copy)]
pub enum Input {
    Character(char),
    Backspace,
}

pub enum Edit {
    Replace(String, (usize, usize)),
    Move(usize),
}

pub fn input(state: &InputState) -> Option<Input> {
    let mut edits = state.events.iter().filter_map(|event| match event {
        Event::Text(text) => Some(
            text.chars()
                .next()
                .filter(|character| "()[]{}>;".contains(*character) && text.len() == 1)
                .map(Input::Character),
        ),
        Event::Key {
            key: Key::Backspace,
            pressed: true,
            modifiers: Modifiers::NONE,
            ..
        } => Some(Some(Input::Backspace)),
        Event::Paste(_) | Event::Cut | Event::Ime(_) => Some(None),
        _ => None,
    });
    let edit = edits.next()??;
    edits.next().is_none().then_some(edit)
}

pub fn consume(state: &mut InputState, input: Input) {
    match input {
        Input::Character(character) => {
            if let Some(index) = state
                .events
                .iter()
                .position(|event| matches!(event, Event::Text(text) if text.starts_with(character)))
            {
                state.events.remove(index);
            }
        }
        Input::Backspace => {
            state.consume_key(Modifiers::NONE, Key::Backspace);
        }
    }
}

pub fn edit(
    text: &str,
    language: Language,
    (start, end): (usize, usize),
    input: Input,
) -> Option<Edit> {
    let left = byte_at(text, start);
    let right = byte_at(text, end);
    let before = &text[..left];
    let after = &text[right..];
    let replace = |from, to, added: &str, selection| {
        let mut result = text.to_owned();
        result.replace_range(from..to, added);
        Edit::Replace(result, selection)
    };
    let previous = before.chars().next_back();
    let next = after.chars().next();
    let line = before.rsplit('\n').next().unwrap_or_default();
    let is_code = outside_string_or_comment(line, language);
    match input {
        Input::Backspace => {
            let open = previous?;
            let close = matching_bracket(open)?;
            (start == end && next == Some(close) && is_code).then(|| {
                replace(
                    left - open.len_utf8(),
                    right + close.len_utf8(),
                    "",
                    (start - 1, start - 1),
                )
            })
        }
        Input::Character('>') if start == end => {
            let tag = pending_tag(before, after, language)?;
            Some(replace(
                left,
                right,
                &format!("></{tag}>"),
                (start + 1, start + 1),
            ))
        }
        Input::Character(typed) if is_code => {
            if start == end
                && next == Some(typed)
                && (matches!(typed, ')' | ']' | '}')
                    || (typed == ';'
                        && previous == Some(')')
                        && matches!(language, Language::JavaScript | Language::TypeScript)))
            {
                return Some(Edit::Move(start + 1));
            }
            let close = matching_bracket(typed)?;
            if start != end {
                let added = format!("{typed}{}{close}", &text[left..right]);
                return Some(replace(left, right, &added, (start + 1, end + 1)));
            }
            if next.is_some_and(|next| {
                !(next.is_whitespace() || matches!(next, ')' | ']' | '}' | ',' | ';' | '>' | ':'))
            }) {
                return None;
            }
            if typed == '{'
                && matches!(language, Language::JavaScript | Language::TypeScript)
                && standalone_callback(line, after)
            {
                return Some(replace(left, right + 1, "{});", (start + 1, start + 1)));
            }
            Some(replace(
                left,
                right,
                &format!("{typed}{close}"),
                (start + 1, start + 1),
            ))
        }
        _ => None,
    }
}

fn matching_bracket(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

fn outside_string_or_comment(line: &str, language: Language) -> bool {
    if matches!(
        language,
        Language::Text | Language::Markdown | Language::Html | Language::Xml
    ) {
        return true;
    }
    let mut quote = None;
    let mut escaped = false;
    for (offset, character) in line.char_indices() {
        if escaped {
            escaped = false;
        } else if let Some(open) = quote {
            if character == open {
                quote = None;
            }
            escaped = character == '\\';
        } else if language
            .line_comment()
            .is_some_and(|marker| line[offset..].starts_with(marker))
        {
            return false;
        } else if matches!(character, '"' | '`')
            || (character == '\'' && language != Language::Rust)
        {
            quote = Some(character);
        }
    }
    quote.is_none()
}

fn standalone_callback(line: &str, after: &str) -> bool {
    if !after.strip_prefix(')').is_some_and(|rest| {
        rest.split('\n')
            .next()
            .unwrap_or_default()
            .trim()
            .is_empty()
    }) {
        return false;
    }
    let line = line.trim();
    let Some((callee, arguments)) = line.split_once('(') else {
        return false;
    };
    let callee = callee.trim();
    !callee.is_empty()
        && !matches!(
            callee,
            "if" | "for" | "while" | "switch" | "catch" | "with" | "function"
        )
        && callee
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '?'))
        && (arguments.ends_with("=>")
            || (arguments.trim_start().starts_with("function") && arguments.ends_with(')')))
}

fn tag_name(tag: &str) -> Option<&str> {
    let length = tag
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')))
        .unwrap_or(tag.len());
    let name = &tag[..length];
    name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        .then_some(name)
}

fn pending_tag<'a>(before: &'a str, after: &str, language: Language) -> Option<&'a str> {
    let (prefix, tag) = before.rsplit_once('<')?;
    let name = tag_name(tag)?;
    let html = matches!(language, Language::Html | Language::Text);
    if !matches!(language, Language::Html | Language::Xml | Language::Text)
        || (language == Language::Text
            && Language::detect(None, &format!("<{name}>")) != Language::Html)
        || tag.trim_end().ends_with('/')
        || (html
            && [
                "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta",
                "param", "source", "track", "wbr",
            ]
            .iter()
            .any(|void| name.eq_ignore_ascii_case(void)))
        || prefix.rfind("<!--") > prefix.rfind("-->")
    {
        return None;
    }
    let attributes = &tag[name.len()..];
    if !attributes.is_empty() && !attributes.starts_with(char::is_whitespace) {
        return None;
    }
    let mut quote = None;
    for character in attributes.chars() {
        match quote {
            Some(open) if open == character => quote = None,
            None if matches!(character, '\'' | '"') => quote = Some(character),
            None if character == '>' => return None,
            _ => {}
        }
    }
    if quote.is_some() {
        return None;
    }

    let matches_name = |candidate: &str| {
        if html {
            candidate.eq_ignore_ascii_case(name)
        } else {
            candidate == name
        }
    };
    if after
        .trim_start()
        .strip_prefix("</")
        .and_then(tag_name)
        .is_some_and(matches_name)
    {
        // An immediately following closer can belong to an outer element of the same name.
        let level: i32 = prefix
            .split('<')
            .skip(1)
            .filter_map(|tag| {
                let end = tag.find('>')?;
                let tag = &tag[..end];
                if let Some(tag) = tag.strip_prefix('/') {
                    tag_name(tag)
                        .filter(|candidate| matches_name(candidate))
                        .map(|_| -1)
                } else {
                    tag_name(tag)
                        .filter(|candidate| {
                            matches_name(candidate) && !tag.trim_end().ends_with('/')
                        })
                        .map(|_| 1)
                }
            })
            .sum();
        if level <= 0 {
            return None;
        }
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(
        text: &str,
        language: Language,
        selection: (usize, usize),
        input: Input,
    ) -> (String, (usize, usize)) {
        match edit(text, language, selection, input) {
            Some(Edit::Replace(text, selection)) => (text, selection),
            _ => panic!("Expected a paired edit for {text:?}"),
        }
    }

    #[test]
    fn brackets_keep_the_caret_inside_and_wrap_unicode_selections() {
        for (open, pair) in [('(', "()"), ('[', "[]"), ('{', "{}")] {
            assert_eq!(
                replace("", Language::Text, (0, 0), Input::Character(open)),
                (pair.into(), (1, 1))
            );
        }
        assert_eq!(
            replace("é猫", Language::Rust, (1, 2), Input::Character('[')),
            ("é[猫]".into(), (2, 3))
        );
        assert!(matches!(
            edit("([])", Language::Rust, (2, 2), Input::Character(']')),
            Some(Edit::Move(3))
        ));
        assert_eq!(
            replace("é{}", Language::Rust, (2, 2), Input::Backspace),
            ("é".into(), (1, 1))
        );
        for text in ["let text = \"", "// example "] {
            let cursor = text.chars().count();
            assert!(
                edit(
                    text,
                    Language::JavaScript,
                    (cursor, cursor),
                    Input::Character('(')
                )
                .is_none()
            );
        }
    }

    #[test]
    fn tags_handle_nested_elements_attributes_and_void_tags() {
        for (before, after, mode, expected) in [
            ("<html", "", Language::Text, "<html></html>"),
            (
                "<DIV title=\"a > b\"",
                "",
                Language::Html,
                "<DIV title=\"a > b\"></DIV>",
            ),
            (
                "<div><div",
                "</div>",
                Language::Html,
                "<div><div></div></div>",
            ),
            ("<note", "", Language::Xml, "<note></note>"),
        ] {
            let cursor = before.chars().count();
            assert_eq!(
                replace(
                    &format!("{before}{after}"),
                    mode,
                    (cursor, cursor),
                    Input::Character('>')
                ),
                (expected.into(), (cursor + 1, cursor + 1))
            );
        }
        for (before, after) in [
            ("<img src=\"cat.png\"", ""),
            ("<div /", ""),
            ("<div", "</div>"),
            ("<!-- <div", ""),
            ("</body", ""),
            ("<div title=\"x", ""),
        ] {
            let cursor = before.chars().count();
            assert!(
                edit(
                    &format!("{before}{after}"),
                    Language::Html,
                    (cursor, cursor),
                    Input::Character('>')
                )
                .is_none()
            );
        }
    }

    #[test]
    fn js_callback_adds_a_semicolon_only_at_the_end_of_a_standalone_call() {
        for (before, after, ending) in [
            ("items.forEach(item => ", ")", "{});"),
            ("run(function () ", ")", "{});"),
            ("items.forEach(item => ", ");", "{});"),
            ("items.forEach(item => ", ").then(next)", "{}).then(next)"),
            ("const value = run(() => ", ")", "{})"),
            ("run(", ")", "{})"),
        ] {
            let cursor = before.chars().count();
            assert_eq!(
                replace(
                    &format!("{before}{after}"),
                    Language::JavaScript,
                    (cursor, cursor),
                    Input::Character('{')
                ),
                (format!("{before}{ending}"), (cursor + 1, cursor + 1))
            );
        }
    }

    #[test]
    fn editor_keyboard_input_type_through_and_backspace() {
        use eframe::egui::{Context, Pos2, RawInput, Rect, vec2};
        let ctx = Context::default();
        let mut editor = crate::Editor::new(&ctx, Vec::new());
        let mut frame = eframe::Frame::_new_kittest();
        editor.new_document(Language::JavaScript, "items.forEach(() => $0)");
        let mut send = |editor: &mut crate::Editor, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 570.0))),
                    events,
                    ..RawInput::default()
                },
                |ctx| eframe::App::update(editor, ctx, &mut frame),
            );
        };
        send(&mut editor, vec![]);
        send(&mut editor, vec![Event::Text("{".into())]);
        let doc = editor.current().unwrap();
        assert_eq!(doc.text, "items.forEach(() => {});");
        assert_eq!(&doc.text[doc.cursor..], "});");
        send(&mut editor, vec![Event::Text("[".into())]);
        assert_eq!(editor.current().unwrap().text, "items.forEach(() => {[]});");
        send(
            &mut editor,
            vec![Event::Key {
                key: Key::Backspace,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(editor.current().unwrap().text, "items.forEach(() => {});");
        for close in ["}", ")", ";"] {
            send(&mut editor, vec![Event::Text(close.into())]);
        }
        let doc = editor.current().unwrap();
        assert_eq!(doc.text, "items.forEach(() => {});");
        assert_eq!(doc.cursor, doc.text.len());
    }
}
