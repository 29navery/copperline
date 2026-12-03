use eframe::egui::*;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread,
};

pub struct Terminal {
    writer: mpsc::Sender<Vec<u8>>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    parser: Arc<Mutex<vt100::Parser>>,
    size: (u16, u16),
    pub id: u64,
    pub title: String,
    pub exit: Option<String>,
}

impl Terminal {
    pub fn open(id: u64, root: &Path, ctx: &Context) -> Result<Self, String> {
        #[cfg(windows)]
        let (title, mut command) = {
            let mut command = powershell()?;
            command.arg("-NoLogo");
            ("PowerShell".to_owned(), command)
        };
        #[cfg(not(windows))]
        let (title, mut command) = {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
            let title = Path::new(&shell)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            (title, CommandBuilder::new(shell))
        };
        command.cwd(root);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        Self::spawn(id, title, command, ctx)
    }

    fn spawn(
        id: u64,
        title: String,
        command: CommandBuilder,
        ctx: &Context,
    ) -> Result<Self, String> {
        let size = (24, 100);
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: size.0,
                cols: size.1,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| error.to_string())?;
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| error.to_string())?;
        let mut input = pair
            .master
            .take_writer()
            .map_err(|error| error.to_string())?;
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| error.to_string())?;
        drop(pair.slave);
        let parser = Arc::new(Mutex::new(vt100::Parser::new(size.0, size.1, 3000)));
        let screen = parser.clone();
        let ctx = ctx.clone();
        let (writer, queued) = mpsc::channel::<Vec<u8>>();
        let responses = writer.clone();
        thread::spawn(move || {
            let mut bytes = [0; 8192];
            let mut query = CursorQuery::default();
            while let Ok(count) = reader.read(&mut bytes) {
                if count == 0 {
                    break;
                }
                let mut screen = screen.lock().unwrap();
                let mut start = 0;
                for (index, &byte) in bytes[..count].iter().enumerate() {
                    if let Some(private) = query.feed(byte) {
                        screen.process(&bytes[start..=index]);
                        let (row, column) = screen.screen().cursor_position();
                        let prefix = if private { "?" } else { "" };
                        let _ = responses
                            .send(format!("\x1b[{prefix}{};{}R", row + 1, column + 1).into_bytes());
                        start = index + 1;
                    }
                }
                screen.process(&bytes[start..count]);
                ctx.request_repaint();
            }
            ctx.request_repaint();
        });
        thread::spawn(move || {
            for bytes in queued {
                if input
                    .write_all(&bytes)
                    .and_then(|()| input.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            writer,
            master: pair.master,
            child,
            parser,
            size,
            id,
            title,
            exit: None,
        })
    }

    pub fn poll(&mut self) {
        if self.exit.is_some() {
            return;
        }
        self.exit = match self.child.try_wait() {
            Ok(status) => status.map(|status| status.to_string()),
            Err(error) => Some(error.to_string()),
        };
    }

    pub fn copy_visible(&self, ctx: &Context) {
        ctx.copy_text(self.parser.lock().unwrap().screen().contents());
    }

    pub fn show(&mut self, ui: &mut Ui, focus_terminal: bool, theme: super::Theme) {
        let font = FontId::monospace(13.0);
        let cell_width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, 'M'));
        let row_height = ui.fonts_mut(|fonts| fonts.row_height(&font)).ceil() + 2.0;
        let (rect, _) =
            ui.allocate_exact_size(ui.available_size().max(vec2(10.0, 10.0)), Sense::hover());
        let response = ui.interact(rect, Id::new(("terminal", self.id)), Sense::click());
        if response.clicked() || focus_terminal {
            response.request_focus();
        }
        if response.has_focus() {
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    response.id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }
        let view = rect.shrink2(vec2(8.0, 5.0));
        let size = (
            (view.height() / row_height).floor().clamp(2.0, 200.0) as u16,
            (view.width() / cell_width).floor().clamp(4.0, 350.0) as u16,
        );
        if size != self.size
            && self
                .master
                .resize(PtySize {
                    rows: size.0,
                    cols: size.1,
                    pixel_width: 0,
                    pixel_height: 0,
                })
                .is_ok()
        {
            self.parser.lock().unwrap().set_size(size.0, size.1);
            self.size = size;
        }
        let mut terminal = self.parser.lock().unwrap();
        if response.hovered() {
            let delta = ui.input(|input| input.raw_scroll_delta.y);
            if delta != 0.0 {
                let amount = (delta / row_height).abs().ceil() as usize;
                let old = terminal.screen().scrollback();
                terminal.set_scrollback(if delta > 0.0 {
                    old.saturating_add(amount)
                } else {
                    old.saturating_sub(amount)
                });
            }
        }
        if response.has_focus() && self.exit.is_none() {
            let (events, shift) = ui.input(|input| (input.events.clone(), input.modifiers.shift));
            let bytes = key_input(&events, terminal.screen(), shift, ui.ctx());
            if !bytes.is_empty() {
                terminal.set_scrollback(0);
                let _ = self.writer.send(bytes);
            }
        }
        let screen = terminal.screen();
        let painter = ui.painter_at(rect);
        let background = if theme.dark {
            Color32::from_rgb(18, 22, 27)
        } else {
            theme.paper
        };
        painter.rect_filled(rect, 4.0, background);
        for row in 0..self.size.0 {
            for column in 0..self.size.1 {
                let Some(cell) = screen.cell(row, column) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let p =
                    view.min + vec2(f32::from(column) * cell_width, f32::from(row) * row_height);
                let mut foreground = color(cell.fgcolor(), theme.ink);
                let mut cell_background = color(cell.bgcolor(), background);
                if cell.inverse() {
                    std::mem::swap(&mut foreground, &mut cell_background);
                }
                if cell_background != background {
                    let width = if cell.is_wide() {
                        cell_width * 2.0
                    } else {
                        cell_width
                    };
                    painter.rect_filled(
                        Rect::from_min_size(p, vec2(width, row_height)),
                        0.0,
                        cell_background,
                    );
                }
                if cell.has_contents() {
                    painter.text(
                        p + vec2(0.0, 1.0),
                        Align2::LEFT_TOP,
                        cell.contents(),
                        font.clone(),
                        foreground,
                    );
                }
                if cell.underline() {
                    let line = p + vec2(0.0, row_height - 2.0);
                    painter.line_segment(
                        [line, line + vec2(cell_width, 0.0)],
                        Stroke::new(1.0_f32, foreground),
                    );
                }
            }
        }
        if response.has_focus()
            && !screen.hide_cursor()
            && screen.scrollback() == 0
            && self.exit.is_none()
        {
            let (row, col) = screen.cursor_position();
            let p = view.min + vec2(f32::from(col) * cell_width, f32::from(row) * row_height);
            painter.rect_filled(
                Rect::from_min_size(p, vec2(2.0, row_height - 1.0)),
                0.0,
                theme.accent,
            );
        }
        response
            .widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, "Interactive terminal"));
    }
}

#[derive(Default)]
struct CursorQuery {
    state: u8,
    private: bool,
}

impl CursorQuery {
    // Windows ConPTY asks for the host cursor position during startup.
    fn feed(&mut self, byte: u8) -> Option<bool> {
        self.state = match (self.state, byte) {
            (_, b'\x1b') => {
                self.private = false;
                1
            }
            (1, b'[') => 2,
            (2, b'?') => {
                self.private = true;
                3
            }
            (2 | 3, b'6') => 4,
            (4, b'n') => {
                self.state = 0;
                return Some(self.private);
            }
            _ => 0,
        };
        None
    }
}

#[cfg(windows)]
fn powershell() -> Result<CommandBuilder, String> {
    let system = std::env::var_os("SystemRoot").ok_or("Could not locate Windows PowerShell.")?;
    let program = Path::new(&system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    Ok(CommandBuilder::new(program))
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if self.exit.is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.try_wait();
    }
}

fn key_input(events: &[Event], screen: &vt100::Screen, shift: bool, ctx: &Context) -> Vec<u8> {
    let mut bytes = Vec::new();
    for event in events {
        match event {
            Event::Text(text) | Event::Ime(ImeEvent::Commit(text)) => {
                bytes.extend_from_slice(text.as_bytes())
            }
            Event::Paste(text) => {
                if screen.bracketed_paste() {
                    bytes.extend_from_slice(b"\x1b[200~");
                }
                for byte in text.bytes() {
                    bytes.push(if byte == b'\n' { b'\r' } else { byte });
                }
                if screen.bracketed_paste() {
                    bytes.extend_from_slice(b"\x1b[201~");
                }
            }
            Event::Copy if shift => ctx.copy_text(screen.contents()),
            Event::Copy => bytes.push(3),
            Event::Cut => bytes.push(24),
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if modifiers.ctrl
                    && !modifiers.alt
                    && let Some(letter) =
                        key.name().bytes().next().filter(|_| key.name().len() == 1)
                    && letter.is_ascii_alphabetic()
                {
                    bytes.push(letter.to_ascii_uppercase() - b'@');
                    continue;
                }
                let cursor_prefix = if screen.application_cursor() {
                    b"\x1bO"
                } else {
                    b"\x1b["
                };
                let cursor_code = match key {
                    Key::ArrowUp => Some(b'A'),
                    Key::ArrowDown => Some(b'B'),
                    Key::ArrowRight => Some(b'C'),
                    Key::ArrowLeft => Some(b'D'),
                    Key::Home => Some(b'H'),
                    Key::End => Some(b'F'),
                    _ => None,
                };
                if let Some(code) = cursor_code {
                    bytes.extend_from_slice(cursor_prefix);
                    bytes.push(code);
                    continue;
                }
                let sequence: &[u8] = match key {
                    Key::Enter => b"\r",
                    Key::Backspace => b"\x7f",
                    Key::Tab if modifiers.shift => b"\x1b[Z",
                    Key::Tab => b"\t",
                    Key::Escape => b"\x1b",
                    Key::Insert => b"\x1b[2~",
                    Key::Delete => b"\x1b[3~",
                    Key::PageUp => b"\x1b[5~",
                    Key::PageDown => b"\x1b[6~",
                    _ => b"",
                };
                bytes.extend_from_slice(sequence);
            }
            _ => {}
        }
    }
    bytes
}

fn color(color: vt100::Color, default: Color32) -> Color32 {
    const ANSI: [(u8, u8, u8); 16] = [
        (29, 34, 42),
        (224, 110, 117),
        (133, 198, 151),
        (229, 186, 117),
        (126, 168, 228),
        (192, 143, 213),
        (114, 197, 202),
        (219, 225, 232),
        (104, 120, 139),
        (255, 153, 158),
        (173, 225, 186),
        (250, 219, 151),
        (171, 197, 250),
        (227, 176, 241),
        (159, 229, 231),
        (252, 252, 253),
    ];
    let (r, g, b) = match color {
        vt100::Color::Default => return default,
        vt100::Color::Rgb(r, g, b) => (r, g, b),
        vt100::Color::Idx(index @ 0..=15) => ANSI[usize::from(index)],
        vt100::Color::Idx(index @ 16..=231) => {
            let index = index - 16;
            let level = [0, 95, 135, 175, 215, 255];
            (
                level[usize::from(index / 36)],
                level[usize::from((index / 6) % 6)],
                level[usize::from(index % 6)],
            )
        }
        vt100::Color::Idx(index) => {
            let value = 8 + (index - 232) * 10;
            (value, value, value)
        }
    };
    Color32::from_rgb(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn interactive_shell_receives_input_and_renders_output() {
        #[cfg(windows)]
        let (command, input) = {
            let mut shell = powershell().unwrap();
            shell.args(["-NoLogo", "-NoProfile"]);
            (shell, b"Write-Output 'VALUE=31'\r".as_slice())
        };
        #[cfg(not(windows))]
        let (command, input) = (
            CommandBuilder::new("/bin/sh"),
            b"echo VALUE=31\n".as_slice(),
        );
        let terminal = Terminal::spawn(1, "Test".into(), command, &Context::default()).unwrap();
        terminal.writer.send(input.to_vec()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            if terminal
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .lines()
                .any(|line| line.trim() == "VALUE=31")
            {
                return;
            }
            thread::sleep(Duration::from_millis(40));
        }
        panic!(
            "Shell output: {}",
            terminal.parser.lock().unwrap().screen().contents()
        );
    }
}
