use std::{
    collections::HashMap,
    fs, io,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::SystemTime,
};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};
use url::Url;

const REVISION: &str = "/__copperline_preview_revision__";
const RELOAD: &str = r#";const watch=async()=>{try{const r=await fetch('/__copperline_preview_revision__',{cache:'no-store'});if(!r.ok)return;if(version!==await r.text()){location.reload();return}}catch{}setTimeout(watch,450)};watch()})();</script>"#;

#[derive(Default)]
struct State {
    root: PathBuf,
    buffers: HashMap<PathBuf, String>,
    watched: HashMap<PathBuf, Option<(SystemTime, u64)>>,
    revision: u64,
}

pub struct Preview {
    server: Arc<Server>,
    state: Arc<Mutex<State>>,
    origin: String,
    secret: String,
    pub entry: PathBuf,
}

impl Preview {
    pub fn new(root: &Path, entry: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let entry = entry.canonicalize()?;
        if !entry.starts_with(&root)
            || !entry.is_file()
            || mime(&entry) != Some("text/html; charset=utf-8")
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Choose a saved HTML file inside the workspace.",
            ));
        }
        let server = Arc::new(Server::http("127.0.0.1:0").map_err(io::Error::other)?);
        let address = server.server_addr().to_string();
        let origin = format!("http://{address}");
        let mut entropy = [0u8; 24];
        getrandom::fill(&mut entropy).map_err(|error| io::Error::other(error.to_string()))?;
        let secret: String = entropy.iter().map(|byte| format!("{byte:02x}")).collect();
        let state = Arc::new(Mutex::new(State {
            root,
            ..State::default()
        }));
        {
            let (server, state, origin, secret) = (
                server.clone(),
                state.clone(),
                origin.clone(),
                secret.clone(),
            );
            thread::spawn(move || {
                while let Ok(request) = server.recv() {
                    let reply = handle(&request, &state, &origin, &address, &secret);
                    let _ = request.respond(reply);
                }
            });
        }
        Ok(Self {
            server,
            state,
            origin,
            secret,
            entry,
        })
    }

    pub fn url(&self) -> String {
        let state = self.state.lock().unwrap();
        let mut url = Url::parse(&self.origin).unwrap();
        {
            let mut segments = url.path_segments_mut().unwrap();
            segments.pop_if_empty();
            for component in self.entry.strip_prefix(&state.root).unwrap().components() {
                segments.push(&component.as_os_str().to_string_lossy());
            }
        }
        url.query_pairs_mut()
            .append_pair("__copperline_key", &self.secret);
        url.into()
    }

    pub fn update(&self, paths: impl IntoIterator<Item = (PathBuf, String)>) {
        let mut state = self.state.lock().unwrap();
        let updated = paths
            .into_iter()
            .filter(|(path, _)| path.starts_with(&state.root))
            .collect();
        if state.buffers != updated {
            state.buffers = updated;
            state.revision = state.revision.wrapping_add(1);
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.server.unblock();
    }
}

type Reply = Response<io::Cursor<Vec<u8>>>;

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).unwrap()
}

fn response(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Reply {
    Response::from_data(body)
        .with_status_code(StatusCode(status))
        .with_header(header("Content-Type", content_type))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("Referrer-Policy", "no-referrer"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
}

fn handle(
    request: &Request,
    shared: &Mutex<State>,
    origin: &str,
    address: &str,
    secret: &str,
) -> Reply {
    let plain = "text/plain; charset=utf-8";
    let get_header = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|header| header.field.equiv(name))
            .map(|header| header.value.as_str())
    };
    if get_header("Host") != Some(address)
        || !matches!(request.method(), Method::Get | Method::Head)
    {
        return response(403, plain, "Preview request rejected.");
    }
    if !request.url().starts_with('/')
        || request.url().starts_with("//")
        || request.url().contains('\\')
    {
        return response(400, plain, "Invalid path.");
    }
    let Ok(url) = Url::parse(&format!("{origin}{}", request.url())) else {
        return response(400, plain, "Invalid path.");
    };
    let cookie = format!("copperline_{}={secret}", &secret[..12]);
    if url
        .query_pairs()
        .any(|(key, value)| key == "__copperline_key" && value == secret)
    {
        return response(303, plain, "Opening preview…")
            .with_header(header("Location", &format!("{origin}{}", url.path())))
            .with_header(header(
                "Set-Cookie",
                &format!("{cookie}; Path=/; HttpOnly; SameSite=Strict"),
            ));
    }
    if !get_header("Cookie").is_some_and(|value| value.split(';').any(|part| part.trim() == cookie))
    {
        return response(403, plain, "Open this preview from Copperline.");
    }
    let mut state = shared.lock().unwrap();
    if url.path() == REVISION {
        let mut changed = false;
        for (path, previous) in &mut state.watched {
            let current = signature(path);
            changed |= *previous != current;
            *previous = current;
        }
        if changed {
            state.revision = state.revision.wrapping_add(1);
        }
        return response(200, plain, state.revision.to_string());
    }
    let Some(path) = resolve(&state.root, &url) else {
        return response(404, plain, "File unavailable.");
    };
    let Some(kind) = mime(&path) else {
        return response(404, plain, "File unavailable.");
    };
    state.watched.insert(path.clone(), signature(&path));
    let bytes = match state.buffers.get(&path) {
        Some(source) => source.as_bytes().to_vec(),
        None => match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(_) => return response(404, plain, "File unavailable."),
        },
    };
    if kind.starts_with("text/html") {
        let source = String::from_utf8_lossy(&bytes);
        let closing_body = source
            .to_ascii_lowercase()
            .rfind("</body>")
            .unwrap_or(source.len());
        return response(
            200,
            kind,
            format!(
                "{}<script>(()=>{{const version='{}'{RELOAD}{}",
                &source[..closing_body],
                state.revision,
                &source[closing_body..]
            ),
        );
    }
    response(200, kind, bytes)
}

fn resolve(root: &Path, url: &Url) -> Option<PathBuf> {
    let mut path = root.to_owned();
    for segment in url.path_segments()?.filter(|segment| !segment.is_empty()) {
        let segment = percent_decode(segment)?;
        if segment.starts_with('.')
            || segment.contains(['/', '\\', ':', '\0'])
            || !matches!(
                Path::new(&segment).components().next(),
                Some(Component::Normal(_))
            )
        {
            return None;
        }
        path.push(segment);
    }
    if path.is_dir() {
        path.push("index.html");
    }
    let canonical = path.canonicalize().ok()?;
    (canonical.starts_with(root) && canonical.is_file()).then_some(canonical)
}

fn percent_decode(segment: &str) -> Option<String> {
    let mut output = Vec::with_capacity(segment.len());
    let mut bytes = segment.bytes();
    while let Some(byte) = bytes.next() {
        output.push(if byte == b'%' {
            let high = (bytes.next()? as char).to_digit(16)?;
            let low = (bytes.next()? as char).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        });
    }
    String::from_utf8(output).ok()
}

fn signature(path: &Path) -> Option<(SystemTime, u64)> {
    let info = fs::metadata(path).ok()?;
    Some((info.modified().ok()?, info.len()))
}

fn mime(path: &Path) -> Option<&'static str> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "html" | "htm" => "text/html; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "js" | "mjs" => "text/javascript; charset=utf-8",
            "json" | "map" => "application/json",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "svg" => "image/svg+xml",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "ico" => "image/x-icon",
            "avif" => "image/avif",
            "woff2" => "font/woff2",
            "woff" => "font/woff",
            "ttf" => "font/ttf",
            "otf" => "font/otf",
            "mp3" => "audio/mpeg",
            "ogg" => "audio/ogg",
            "mp4" => "video/mp4",
            "webm" => "video/webm",
            "wasm" => "application/wasm",
            "txt" => "text/plain; charset=utf-8",
            _ => return None,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpStream,
        time::Duration,
    };

    fn get(address: &str, path: &str, cookie: &str) -> String {
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        write!(stream, "GET {path} HTTP/1.0\r\nHost: {address}\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n").unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    #[test]
    fn preview_serves_linked_assets_and_reloads_unsaved_edits() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        let entry = dir.join("hello world.html");
        let css = dir.join("style.css");
        fs::write(
            &entry,
            "<!doctype html><link rel=stylesheet href=/style.css><p>original</p>",
        )
        .unwrap();
        fs::write(&css, "body { color: red; }").unwrap();
        let preview = Preview::new(&dir, &entry).unwrap();
        let address = preview.server.server_addr().to_string();
        let url = Url::parse(&preview.url()).unwrap();
        assert_eq!(url.path(), "/hello%20world.html");
        assert!(get(&address, url.path(), "").starts_with("HTTP/1.0 403"));
        let redirect = get(
            &address,
            &format!("{}?{}", url.path(), url.query().unwrap()),
            "",
        );
        assert!(redirect.starts_with("HTTP/1.0 303"));
        let cookie = redirect
            .lines()
            .find_map(|line| line.strip_prefix("Set-Cookie: "))
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        let html = get(&address, url.path(), cookie);
        assert!(html.contains("<p>original</p>"));
        assert!(html.contains(REVISION));
        assert!(get(&address, "/style.css", cookie).ends_with("body { color: red; }"));
        assert!(get(&address, REVISION, cookie).ends_with('0'));
        preview.update([(css, "body { color: blue; }".into())]);
        assert!(get(&address, REVISION, cookie).ends_with('1'));
        assert!(get(&address, "/style.css", cookie).ends_with("body { color: blue; }"));
    }
}
