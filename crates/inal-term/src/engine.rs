//! The terminal engine: alacritty_terminal's `Term` and parser, fed from the PTY on a background thread. On Windows
//! inalterm drives ConPTY itself (see `conpty`); elsewhere alacritty's PTY event loop does it. Everything the engine
//! reports, and every folder the shell reports, comes to the view through one channel.

use std::borrow::Cow;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::CursorStyle;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

#[cfg(windows)]
pub use self::win::Io;
#[cfg(not(windows))]
pub use self::unix::Io;

/// What the engine tells the view.
pub enum EngineEvent {
    Term(Event),
    /// The shell reported its working folder (OSC 7 / OSC 9;9).
    Cwd(PathBuf),
}

/// Sends the terminal's events to the view; cloned into the `Term` and the PTY loop.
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
    /// Set on top of the base environment, in order (later wins).
    pub env: Vec<(String, String)>,
    pub scrollback: usize,
    pub cursor: CursorStyle,
}

pub struct Engine {
    pub term: Arc<FairMutex<Term<Listener>>>,
    io: Io,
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
        let io = Io::spawn(launch, size, cell_px, term.clone(), listener, tx)?;
        Ok((Engine { term, io, size }, rx))
    }

    /// Bytes for the shell (typed keys, a paste, a reply to a query).
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            self.io.write(bytes);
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
        self.io.resize(window_size(size, cell_px));
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.io.shutdown();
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

#[cfg(windows)]
mod win {
    use std::borrow::Cow;
    use std::io;
    use std::os::windows::process::ExitStatusExt;
    use std::sync::Arc;
    use std::sync::mpsc::{Sender, channel};
    use std::time::Instant;

    use alacritty_terminal::event::{Event, EventListener, WindowSize};
    use alacritty_terminal::sync::FairMutex;
    use alacritty_terminal::term::Term;
    use alacritty_terminal::vte::ansi::Processor;
    use futures::channel::mpsc::UnboundedSender;
    use windows::Win32::Foundation::{ERROR_IO_PENDING, STILL_ACTIVE, WAIT_TIMEOUT};
    use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
    use windows::Win32::System::IO::{GetOverlappedResultEx, OVERLAPPED};
    use windows::Win32::System::Threading::{CreateEventW, GetExitCodeProcess, INFINITE, WaitForSingleObject};

    use super::{EngineEvent, GridSize, Launch, Listener};
    use crate::conpty::{self, Console, Owned};
    use crate::osc::OscScanner;

    /// Bytes read from ConPTY at a time.
    const READ_SIZE: usize = 256 * 1024;

    pub struct Io {
        console: Console,
        input: Sender<Cow<'static, [u8]>>,
    }

    impl Io {
        pub fn spawn(
            launch: &Launch,
            size: GridSize,
            _cell_px: (u16, u16),
            term: Arc<FairMutex<Term<Listener>>>,
            listener: Listener,
            tx: UnboundedSender<EngineEvent>,
        ) -> io::Result<Io> {
            let vars = crate::env::child_env(crate::env::user_environment(), std::env::vars_os(), &launch.env);
            let block = crate::env::to_block(&vars);
            let cmdline = conpty::command_line(&launch.program, &launch.args);
            let cols = size.cols.min(i16::MAX as usize) as u16;
            let rows = size.rows.min(i16::MAX as usize) as u16;
            let spawned = conpty::spawn(&cmdline, launch.cwd.as_deref(), &block, cols, rows, conpty::api().flags())?;
            let process = Arc::new(spawned.process);

            // writer: blocking writes off the UI thread (a big paste can wait on ConPTY)
            let (in_tx, in_rx) = channel::<Cow<'static, [u8]>>();
            let input = spawned.input;
            std::thread::Builder::new().name("inalterm-pty-write".into()).spawn(move || {
                let input = input;
                for bytes in in_rx {
                    let mut rest: &[u8] = &bytes;
                    while !rest.is_empty() {
                        let mut n = 0u32;
                        if unsafe { WriteFile(input.0, Some(rest), Some(&mut n), None) }.is_err() || n == 0 {
                            return;
                        }
                        rest = &rest[n as usize..];
                    }
                }
            })?;

            // exit watcher: once the child ends, close the pseudoconsole so its output pipe ends after the last bytes
            let console = spawned.console.clone();
            let p = process.clone();
            std::thread::Builder::new().name("inalterm-pty-wait".into()).spawn(move || {
                unsafe { WaitForSingleObject(p.0, INFINITE) };
                console.close();
            })?;

            let output = spawned.output;
            let reader_term = term.clone();
            std::thread::Builder::new()
                .name("inalterm-pty-read".into())
                .spawn(move || read_loop(output, process, reader_term, listener, tx))?;

            Ok(Io { console: spawned.console, input: in_tx })
        }

        pub fn write(&self, bytes: Cow<'static, [u8]>) {
            let _ = self.input.send(bytes);
        }

        pub fn resize(&self, size: WindowSize) {
            self.console.resize(size.num_cols, size.num_lines);
        }

        pub fn shutdown(&self) {
            // closing can wait for the output to be read: not on the UI thread
            let console = self.console.clone();
            let _ = std::thread::Builder::new().name("inalterm-pty-close".into()).spawn(move || console.close());
        }
    }

    /// Reads ConPTY's output into the parser until the pipe ends. The read is overlapped so a synchronized update the
    /// program never ends is still shown when its timeout passes.
    fn read_loop(output: Owned, process: Arc<Owned>, term: Arc<FairMutex<Term<Listener>>>, listener: Listener, tx: UnboundedSender<EngineEvent>) {
        let Ok(event) = (unsafe { CreateEventW(None, true, false, None) }) else { return };
        let event = Owned(event);
        let mut buf = vec![0u8; READ_SIZE];
        let mut parser: Processor = Processor::new();
        let mut scanner = OscScanner::new();
        let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
        let mut pending = false;
        loop {
            if !pending {
                ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
                match unsafe { ReadFile(output.0, Some(&mut buf), None, Some(&mut ov)) } {
                    Ok(()) => {}
                    Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
                    Err(_) => break,
                }
                pending = true;
            }
            let wait = match parser.sync_timeout().sync_timeout() {
                Some(at) => at.saturating_duration_since(Instant::now()).as_millis().min(u32::MAX as u128 - 1) as u32,
                None => INFINITE,
            };
            let mut n = 0u32;
            match unsafe { GetOverlappedResultEx(output.0, &ov, &mut n, wait, false) } {
                Ok(()) => {
                    pending = false;
                    let chunk = &buf[..n as usize];
                    if chunk.is_empty() {
                        continue;
                    }
                    scanner.feed(chunk, |path| {
                        let _ = tx.unbounded_send(EngineEvent::Cwd(path));
                    });
                    parser.advance(&mut *term.lock(), chunk);
                    // nothing to show while a synchronized update holds every byte read
                    if parser.sync_bytes_count() < chunk.len() {
                        listener.send_event(Event::Wakeup);
                    }
                }
                Err(e) if e.code() == windows::core::HRESULT::from_win32(WAIT_TIMEOUT.0) => {
                    parser.stop_sync(&mut *term.lock());
                    listener.send_event(Event::Wakeup);
                }
                Err(_) => break,
            }
        }
        // the pipe ended: everything was read
        if parser.sync_bytes_count() > 0 {
            parser.stop_sync(&mut *term.lock());
        }
        let mut code = 0u32;
        unsafe {
            WaitForSingleObject(process.0, 1000);
            if GetExitCodeProcess(process.0, &mut code).is_ok() && code != STILL_ACTIVE.0 as u32 {
                listener.send_event(Event::ChildExit(std::process::ExitStatus::from_raw(code)));
            }
        }
        term.lock().exit();
        listener.send_event(Event::Wakeup);
    }
}

#[cfg(not(windows))]
mod unix {
    use std::borrow::Cow;
    use std::collections::HashMap;
    use std::io::{self, Read};
    use std::sync::Arc;

    use alacritty_terminal::event::{OnResize, WindowSize};
    use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
    use alacritty_terminal::sync::FairMutex;
    use alacritty_terminal::term::Term;
    use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite};
    use futures::channel::mpsc::UnboundedSender;
    use polling::{Event as PollEvent, PollMode, Poller};

    use super::{EngineEvent, GridSize, Launch, Listener, window_size};
    use crate::osc::OscScanner;

    pub struct Io {
        sender: EventLoopSender,
    }

    impl Io {
        pub fn spawn(
            launch: &Launch,
            size: GridSize,
            cell_px: (u16, u16),
            term: Arc<FairMutex<Term<Listener>>>,
            listener: Listener,
            tx: UnboundedSender<EngineEvent>,
        ) -> io::Result<Io> {
            let env: HashMap<String, String> =
                launch.env.iter().cloned().filter(|(k, _)| !k.to_ascii_uppercase().starts_with("INALTERM_")).collect();
            let options = tty::Options {
                shell: Some(tty::Shell::new(launch.program.clone(), launch.args.clone())),
                working_directory: launch.cwd.clone(),
                drain_on_exit: true,
                env,
            };
            let pty = tty::new(&options, window_size(size, cell_px), 0)?;
            let pty = TeePty { inner: TeeReader { pty, scanner: OscScanner::new(), tx } };
            let event_loop = EventLoop::new(term, listener, pty, true, false)?;
            let sender = event_loop.channel();
            event_loop.spawn();
            Ok(Io { sender })
        }

        pub fn write(&self, bytes: Cow<'static, [u8]>) {
            let _ = self.sender.send(Msg::Input(bytes));
        }

        pub fn resize(&self, size: WindowSize) {
            let _ = self.sender.send(Msg::Resize(size));
        }

        pub fn shutdown(&self) {
            let _ = self.sender.send(Msg::Shutdown);
        }
    }

    /// The PTY with its output read through an [`OscScanner`]: the folder reports go to the view, the bytes go on to
    /// the parser unchanged.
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
}

#[cfg(all(test, windows))]
mod tests {
    use super::{Engine, EngineEvent, GridSize, Launch};
    use alacritty_terminal::event::Event;
    use std::time::{Duration, Instant};

    fn grid_text(engine: &Engine, cols: usize, rows: usize) -> String {
        let term = engine.term.lock();
        let grid = term.grid();
        (0..rows)
            .map(|l| {
                let row = &grid[alacritty_terminal::index::Line(l as i32)];
                (0..cols).map(|c| row[alacritty_terminal::index::Column(c)].c).collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn cmd(env: Vec<(String, String)>) -> Launch {
        Launch {
            program: std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into()),
            args: vec![],
            cwd: Some(std::env::temp_dir()),
            env,
            scrollback: 100,
            cursor: Default::default(),
        }
    }

    /// A real shell through ConPTY: it starts, its output reaches the grid, its folder report reaches the channel.
    #[test]
    fn cmd_runs_and_reports_its_folder() {
        let launch = cmd(vec![("PROMPT".into(), "$e]9;9;$P$e\\$P$G".into())]);
        let (engine, mut rx) = Engine::spawn(&launch, GridSize { cols: 80, rows: 24 }, (8, 16)).unwrap();
        engine.write(b"echo inal-marker\r".as_slice());
        let start = Instant::now();
        let mut cwd = None;
        let mut seen = false;
        while start.elapsed() < Duration::from_secs(10) && !(seen && cwd.is_some()) {
            while let Ok(e) = rx.try_recv() {
                if let EngineEvent::Cwd(p) = e {
                    cwd = Some(p);
                }
            }
            seen = grid_text(&engine, 80, 24).contains("inal-marker");
            std::thread::sleep(Duration::from_millis(30));
        }
        assert!(seen, "the echo reached the grid");
        let cwd = cwd.expect("the prompt reported its folder");
        assert!(cwd.is_absolute());
    }

    /// The child ends: its last output arrives, then its exit code, then the end.
    #[test]
    fn the_exit_code_and_last_words_arrive() {
        let launch = Launch { args: vec!["/c".into(), "echo last-words & exit 7".into()], ..cmd(vec![]) };
        let (engine, mut rx) = Engine::spawn(&launch, GridSize { cols: 80, rows: 24 }, (8, 16)).unwrap();
        let start = Instant::now();
        let (mut code, mut ended) = (None, false);
        while start.elapsed() < Duration::from_secs(10) && !ended {
            while let Ok(e) = rx.try_recv() {
                match e {
                    EngineEvent::Term(Event::ChildExit(s)) => code = s.code(),
                    EngineEvent::Term(Event::Exit) => ended = true,
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(ended, "the end was reported");
        assert_eq!(code, Some(7));
        assert!(grid_text(&engine, 80, 24).contains("last-words"));
    }
}
