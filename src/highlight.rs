use crate::{
    Theme, extensions,
    language::Language,
    settings::{EditorSettings, Preferences},
};
use eframe::egui::{Color32, FontId, TextFormat, text::LayoutJob};
use std::collections::HashMap;
use syntect::{
    easy::HighlightLines,
    highlighting::{
        Color, Highlighter as SyntaxColors, StyleModifier, Theme as SyntaxTheme, ThemeItem,
        ThemeSet,
    },
    parsing::{Scope, SyntaxSet},
    util::LinesWithEndings,
};

pub struct Highlighter {
    syntaxes: SyntaxSet,
    themes: ThemeSet,
    theme: SyntaxTheme,
    grammars: HashMap<String, Vec<(Scope, regex::Regex)>>,
    ink: Color32,
    font: FontId,
    cache: Vec<(u64, u64, String, LayoutJob)>,
}

impl Highlighter {
    pub fn new() -> Self {
        let themes = ThemeSet::load_defaults();
        let theme = themes.themes["base16-ocean.dark"].clone();
        Self {
            syntaxes: SyntaxSet::load_defaults_newlines(),
            themes,
            theme,
            grammars: HashMap::new(),
            ink: Theme::DARK.ink,
            font: FontId::monospace(14.0),
            cache: Vec::with_capacity(2),
        }
    }

    pub fn configure(
        &mut self,
        colors: Theme,
        preferences: &Preferences,
        registry: &extensions::Registry,
    ) {
        self.ink = colors.ink;
        self.font = FontId::monospace(f32::from(preferences.editor.font_size));
        self.theme = self.themes.themes[if colors.dark {
            "base16-ocean.dark"
        } else {
            "InspiredGitHub"
        }]
        .clone();
        if let Some(theme) = registry.theme(&preferences.theme) {
            let [r, g, b, _] = colors.ink.to_array();
            self.theme.settings.foreground = Some(Color { r, g, b, a: 255 });
            let mut rules = Vec::new();
            for token in &theme.token_colors {
                let Some(color) = parse_color(&token.foreground) else {
                    continue;
                };
                let [r, g, b, a] = color.to_srgba_unmultiplied();
                if let Ok(scope) = token.scope.parse() {
                    rules.push(ThemeItem {
                        scope,
                        style: StyleModifier {
                            foreground: Some(Color { r, g, b, a }),
                            ..StyleModifier::default()
                        },
                    });
                }
            }
            if !rules.is_empty() {
                self.theme.scopes = rules;
            }
        } else if colors.dark {
            for (selector, [r, g, b]) in [
                (
                    "text.html entity.name.tag, text.xml entity.name.tag",
                    [131, 214, 173],
                ),
                (
                    "text.html entity.other.attribute-name, text.xml entity.other.attribute-name",
                    [181, 204, 238],
                ),
                (
                    "text.html string.quoted, text.xml string.quoted",
                    [146, 200, 222],
                ),
                (
                    "text.html punctuation.definition.tag, text.xml punctuation.definition.tag",
                    [138, 155, 165],
                ),
            ] {
                if let Ok(scope) = selector.parse() {
                    self.theme.scopes.push(ThemeItem {
                        scope,
                        style: StyleModifier {
                            foreground: Some(Color { r, g, b, a: 255 }),
                            ..Default::default()
                        },
                    });
                }
            }
        }
        self.grammars.clear();
        let mut remaining = 1024;
        for grammar in registry.enabled().flat_map(|extension| &extension.grammars) {
            if remaining == 0 {
                break;
            }
            let rules = self.grammars.entry(grammar.language.clone()).or_default();
            for pattern in grammar
                .patterns
                .iter()
                .take(90_usize.saturating_sub(rules.len()).min(remaining))
            {
                if let (Ok(scope), Ok(regex)) = (
                    pattern.scope.parse(),
                    regex::RegexBuilder::new(&pattern.pattern)
                        .size_limit(128 * 1024)
                        .build(),
                ) {
                    rules.push((scope, regex));
                    remaining -= 1;
                }
            }
        }
        self.cache.clear();
    }

    pub fn job(
        &mut self,
        id: u64,
        revision: u64,
        language: Language,
        mode_id: &str,
        text: &str,
        editor: EditorSettings,
    ) -> LayoutJob {
        let mut job = self.cached_job(id, revision, language, mode_id, text);
        let height = editor.row_height();
        job.first_row_min_height = height;
        for section in &mut job.sections {
            section.format.font_id.size = f32::from(editor.font_size);
            section.format.line_height = Some(height);
        }
        job
    }

    fn cached_job(
        &mut self,
        id: u64,
        revision: u64,
        language: Language,
        mode_id: &str,
        text: &str,
    ) -> LayoutJob {
        if let Some((_, _, _, job)) =
            self.cache
                .iter()
                .find(|(cached_id, cached_rev, mode, job)| {
                    (*cached_id, *cached_rev, mode.as_str()) == (id, revision, mode_id)
                        && job.text == text
                })
        {
            return job.clone();
        }
        let mut job = LayoutJob::default();
        if text.len() <= 256 * 1024
            && let Some(rules) = self.grammars.get(mode_id).filter(|rules| !rules.is_empty())
        {
            let theme = SyntaxColors::new(&self.theme);
            for line in LinesWithEndings::from(text) {
                let mut spans = Vec::new();
                if line.len() <= 8192 {
                    for (order, (scope, pattern)) in rules.iter().enumerate() {
                        spans.extend(
                            pattern
                                .find_iter(line)
                                .filter(|item| !item.is_empty())
                                .take(125)
                                .map(|item| (item.start(), order, item.end(), *scope)),
                        );
                    }
                }
                spans.sort_by_key(|&(start, order, _, _)| (start, order));
                let mut previous = 0;
                for (start, _, end, scope) in spans {
                    if start < previous {
                        continue;
                    }
                    self.append(&mut job, &line[previous..start], self.ink);
                    let color = theme.style_for_stack(&[scope]).foreground;
                    self.append(
                        &mut job,
                        &line[start..end],
                        Color32::from_rgb(color.r, color.g, color.b),
                    );
                    previous = end;
                }
                self.append(&mut job, &line[previous..], self.ink);
            }
        } else if language == Language::Text {
            self.append(&mut job, text, self.ink);
        } else {
            let syntax = self
                .syntaxes
                .find_syntax_by_extension(language.syntax_extension())
                .unwrap_or_else(|| self.syntaxes.find_syntax_plain_text());
            let mut highlighter = HighlightLines::new(syntax, &self.theme);
            for line in LinesWithEndings::from(text) {
                match highlighter.highlight_line(line, &self.syntaxes) {
                    Ok(parts) => {
                        for (style, part) in parts {
                            let color = style.foreground;
                            self.append(
                                &mut job,
                                part,
                                Color32::from_rgb(color.r, color.g, color.b),
                            );
                        }
                    }
                    Err(_) => self.append(&mut job, line, self.ink),
                }
            }
        }
        job.break_on_newline = true;
        self.cache.retain(|(previous, _, _, _)| *previous != id);
        if self.cache.len() == 2 {
            self.cache.remove(0);
        }
        self.cache
            .push((id, revision, mode_id.to_owned(), job.clone()));
        job
    }

    fn append(&self, job: &mut LayoutJob, text: &str, color: Color32) {
        if !text.is_empty() {
            job.append(text, 0.0, TextFormat::simple(self.font.clone(), color));
        }
    }
}

pub fn parse_color(value: &str) -> Option<Color32> {
    let value = value.strip_prefix('#')?;
    let bytes = value.as_bytes();
    let mut channels = [255; 4];
    match bytes.len() {
        3 | 4 => {
            for (i, &byte) in bytes.iter().enumerate() {
                channels[i] = (byte as char).to_digit(16)? as u8 * 17;
            }
        }
        6 | 8 => {
            for (i, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
                channels[i] = (pair[0] as char).to_digit(16)? as u8 * 16
                    + (pair[1] as char).to_digit(16)? as u8;
            }
        }
        _ => return None,
    }
    Some(Color32::from_rgba_unmultiplied(
        channels[0],
        channels[1],
        channels[2],
        channels[3],
    ))
}
