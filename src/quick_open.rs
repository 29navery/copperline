use std::path::{Path, PathBuf};

pub struct Switcher {
    pub query: String,
    pub selected: usize,
    pub focus: bool,
}

impl Switcher {
    pub fn new(prefix: &str) -> Self {
        Self {
            query: prefix.to_owned(),
            selected: 0,
            focus: true,
        }
    }
}

pub fn index(root: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = crate::workspace::entries(&dir) else {
            continue;
        };
        for entry in entries {
            if entry.directory {
                if !matches!(
                    entry.name.as_str(),
                    ".git" | "node_modules" | "target" | ".venv" | "dist" | "build" | "vendor"
                ) {
                    dirs.push(entry.path);
                }
            } else {
                result.push(entry.path);
                if result.len() == 25_000 {
                    return result;
                }
            }
        }
    }
    result
}

pub fn score(candidate: &str, query: &str) -> Option<usize> {
    if query.is_empty() {
        return Some(1);
    }
    let candidate = candidate.to_lowercase();
    let name = candidate.rsplit(['/', '\\']).next().unwrap_or(&candidate);
    if name == query {
        return Some(4_000);
    }
    if name.starts_with(query) {
        return Some(3_000_usize.saturating_sub(name.len().min(500)));
    }
    if let Some(position) = name.find(query) {
        return Some(2_000_usize.saturating_sub(position.min(500)));
    }
    if let Some(position) = candidate.find(query) {
        return Some(1_000_usize.saturating_sub(position.min(750)));
    }
    let mut remaining = candidate.chars().enumerate();
    let mut last = 0;
    let mut gaps = 0;
    for c in query.chars() {
        let (position, _) = remaining.find(|&(_, candidate)| candidate == c)?;
        gaps += (position - last).min(30);
        last = position + 1;
    }
    Some(200_usize.saturating_sub(gaps.min(190)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_matches_beat_path_and_fuzzy_matches() {
        assert!(
            score("src/main.rs", "main").unwrap() > score("src/main/button.rs", "main").unwrap()
        );
        assert!(score("src/menu-item.rs", "mni").is_some());
        assert!(score("src/menu-item.rs", "toolbar").is_none());
    }
}
