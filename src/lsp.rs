use crate::language::{Suggestion, lsp_byte, lsp_position, prefix};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use url::Url;

#[derive(Clone, Deserialize)]
pub struct ServerConfig {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default, rename = "initializationOptions")]
    initialization_options: Value,
}

pub fn config_path() -> PathBuf {
    crate::settings::directory().join("language-servers.json")
}

pub fn read_config() -> io::Result<HashMap<String, ServerConfig>> {
    let path = config_path();
    match fs::read_to_string(path) {
        Ok(data) => serde_json::from_str(&data).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(error) => Err(error),
    }
}

pub struct Query {
    pub request: u64,
    pub path: PathBuf,
    pub language_id: String,
    pub text: String,
    pub cursor: usize,
}

#[derive(Clone, Copy)]
pub enum Feature {
    Completion,
    Definition,
}

#[derive(Debug)]
pub struct Definition {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
}

enum Message {
    Request(Feature, Query),
    Close(PathBuf),
}

pub enum Event {
    Complete(u64, Vec<Suggestion>),
    Definition(u64, Option<Definition>),
    Failed(String),
}

pub struct Session {
    input: Sender<Message>,
    #[cfg(test)]
    worker: thread::JoinHandle<()>,
}

impl Session {
    pub fn start(
        config: ServerConfig,
        root: PathBuf,
        events: Sender<Event>,
        ctx: eframe::egui::Context,
    ) -> Self {
        let (input, queue) = mpsc::channel();
        let _worker = thread::spawn(move || {
            if let Err(error) = run(config, &root, queue, &events, &ctx) {
                let _ = events.send(Event::Failed(error.to_string()));
                ctx.request_repaint();
            }
        });
        Self {
            input,
            #[cfg(test)]
            worker: _worker,
        }
    }

    pub fn request(&self, feature: Feature, query: Query) -> bool {
        self.input.send(Message::Request(feature, query)).is_ok()
    }

    pub fn close(&self, path: PathBuf) {
        let _ = self.input.send(Message::Close(path));
    }
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run(
    config: ServerConfig,
    root: &Path,
    queue: Receiver<Message>,
    events: &Sender<Event>,
    ctx: &eframe::egui::Context,
) -> io::Result<()> {
    let mut command = Command::new(&config.command);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = Process(
        command
            .args(config.args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| io::Error::other(format!("{}: {error}", config.command)))?,
    );
    let mut writer = child.0.stdin.take().unwrap();
    let mut reader = BufReader::new(child.0.stdout.take().unwrap());
    let (incoming, replies) = mpsc::channel();
    thread::spawn(move || {
        while let Ok(value) = read_message(&mut reader) {
            if incoming.send(value).is_err() {
                break;
            }
        }
    });

    let root_uri = file_uri(root)?;
    send(
        &mut writer,
        json!({"id": 0, "method": "initialize", "params": {
            "processId": std::process::id(), "rootUri": root_uri,
            "workspaceFolders": [{"uri": root_uri, "name": root.file_name().unwrap_or_default().to_string_lossy()}],
            "initializationOptions": config.initialization_options,
            "capabilities": {"workspace": {"workspaceFolders": true}, "textDocument": {"completion": {"completionItem": {"snippetSupport": false}}}}
        }}),
    )?;
    let init = wait_response(&mut writer, &replies, 0, Duration::from_secs(20))?;
    if init.get("error").is_some() {
        return Err(io::Error::other(format!(
            "Initialization failed: {}",
            init["error"]["message"]
        )));
    }
    let sync = &init["result"]["capabilities"]["textDocumentSync"];
    let sync_kind = sync
        .as_u64()
        .or_else(|| sync["change"].as_u64())
        .unwrap_or(1);
    send(&mut writer, json!({"method": "initialized", "params": {}}))?;
    let initial_load = Instant::now() + Duration::from_secs(5);
    let mut docs = HashMap::<String, (i32, String)>::new();
    loop {
        while let Ok(value) = replies.try_recv() {
            service_request(&mut writer, &value)?;
        }
        let message = match queue.recv_timeout(Duration::from_millis(100)) {
            Ok(message) => message,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let (feature, query) = match message {
            Message::Request(feature, query) => (feature, query),
            Message::Close(path) => {
                let uri = file_uri(&path)?;
                if docs.remove(&uri).is_some() {
                    send(
                        &mut writer,
                        json!({"method": "textDocument/didClose", "params": {"textDocument": {"uri": uri}}}),
                    )?;
                }
                continue;
            }
        };
        let uri = file_uri(&query.path)?;
        if let Some((version, previous)) = docs.get_mut(&uri) {
            if sync_kind != 0 && previous != &query.text {
                *version += 1;
                let mut change = json!({"text": query.text});
                if sync_kind == 2 {
                    let (line, character) = lsp_position(previous, previous.len());
                    change["range"] = json!({"start": {"line": 0, "character": 0}, "end": {"line": line, "character": character}});
                }
                send(
                    &mut writer,
                    json!({"method": "textDocument/didChange", "params": {"textDocument": {"uri": uri, "version": version}, "contentChanges": [change]}}),
                )?;
                previous.clone_from(&query.text);
            }
        } else {
            send(
                &mut writer,
                json!({"method": "textDocument/didOpen", "params": {"textDocument": {"uri": uri, "languageId": query.language_id, "version": 1, "text": query.text}}}),
            )?;
            docs.insert(uri.clone(), (1, query.text.clone()));
        }
        let (line, character) = lsp_position(&query.text, query.cursor);
        let method = match feature {
            Feature::Completion => "textDocument/completion",
            Feature::Definition => "textDocument/definition",
        };
        let request = json!({"id": query.request, "method": method, "params": {
            "textDocument": {"uri": uri}, "position": {"line": line, "character": character}
        }});
        let answer = loop {
            send(&mut writer, request.clone())?;
            let answer =
                wait_response(&mut writer, &replies, query.request, Duration::from_secs(8))?;
            let cancelled = matches!(answer["error"]["code"].as_i64(), Some(-32802..=-32800));
            let waiting_for_index = matches!(feature, Feature::Definition)
                && (answer.get("result").is_some_and(Value::is_null)
                    || answer["result"].as_array().is_some_and(Vec::is_empty));
            if !(cancelled || waiting_for_index) || Instant::now() >= initial_load {
                break answer;
            }
            thread::sleep(Duration::from_millis(200));
        };
        let result = &answer["result"];
        let event = match feature {
            Feature::Completion => Event::Complete(
                query.request,
                parse_completions(result, &query.text, query.cursor),
            ),
            Feature::Definition => Event::Definition(query.request, parse_definition(result)),
        };
        let _ = events.send(event);
        ctx.request_repaint();
    }
    send(
        &mut writer,
        json!({"id": 0, "method": "shutdown", "params": null}),
    )?;
    let _ = wait_response(&mut writer, &replies, 0, Duration::from_millis(400));
    let _ = send(&mut writer, json!({"method": "exit"}));
    drop(writer);
    for _ in 0..20 {
        if child.0.try_wait()?.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    Ok(())
}

fn file_uri(path: &Path) -> io::Result<String> {
    Url::from_file_path(crate::display_path(path))
        .map(String::from)
        .map_err(|_| io::Error::other("Language server requires an absolute file path."))
}

fn parse_definition(result: &Value) -> Option<Definition> {
    let locate = |location: &Value| -> Option<Definition> {
        let uri = location
            .get("targetUri")
            .or_else(|| location.get("uri"))?
            .as_str()?;
        let path = Url::parse(uri).ok()?.to_file_path().ok()?;
        let start = &location
            .get("targetSelectionRange")
            .or_else(|| location.get("range"))?["start"];
        Some(Definition {
            path,
            line: start["line"].as_u64()? as usize,
            column: start["character"].as_u64()? as usize,
        })
    };
    if let Some(locations) = result.as_array() {
        locations.iter().find_map(locate)
    } else {
        locate(result)
    }
}

fn send(writer: &mut impl Write, mut value: Value) -> io::Result<()> {
    value["jsonrpc"] = json!("2.0");
    let data = serde_json::to_vec(&value)?;
    write!(writer, "Content-Length: {}\r\n\r\n", data.len())?;
    writer.write_all(&data)?;
    writer.flush()
}

fn read_message(reader: &mut impl BufRead) -> io::Result<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("Content-Length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let length = length
        .filter(|length| *length <= 16 * 1024 * 1024)
        .ok_or_else(|| io::Error::other("Invalid LSP message size."))?;
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    serde_json::from_slice(&body).map_err(io::Error::other)
}

fn service_request(writer: &mut impl Write, value: &Value) -> io::Result<()> {
    if let (Some(id), Some(method)) = (value.get("id"), value["method"].as_str()) {
        let response = match method {
            "workspace/configuration" => {
                let size = value["params"]["items"].as_array().map_or(0, Vec::len);
                json!({"id": id, "result": vec![Value::Null; size]})
            }
            "client/registerCapability"
            | "client/unregisterCapability"
            | "window/workDoneProgress/create" => json!({"id": id, "result": null}),
            _ => {
                json!({"id": id, "error": {"code": -32601, "message": "Unsupported client request"}})
            }
        };
        send(writer, response)?;
    }
    Ok(())
}

fn wait_response(
    writer: &mut impl Write,
    replies: &Receiver<Value>,
    id: u64,
    timeout: Duration,
) -> io::Result<Value> {
    let until = Instant::now() + timeout;
    loop {
        let response = replies
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .map_err(|error| io::Error::other(format!("Language server response: {error}")))?;
        if response["id"].as_u64() == Some(id) && response.get("method").is_none() {
            return Ok(response);
        }
        service_request(writer, &response)?;
    }
}

fn parse_completions(result: &Value, text: &str, cursor: usize) -> Vec<Suggestion> {
    let Some(items) = result.as_array().or_else(|| result["items"].as_array()) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let position = |p: &Value| {
        lsp_byte(
            text,
            p["line"].as_u64()? as usize,
            p["character"].as_u64()? as usize,
        )
    };
    items
        .iter()
        .filter_map(|item| {
            if item["insertTextFormat"].as_u64() == Some(2) {
                return None;
            }
            let label = item["label"].as_str()?;
            if !seen.insert(label) {
                return None;
            }
            let edit = &item["textEdit"];
            let edit_range = edit.get("range").or_else(|| edit.get("replace"));
            let range = match edit_range {
                Some(range) => position(&range["start"])?..position(&range["end"])?,
                None => prefix(text, cursor),
            };
            if range.start > range.end {
                return None;
            }
            let insert = edit["newText"]
                .as_str()
                .or_else(|| item["insertText"].as_str())
                .unwrap_or(label);
            let mut additional_edits = Vec::new();
            if let Some(edits) = item["additionalTextEdits"].as_array() {
                for edit in edits {
                    let start = position(&edit["range"]["start"])?;
                    let end = position(&edit["range"]["end"])?;
                    let insert = edit["newText"].as_str()?;
                    if start > end {
                        return None;
                    }
                    additional_edits.push((start..end, insert.into()));
                }
            }
            Some(Suggestion {
                label: label.into(),
                insert: insert.into(),
                detail: "Language server",
                range,
                additional_edits,
            })
        })
        .take(40)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires rust-analyzer and rust-src installed"]
    fn rust_analyzer_returns_project_member_completion() {
        let project = tempfile::tempdir().unwrap();
        let src = project.path().join("src");
        fs::create_dir(&src).unwrap();
        fs::write(
            project.path().join("Cargo.toml"),
            "[package]\nname = \"completion-smoke\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        let path = src.join("main.rs");
        let text = "struct Example { custom_member: u8 }\nfn main() { let item = Example { custom_member: 1 }; item.custom_m }\n";
        let cursor = text.find("item.custom_m").unwrap() + "item.custom_m".len();
        fs::write(&path, text).unwrap();
        let (events, results) = mpsc::channel();
        let server = Session::start(
            ServerConfig {
                command: "rust-analyzer".into(),
                args: Vec::new(),
                initialization_options: json!({"checkOnSave": false, "cargo": {"buildScripts": {"enable": false}}}),
            },
            project.path().to_owned(),
            events,
            eframe::egui::Context::default(),
        );
        let mut seen = Vec::new();
        for request in 1..=60 {
            assert!(server.request(
                Feature::Completion,
                Query {
                    request,
                    path: path.clone(),
                    language_id: "rust".into(),
                    text: text.to_owned(),
                    cursor
                }
            ));
            match results.recv_timeout(Duration::from_secs(25)).unwrap() {
                Event::Complete(_, items) => {
                    if items
                        .iter()
                        .any(|item| item.label == "custom_member" && item.insert == "custom_member")
                    {
                        let definition_at = text.rfind("Example").unwrap();
                        assert!(server.request(
                            Feature::Definition,
                            Query {
                                request: 100,
                                path: path.clone(),
                                language_id: "rust".into(),
                                text: text.to_owned(),
                                cursor: definition_at
                            }
                        ));
                        let Event::Definition(100, Some(definition)) =
                            results.recv_timeout(Duration::from_secs(10)).unwrap()
                        else {
                            panic!("Expected definition of Example");
                        };
                        assert_eq!(definition.path, path);
                        assert_eq!((definition.line, definition.column), (0, 7));
                        drop(server.input);
                        server.worker.join().unwrap();
                        return;
                    }
                    seen = items.into_iter().map(|item| item.label).collect();
                }
                Event::Failed(error) => panic!("{error}"),
                Event::Definition(..) => panic!("Expected completion response"),
            }
            thread::sleep(Duration::from_millis(350));
        }
        panic!("Project member completion missing: {seen:?}");
    }
}
