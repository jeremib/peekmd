#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod access;
mod highlight;
mod links;
#[cfg(target_os = "macos")]
mod menu;
mod render;
mod viewer;
mod workspace;

use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Instant,
};

use tao::{
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    window::WindowId,
};

use highlight::{Highlighted, Highlighter};
use viewer::{Source, Viewer};

const HELP: &str = "\
A small, fast desktop Markdown viewer.

Usage: peekmd [FILE]...

Each file opens in its own window and updates as it changes on disk.
Use - to read from standard input.

Options:
  -h, --help     Print help
  -V, --version  Print version

Environment:
  PEEKMD_TIMING  When set, print startup timings to standard error";

pub enum UserEvent {
    Ipc(WindowId, String),
    PageLoaded(WindowId),
    Dropped(WindowId, Vec<PathBuf>),
    FileChanged(WindowId),
    Highlighted(WindowId, Vec<Highlighted>),
    #[cfg(target_os = "macos")]
    Menu(String),
}

struct App {
    viewers: HashMap<WindowId, Viewer>,
    focused: Option<WindowId>,
    proxy: EventLoopProxy<UserEvent>,
    highlighter: Highlighter,
    started: Instant,
    timing: bool,
    /// Folders already asked about, so that declining is remembered for the run.
    asked: HashSet<PathBuf>,
}

type EventTarget = EventLoopWindowTarget<UserEvent>;

fn main() -> ExitCode {
    let started = Instant::now();
    let mut sources = Vec::new();
    for argument in std::env::args_os().skip(1) {
        match argument.to_str() {
            Some("-h" | "--help") => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            Some("-V" | "--version") => {
                println!("peekmd {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            Some("-") => {
                let mut bytes = Vec::new();
                if let Err(error) = std::io::stdin().read_to_end(&mut bytes) {
                    eprintln!("peekmd: stdin: {error}");
                    return ExitCode::FAILURE;
                }
                sources.push(Source::Stdin(String::from_utf8_lossy(&bytes).into_owned()));
            }
            Some(option) if option.starts_with('-') => {
                eprintln!("peekmd: unknown option {option}\n\n{HELP}");
                return ExitCode::from(2);
            }
            _ => match Path::new(&argument).canonicalize() {
                Ok(path) if path.is_file() => sources.push(Source::File(path)),
                Ok(path) => {
                    eprintln!("peekmd: {}: not a file", path.display());
                    return ExitCode::FAILURE;
                }
                Err(error) => {
                    eprintln!("peekmd: {}: {error}", Path::new(&argument).display());
                    return ExitCode::FAILURE;
                }
            },
        }
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    #[cfg(target_os = "macos")]
    let menu = menu::install(proxy.clone());
    let mut app = App {
        viewers: HashMap::new(),
        focused: None,
        proxy,
        highlighter: Highlighter::default(),
        started,
        timing: std::env::var_os("PEEKMD_TIMING").is_some(),
        asked: HashSet::new(),
    };

    access::restore();
    event_loop.run(move |event, target, control_flow| {
        #[cfg(target_os = "macos")]
        let _ = &menu;
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {
                for source in sources.drain(..) {
                    app.open_window(target, source);
                }
                // Files opened from Finder may already have made a window.
                if app.viewers.is_empty() {
                    app.open_window(target, Source::Welcome);
                }
                if app.viewers.is_empty() {
                    *control_flow = ControlFlow::ExitWithCode(1);
                }
            }
            Event::Opened { urls } => {
                for path in urls.iter().filter_map(|url| url.to_file_path().ok()) {
                    app.open_file(target, path);
                }
                app.offer_access();
            }
            Event::UserEvent(event) => {
                app.handle(event, target);
                app.offer_access();
            }
            Event::WindowEvent {
                window_id, event, ..
            } => match event {
                WindowEvent::CloseRequested => app.close(window_id),
                WindowEvent::Focused(true) => app.focused = Some(window_id),
                _ => {}
            },
            _ => {}
        }
        if app.focused.is_some() && app.viewers.is_empty() {
            *control_flow = ControlFlow::Exit;
        }
    })
}

impl App {
    fn open_window(&mut self, target: &EventTarget, source: Source) {
        match Viewer::new(target, self.proxy.clone(), &self.highlighter, source) {
            Ok(viewer) => {
                self.focused = Some(viewer.id());
                self.viewers.insert(viewer.id(), viewer);
            }
            Err(error) => eprintln!("peekmd: {error}"),
        }
    }

    /// Focuses the file if it is open, reuses an empty window, or adds one.
    fn open_file(&mut self, target: &EventTarget, path: PathBuf) {
        let path = path.canonicalize().unwrap_or(path);
        if let Some(viewer) = self.viewers.values().find(|v| v.path() == Some(&path)) {
            viewer.focus();
        } else if let Some(viewer) = self.viewers.values_mut().find(|v| v.is_empty()) {
            viewer.navigate(path, None, &self.highlighter);
            viewer.focus();
        } else {
            self.open_window(target, Source::File(path));
        }
    }

    /// Under the App Sandbox, asks once for each folder whose images are hidden.
    fn offer_access(&mut self) {
        for viewer in self.viewers.values_mut() {
            if let Some(folder) = viewer.locked_folder()
                && self.asked.insert(folder.clone())
                && viewer.ask_for_folder(&folder)
            {
                viewer.redraw(&self.highlighter);
            }
        }
    }

    fn close(&mut self, id: WindowId) {
        self.viewers.remove(&id);
    }

    fn handle(&mut self, event: UserEvent, target: &EventTarget) {
        match event {
            UserEvent::Ipc(id, message) => {
                let Ok(message) = serde_json::from_str::<serde_json::Value>(&message) else {
                    return;
                };
                let Some(command) = message["cmd"].as_str() else {
                    return;
                };
                match (command, self.viewers.get_mut(&id)) {
                    ("ready", Some(viewer)) => {
                        viewer.on_ready(&self.highlighter);
                        if self.timing {
                            eprintln!("peekmd: ready after {:.0?}", self.started.elapsed());
                        }
                    }
                    ("theme", Some(viewer)) => viewer.set_theme(message["value"].as_str()),
                    ("link", Some(viewer)) => {
                        if let Some(href) = message["value"].as_str() {
                            viewer.follow_link(href, &self.highlighter);
                        }
                    }
                    _ => self.command(id, command, target),
                }
            }
            #[cfg(target_os = "macos")]
            UserEvent::Menu(command) => {
                if let Some(id) = self.focused {
                    self.command(id, &command, target);
                }
            }
            UserEvent::PageLoaded(id) => {
                if let Some(viewer) = self.viewers.get(&id) {
                    viewer.reveal();
                }
            }
            UserEvent::Dropped(id, paths) => {
                let mut paths = paths.into_iter().filter(|path| path.is_file());
                if let (Some(viewer), Some(path)) = (self.viewers.get_mut(&id), paths.next()) {
                    let path = path.canonicalize().unwrap_or(path);
                    viewer.navigate(path, None, &self.highlighter);
                }
                for path in paths {
                    self.open_file(target, path);
                }
            }
            UserEvent::FileChanged(id) => {
                if let Some(viewer) = self.viewers.get_mut(&id) {
                    viewer.reload(&self.highlighter, false);
                }
            }
            UserEvent::Highlighted(id, blocks) => {
                if let Some(viewer) = self.viewers.get(&id) {
                    viewer.apply_highlighting(&blocks);
                    if self.timing {
                        eprintln!(
                            "peekmd: highlighted {} blocks after {:.0?}",
                            blocks.len(),
                            self.started.elapsed()
                        );
                    }
                }
            }
        }
    }

    fn command(&mut self, id: WindowId, command: &str, target: &EventTarget) {
        let Some(viewer) = self.viewers.get_mut(&id) else {
            return;
        };
        match command {
            "open" => {
                if let Some(path) = viewer.choose_file() {
                    self.open_file(target, path);
                }
            }
            "reload" => viewer.reload(&self.highlighter, true),
            "print" => viewer.print(),
            "back" => viewer.go(-1, &self.highlighter),
            "forward" => viewer.go(1, &self.highlighter),
            "close" => self.close(id),
            _ => viewer.run_in_page(command),
        }
    }
}
