//! The terminal engine: alacritty_terminal's `Term` fed by its PTY event loop on a background thread (ConPTY on
//! Windows). Everything the loop reports, and every folder the shell reports, comes to the view through one channel.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite};
use alacritty_terminal::vte::ansi::CursorStyle;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use polling::{Event as PollEvent, PollMode, Poller};

use crate::osc::OscScanner;

/// What the engine tells the view.
pub enum EngineEvent {
    Term(Event),
    /// The shell reported its working folder (OSC 7 / OSC 9;9).
    Cwd(PathBuf),
}

/// Sends the terminal's events to the view; cloned into the `Term` and the event loop.
#[derive(Clone)]
pub struct Listener(UnboundedSender<EngineEvent>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let _ = self.0.unbounded_send(EngineEvent::Term(event));
    }
}

/// The grid's size in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

/// How the engine starts.
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: HashMap<String, String>,
    pub scrollback: usize,
    pub cursor: CursorStyle,
}

pub struct Engine {
    pub term: Arc<FairMutex<Term<Listener>>>,
    sender: EventLoopSender,
    size: GridSize,
}

impl Engine {
    /// Starts the shell in a PTY of `size` cells (`cell_px` is a cell's size in pixels, for programs that ask).
    pub fn spawn(launch: &Launch, size: GridSize, cell_px: (u16, u16)) -> io::Result<(Engine, UnboundedReceiver<EngineEvent>)> {
        let (tx, rx) = unbounded();
        let listener = Listener(tx.clone());
        let config = Config {
            scrolling_history: launch.scrollback,
            default_cursor_style: launch.cursor,
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));

        let program = if launch.program.contains(' ') && !launch.program.starts_with('"') {
            // alacritty puts the program on the command line as is: quote a path with spaces
            format!("\"{}\"", launch.program)
        } else {
            launch.program.clone()
        };
        let options = tty::Options {
            shell: Some(tty::Shell::new(program, launch.args.clone())),
            working_directory: launch.cwd.clone(),
            // read what the shell wrote last before reporting its end ("exit" with output)
            drain_on_exit: true,
            env: launch.env.clone(),
            #[cfg(windows)]
            escape_args: true,
        };
        let pty = tty::new(&options, window_size(size, cell_px), 0)?;
        let pty = TeePty { inner: TeeReader { pty, scanner: OscScanner::new(), tx } };
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        let sender = event_loop.channel();
        event_loop.spawn();
        Ok((Engine { term, sender, size }, rx))
    }

    /// Bytes for the shell (typed keys, a paste, a reply to a query).
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            let _ = self.sender.send(Msg::Input(bytes));
        }
    }

    pub fn size(&self) -> GridSize {
        self.size
    }

    /// New size: the grid reflows and the PTY is told.
    pub fn resize(&mut self, size: GridSize, cell_px: (u16, u16)) {
        if size == self.size {
            return;
        }
        self.size = size;
        self.term.lock().resize(size);
        let _ = self.sender.send(Msg::Resize(window_size(size, cell_px)));
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // ends the loop; the PTY closes with it and ConPTY ends the shell
        let _ = self.sender.send(Msg::Shutdown);
    }
}

pub fn window_size(size: GridSize, cell_px: (u16, u16)) -> WindowSize {
    WindowSize {
        num_lines: size.rows.min(u16::MAX as usize) as u16,
        num_cols: size.cols.min(u16::MAX as usize) as u16,
        cell_width: cell_px.0.max(1),
        cell_height: cell_px.1.max(1),
    }
}

/// The PTY with its output read through an [`OscScanner`]: the folder reports go to the view, the bytes go on to the
/// parser unchanged.
struct TeePty {
    inner: TeeReader,
}

struct TeeReader {
    pty: tty::Pty,
    scanner: OscScanner,
    tx: UnboundedSender<EngineEvent>,
}

impl Read for TeeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.pty.reader().read(buf)?;
        let tx = &self.tx;
        self.scanner.feed(&buf[..n], |path| {
            let _ = tx.unbounded_send(EngineEvent::Cwd(path));
        });
        Ok(n)
    }
}

impl EventedReadWrite for TeePty {
    type Reader = TeeReader;
    type Writer = <tty::Pty as EventedReadWrite>::Writer;

    unsafe fn register(&mut self, poll: &Arc<Poller>, event: PollEvent, mode: PollMode) -> io::Result<()> {
        unsafe { self.inner.pty.register(poll, event, mode) }
    }

    fn reregister(&mut self, poll: &Arc<Poller>, event: PollEvent, mode: PollMode) -> io::Result<()> {
        self.inner.pty.reregister(poll, event, mode)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.inner.pty.deregister(poll)
    }

    fn reader(&mut self) -> &mut Self::Reader {
        &mut self.inner
    }

    fn writer(&mut self) -> &mut Self::Writer {
        self.inner.pty.writer()
    }
}

impl EventedPty for TeePty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.inner.pty.next_child_event()
    }
}

impl OnResize for TeePty {
    fn on_resize(&mut self, size: WindowSize) {
        self.inner.pty.on_resize(size)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{Engine, EngineEvent, GridSize, Launch};
    use alacritty_terminal::event::Event;
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    /// A real shell through ConPTY: it starts, its output reaches the grid, its folder report reaches the channel.
    #[test]
    fn cmd_runs_and_reports_its_folder() {
        let mut env = HashMap::new();
        env.insert("PROMPT".to_string(), "$e]9;9;$P$e\\$P$G".to_string());
        let launch = Launch {
            program: std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into()),
            args: vec![],
            cwd: Some(std::env::temp_dir()),
            env,
            scrollback: 100,
            cursor: Default::default(),
        };
        let (engine, mut rx) = Engine::spawn(&launch, GridSize { cols: 80, rows: 24 }, (8, 16)).unwrap();
        engine.write(b"echo inal-marker\r".as_slice());
        let start = Instant::now();
        let mut cwd = None;
        let mut seen = false;
        while start.elapsed() < Duration::from_secs(10) && !(seen && cwd.is_some()) {
            while let Ok(e) = rx.try_recv() {
                match e {
                    EngineEvent::Cwd(p) => cwd = Some(p),
                    EngineEvent::Term(Event::Wakeup) => {}
                    EngineEvent::Term(_) => {}
                }
            }
            let term = engine.term.lock();
            let grid = term.grid();
            let text: String = (0..24)
                .flat_map(|l| {
                    let row = &grid[alacritty_terminal::index::Line(l)];
                    (0..80).map(move |c| row[alacritty_terminal::index::Column(c)].c)
                })
                .collect();
            seen = text.contains("inal-marker");
            drop(term);
            std::thread::sleep(Duration::from_millis(30));
        }
        assert!(seen, "the echo reached the grid");
        let cwd = cwd.expect("the prompt reported its folder");
        assert!(cwd.is_absolute());
    }
}
