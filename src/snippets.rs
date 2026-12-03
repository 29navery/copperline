use std::{collections::BTreeMap, ops::Range};

#[derive(Default)]
pub struct Context<'a> {
    pub filename: &'a str,
    pub filepath: &'a str,
    pub selected_text: &'a str,
    pub current_line: &'a str,
    pub line: usize,
}

pub struct Expansion {
    pub text: String,
    pub stops: Vec<Range<usize>>,
}

pub fn expand(source: &str, context: Context<'_>) -> Expansion {
    let mut parser = Parser {
        source,
        at: 0,
        context,
        output: String::new(),
        length: 0,
        stops: BTreeMap::new(),
    };
    parser.parse(false, 0);
    let mut stops: Vec<_> = parser
        .stops
        .iter()
        .filter(|(index, _)| **index > 0)
        .map(|(_, range)| range.clone())
        .collect();
    stops.push(
        parser
            .stops
            .remove(&0)
            .unwrap_or(parser.length..parser.length),
    );
    Expansion {
        text: parser.output,
        stops,
    }
}

struct Parser<'a> {
    source: &'a str,
    at: usize,
    context: Context<'a>,
    output: String,
    length: usize,
    stops: BTreeMap<usize, Range<usize>>,
}

impl Parser<'_> {
    fn parse(&mut self, nested: bool, depth: u8) {
        if depth >= 20 {
            return;
        }
        while let Some(ch) = self.current() {
            if ch == '}' && nested {
                self.next();
                return;
            }
            if ch == '\\' {
                self.next();
                if self
                    .current()
                    .is_some_and(|next| matches!(next, '$' | '}' | '\\'))
                {
                    self.append_next();
                } else {
                    self.push("\\");
                }
            } else if ch == '$' {
                self.next();
                if !self.placeholder(depth) {
                    self.push("$");
                }
            } else {
                self.append_next();
            }
        }
    }

    fn placeholder(&mut self, depth: u8) -> bool {
        let start = self.at;
        let braced = self.current() == Some('{');
        if braced {
            self.next();
        }
        let key_at = self.at;
        let numeric = self.current().is_some_and(|ch| ch.is_ascii_digit());
        while self.current().is_some_and(|ch| {
            if numeric {
                ch.is_ascii_digit()
            } else {
                ch.is_ascii_alphanumeric() || ch == '_'
            }
        }) {
            self.next();
        }
        if self.at == key_at {
            self.at = start;
            return false;
        }
        let key = &self.source[key_at..self.at];
        let index = numeric.then(|| key.parse::<usize>().ok()).flatten();
        let mut default = false;
        let mut choice = false;
        if braced {
            match self.current() {
                Some('}') => {
                    self.next();
                }
                Some(':') if depth < 19 => {
                    self.next();
                    default = true;
                }
                Some('|') if index.is_some() => {
                    self.next();
                    choice = true;
                }
                _ => {
                    self.at = start;
                    return false;
                }
            }
        }
        let begin = self.length;
        if let Some(index) = index {
            if default {
                self.parse(true, depth + 1);
            } else if choice {
                self.first_choice();
            } else if let Some(previous) = self.stops.get(&index) {
                let from = crate::language::byte_at(&self.output, previous.start);
                let to = crate::language::byte_at(&self.output, previous.end);
                let value = self.output[from..to].to_owned();
                self.push(&value);
            }
            self.stops.entry(index).or_insert(begin..self.length);
        } else {
            let value = match key {
                "TM_FILENAME" => self.context.filename.to_owned(),
                "TM_FILENAME_BASE" => self
                    .context
                    .filename
                    .rsplit_once('.')
                    .map_or(self.context.filename, |(name, _)| name)
                    .to_owned(),
                "TM_FILEPATH" => self.context.filepath.to_owned(),
                "TM_SELECTED_TEXT" => self.context.selected_text.to_owned(),
                "TM_CURRENT_LINE" => self.context.current_line.to_owned(),
                "TM_LINE_INDEX" => self.context.line.to_string(),
                "TM_LINE_NUMBER" => (self.context.line + 1).to_string(),
                _ => String::new(),
            };
            if default && value.is_empty() {
                self.parse(true, depth + 1);
            } else {
                if default {
                    self.skip_default();
                }
                self.push(&value);
            }
        }
        true
    }

    fn skip_default(&mut self) {
        let mut nesting = 1;
        while let Some(next) = self.next() {
            match next {
                '\\' => {
                    self.next();
                }
                '{' => nesting += 1,
                '}' => {
                    nesting -= 1;
                    if nesting == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }

    fn first_choice(&mut self) {
        let mut first = true;
        while let Some(next) = self.next() {
            if next == '|' && self.current() == Some('}') {
                self.next();
                return;
            }
            if next == ',' {
                first = false;
            } else if next == '\\' {
                if let Some(next) = self.next()
                    && first
                {
                    self.push(&next.to_string());
                }
            } else if first {
                self.push(&next.to_string());
            }
        }
    }

    fn current(&self) -> Option<char> {
        self.source[self.at..].chars().next()
    }
    fn next(&mut self) -> Option<char> {
        let ch = self.current()?;
        self.at += ch.len_utf8();
        Some(ch)
    }
    fn push(&mut self, text: &str) {
        self.output.push_str(text);
        self.length += text.chars().count();
    }
    fn append_next(&mut self) {
        let before = self.at;
        if self.next().is_some() {
            self.push(&self.source[before..self.at]);
        }
    }
}

pub struct Session {
    pub document: u64,
    pub stops: Vec<Range<usize>>,
    pub index: usize,
    pub snapshot: Vec<char>,
}

impl Session {
    pub fn apply_edit(&mut self, text: &str) -> bool {
        let new: Vec<_> = text.chars().collect();
        let prefix = self
            .snapshot
            .iter()
            .zip(&new)
            .take_while(|(left, right)| left == right)
            .count();
        let suffix = self.snapshot[prefix..]
            .iter()
            .rev()
            .zip(new[prefix..].iter().rev())
            .take_while(|(left, right)| left == right)
            .count();
        let old_end = self.snapshot.len() - suffix;
        let new_end = new.len() - suffix;
        let active = &self.stops[self.index];
        if prefix < active.start || old_end > active.end {
            return false;
        }
        let delta = new_end as isize - old_end as isize;
        for (index, stop) in self.stops.iter_mut().enumerate() {
            if index == self.index {
                stop.end = stop.end.saturating_add_signed(delta);
            } else if stop.start >= old_end {
                stop.start = stop.start.saturating_add_signed(delta);
                stop.end = stop.end.saturating_add_signed(delta);
            }
        }
        self.snapshot = new;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standard_tab_stops_choices_and_variables_expand() {
        let result = expand(
            "${2:λ} ${1|hello,world|} ${TM_FILENAME} $0",
            Context {
                filename: "demo.rs",
                ..Context::default()
            },
        );
        assert_eq!(result.text, "λ hello demo.rs ");
        assert_eq!(result.stops, vec![2..7, 0..1, 16..16]);
    }
}
