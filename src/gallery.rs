use crate::extensions;
use serde::Deserialize;
use std::{
    io::{self, Read, Seek, SeekFrom},
    time::Duration,
};
use url::Url;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub namespace: String,
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    pub version: String,
    #[serde(default)]
    files: Files,
}

#[derive(Clone, Default, Deserialize)]
struct Files {
    download: Option<String>,
}

#[derive(Deserialize)]
struct Results {
    extensions: Vec<Entry>,
}

impl Entry {
    pub fn title(&self) -> &str {
        if self.display_name.is_empty() {
            &self.name
        } else {
            &self.display_name
        }
    }
    pub fn id(&self) -> String {
        format!("{}.{}", self.namespace, self.name).to_ascii_lowercase()
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(22)))
        .https_only(true)
        .max_redirects(4)
        .build()
        .into()
}

pub fn search(query: &str) -> io::Result<Vec<Entry>> {
    let mut url = Url::parse("https://open-vsx.org/api/-/search").unwrap();
    url.query_pairs_mut()
        .append_pair("query", query)
        .append_pair("size", "24");
    let mut reply = agent()
        .get(url.as_str())
        .header("Accept", "application/json")
        .call()
        .map_err(io::Error::other)?;
    let mut bytes = Vec::new();
    reply
        .body_mut()
        .as_reader()
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err(io::Error::other("Open VSX returned too much data."));
    }
    let data: Results = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    Ok(data
        .extensions
        .into_iter()
        .filter(|entry| entry.files.download.is_some())
        .take(24)
        .collect())
}

pub fn download(entry: &Entry) -> io::Result<extensions::Extension> {
    let url = Url::parse(
        entry
            .files
            .download
            .as_deref()
            .ok_or_else(|| io::Error::other("This extension has no download."))?,
    )
    .map_err(io::Error::other)?;
    if url.scheme() != "https"
        || url.host_str() != Some("open-vsx.org")
        || !url.path().starts_with("/api/")
        || !url.path().ends_with(".vsix")
    {
        return Err(io::Error::other(
            "Open VSX returned an invalid package address.",
        ));
    }
    let mut reply = agent().get(url.as_str()).call().map_err(io::Error::other)?;
    let max = extensions::MAX_PACKAGE_BYTES;
    let mut archive = tempfile::tempfile()?;
    let size = io::copy(
        &mut reply.body_mut().as_reader().take(max + 1),
        &mut archive,
    )?;
    if size > max {
        return Err(io::Error::other(
            "Extension packages must be 96 MiB or smaller.",
        ));
    }
    archive.seek(SeekFrom::Start(0))?;
    let extension = extensions::load_vsix(archive)?;
    if extension.id != entry.id() {
        return Err(io::Error::other(
            "The package identity differs from the selected Open VSX entry.",
        ));
    }
    Ok(extension)
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "requires internet access to Open VSX"]
    fn published_snippets_and_theme_packages_import() {
        let snippets = super::search("JavaScriptSnippets")
            .unwrap()
            .into_iter()
            .find(|entry| entry.id() == "xabikos.javascriptsnippets")
            .unwrap();
        let snippets = super::download(&snippets).unwrap();
        assert!(
            snippets
                .snippets
                .iter()
                .any(|snippet| snippet.prefix == "imp"
                    && snippet.languages.contains(&"javascript".into()))
        );
        let theme = super::search("One Dark Pro")
            .unwrap()
            .into_iter()
            .find(|entry| entry.id() == "zhuangtongfa.material-theme")
            .unwrap();
        let theme = super::download(&theme).unwrap();
        assert!(
            theme
                .themes
                .iter()
                .any(|theme| theme.colors.contains_key("editor.background")
                    && !theme.token_colors.is_empty())
        );
    }
}
