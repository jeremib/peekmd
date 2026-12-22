//! One window showing one document.

use std::{
    borrow::Cow,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use percent_encoding::percent_decode_str;
use serde_json::json;
use tao::{
    dpi::LogicalSize,
    event_loop::{EventLoopProxy, EventLoopWindowTarget},
    window::{Theme, Window, WindowBuilder, WindowId},
};
use wry::{
    DragDropEvent, NewWindowResponse, PageLoadEvent, WebView, WebViewBuilder,
    http::{Request, Response, header},
};

use crate::{
    UserEvent, access,
    highlight::{Highlighted, Highlighter},
    links::{self, Target},
    render::{self, CodeBlock, LOCAL_PREFIX},
    workspace,
};

const SCHEME: &str = "peek";
const HOME: &str = "peek://localhost/";
/// The same address as WebView2 reports it.
const HOME_WINDOWS: &str = "http://peek.localhost/";
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
    img-src 'self' data: https: http:; base-uri 'none'; form-action 'none'";
/// Editors often save in several steps; wait for them to settle.
const SETTLE: Duration = Duration::from_millis(40);

const WELCOME: &str = if cfg!(target_os = "macos") {
    r#"<div class="pk-welcome"><h1>Nothing open</h1><p>Drop a Markdown file here, or press ⌘O to choose one.</p></div>"#
} else {
    r#"<div class="pk-welcome"><h1>Nothing open</h1><p>Drop a Markdown file here, or press Ctrl+O to choose one.</p></div>"#
};

pub enum Source {
    Welcome,
    Stdin(String),
    File(PathBuf),
}

pub struct Viewer {
    // Declared before the window so that it is dropped first.
    webview: WebView,
    window: Window,
    proxy: EventLoopProxy<UserEvent>,
    /// Current document HTML, shared with the protocol handler.
    html: Arc<Mutex<String>>,
    path: Option<PathBuf>,
    text: String,
    blocks: Vec<CodeBlock>,
    history: Vec<PathBuf>,
    position: usize,
    watcher: Option<RecommendedWatcher>,
    ready: bool,
}

impl Viewer {
    pub fn new(
        target: &EventLoopWindowTarget<UserEvent>,
        proxy: EventLoopProxy<UserEvent>,
        highlighter: &Highlighter,
        source: Source,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (path, text) = match source {
            Source::Welcome => (None, None),
            Source::Stdin(text) => (None, Some(text)),
            Source::File(path) => {
                let text = read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                (Some(path), Some(text))
            }
        };
        let rendered = match &text {
            Some(text) => render::render(text, &base_dir(path.as_deref())),
            None => render::Rendered {
                html: WELCOME.into(),
                ..Default::default()
            },
        };
        // Warm the cache while the webview starts; `ready` asks again.
        highlighter.submit(rendered.blocks.clone(), |_| {});

        let title = match (&path, &text) {
            (None, Some(_)) => "stdin".into(),
            _ => title(path.as_deref()),
        };
        let window = WindowBuilder::new()
            .with_title(title)
            .with_inner_size(LogicalSize::new(920.0, 1000.0))
            .with_min_inner_size(LogicalSize::new(320.0, 240.0))
            .with_visible(false)
            .build(target)?;
        let id = window.id();
        let html = Arc::new(Mutex::new(rendered.html));
        let webview = build_webview(&window, id, &proxy, html.clone())?;

        Ok(Self {
            webview,
            window,
            proxy,
            html,
            history: path.iter().cloned().collect(),
            path,
            text: text.unwrap_or_default(),
            blocks: rendered.blocks,
            position: 0,
            watcher: None,
            ready: false,
        })
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn is_empty(&self) -> bool {
        self.path.is_none() && self.text.is_empty()
    }

    pub fn focus(&self) {
        self.window.set_minimized(false);
        self.window.set_focus();
    }

    pub fn reveal(&self) {
        if !self.window.is_visible() {
            self.window.set_visible(true);
            self.window.set_focus();
            let _ = self.webview.focus();
        }
    }

    /// The page's script is running, either at startup or after a page reload.
    pub fn on_ready(&mut self, highlighter: &Highlighter) {
        self.ready = true;
        self.reveal();
        self.request_highlighting(highlighter);
        if self.watcher.is_none() {
            self.watch();
        }
    }

    /// Opens a file in this window and adds it to the history.
    pub fn navigate(&mut self, path: PathBuf, fragment: Option<String>, highlighter: &Highlighter) {
        if self.path.as_ref() == Some(&path) {
            if let Some(fragment) = fragment {
                self.script(
                    "show",
                    &json!({ "html": *self.html.lock().unwrap(), "key": key(&path),
                    "title": title(Some(&path)), "fragment": fragment }),
                );
                self.request_highlighting(highlighter);
            }
            return;
        }
        if self.load(path.clone(), fragment, highlighter) {
            self.history.truncate(self.position + 1);
            self.history.push(path);
            self.position = self.history.len() - 1;
        }
    }

    pub fn go(&mut self, step: isize, highlighter: &Highlighter) {
        let Some(position) = self.position.checked_add_signed(step) else {
            return;
        };
        if let Some(path) = self.history.get(position).cloned()
            && self.load(path, None, highlighter)
        {
            self.position = position;
        }
    }

    /// Re-reads the file. Errors are ignored unless the user asked, because an
    /// editor may be halfway through replacing it.
    pub fn reload(&mut self, highlighter: &Highlighter, asked: bool) {
        let Some(path) = self.path.clone() else {
            return;
        };
        match read(&path) {
            Ok(text) if text == self.text => {}
            Ok(text) => self.display(&path, text, None, true, highlighter),
            Err(error) if asked => self.toast(&format!("Could not reload: {error}")),
            Err(_) => {}
        }
    }

    /// Asks the user to let the app into a folder. Returns true once granted.
    pub fn ask_for_folder(&self, folder: &Path) -> bool {
        let wanted = rfd::MessageDialog::new()
            .set_parent(&self.window)
            .set_title("Allow access to this folder?")
            .set_description(format!(
                "This document uses files in {}. To show them, choose that folder \
                 in the next window.",
                folder.display()
            ))
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show();
        if wanted != rfd::MessageDialogResult::Ok {
            return false;
        }
        let Some(chosen) = rfd::FileDialog::new()
            .set_parent(&self.window)
            .set_directory(folder)
            .pick_folder()
        else {
            return false;
        };
        // The dialog can name a folder through a link, such as /tmp for
        // /private/tmp, so compare real paths.
        let chosen = real_path(chosen);
        if !folder.starts_with(&chosen) {
            self.toast("That folder does not contain these files");
            return false;
        }
        access::grant(&chosen)
    }

    /// The document's folder, if it shows images the app cannot read yet.
    pub fn locked_folder(&self) -> Option<PathBuf> {
        let folder = base_dir(Some(self.path.as_deref().filter(|_| self.ready)?));
        let has_images = self.html.lock().unwrap().contains(LOCAL_PREFIX);
        (has_images && !access::covers(&folder)).then_some(folder)
    }

    /// Draws the document again, so that images are requested afresh.
    pub fn redraw(&mut self, highlighter: &Highlighter) {
        if let Some(path) = self.path.clone() {
            self.load(path, None, highlighter);
        }
    }

    pub fn follow_link(&mut self, href: &str, highlighter: &Highlighter) {
        match links::resolve(href, &base_dir(self.path())) {
            Target::Markdown(path, fragment) => {
                let path = path.canonicalize().unwrap_or(path);
                let folder = base_dir(Some(&path));
                let denied = matches!(
                    std::fs::File::open(&path),
                    Err(error) if error.kind() == io::ErrorKind::PermissionDenied
                );
                if denied && !access::covers(&folder) && !self.ask_for_folder(&folder) {
                    return;
                }
                self.navigate(path, fragment, highlighter);
            }
            Target::External(url) => {
                if let Err(error) = workspace::open_url(&url) {
                    self.toast(&format!("Could not open link: {error}"));
                }
            }
            Target::Reveal(path) => workspace::reveal(&path),
            Target::Missing(path) => self.toast(&format!("Not found: {}", path.display())),
            Target::Blocked => self.toast("This type of link is blocked"),
        }
    }

    pub fn apply_highlighting(&self, blocks: &[Highlighted]) {
        if self.ready {
            let pairs: Vec<_> = blocks.iter().map(|(key, html)| (key, &**html)).collect();
            self.script("highlight", &json!(pairs));
        }
    }

    pub fn run_in_page(&self, command: &str) {
        self.script("run", &json!(command));
    }

    /// Matches the title bar and scrollbars to the page's theme override.
    pub fn set_theme(&self, theme: Option<&str>) {
        self.window.set_theme(match theme {
            Some("light") => Some(Theme::Light),
            Some("dark") => Some(Theme::Dark),
            _ => None,
        });
        let _ = self
            .webview
            .set_background_color(background(self.window.theme()));
    }

    pub fn print(&self) {
        if let Err(error) = self.webview.print() {
            self.toast(&format!("Could not print: {error}"));
        }
    }

    pub fn toast(&self, message: &str) {
        self.script("toast", &json!(message));
    }

    /// Native file picker, starting next to the current document.
    pub fn choose_file(&self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_parent(&self.window)
            .set_directory(base_dir(self.path()))
            .add_filter(
                "Markdown",
                &["md", "markdown", "mdown", "mkd", "mkdn", "mdx"],
            )
            .add_filter("All files", &["*"])
            .pick_file()
    }

    fn load(&mut self, path: PathBuf, fragment: Option<String>, highlighter: &Highlighter) -> bool {
        match read(&path) {
            Ok(text) => {
                self.display(&path, text, fragment, false, highlighter);
                self.path = Some(path);
                self.watch();
                true
            }
            Err(error) => {
                self.toast(&format!("Could not open {}: {error}", path.display()));
                false
            }
        }
    }

    fn display(
        &mut self,
        path: &Path,
        text: String,
        fragment: Option<String>,
        reload: bool,
        highlighter: &Highlighter,
    ) {
        let rendered = render::render(&text, &base_dir(Some(path)));
        let title = title(Some(path));
        self.window.set_title(&title);
        self.script(
            "show",
            &json!({ "html": rendered.html, "key": key(path), "title": title,
                "fragment": fragment, "reload": reload }),
        );
        *self.html.lock().unwrap() = rendered.html;
        self.text = text;
        self.blocks = rendered.blocks;
        self.request_highlighting(highlighter);
    }

    fn request_highlighting(&self, highlighter: &Highlighter) {
        let (proxy, id) = (self.proxy.clone(), self.id());
        highlighter.submit(self.blocks.clone(), move |blocks| {
            let _ = proxy.send_event(UserEvent::Highlighted(id, blocks));
        });
    }

    fn script(&self, function: &str, argument: &serde_json::Value) {
        let _ = self
            .webview
            .evaluate_script(&format!("window.peek?.{function}({argument})"));
    }

    fn watch(&mut self) {
        self.watcher = self
            .path
            .as_deref()
            .and_then(|path| watch(path, self.id(), self.proxy.clone()).ok());
    }
}

/// The page's paper colour, so that nothing flashes before it is drawn.
fn background(theme: Theme) -> wry::RGBA {
    match theme {
        Theme::Dark => (0x17, 0x19, 0x1d, 0xff),
        _ => (0xfd, 0xfd, 0xfc, 0xff),
    }
}

fn build_webview(
    window: &Window,
    id: WindowId,
    proxy: &EventLoopProxy<UserEvent>,
    html: Arc<Mutex<String>>,
) -> wry::Result<WebView> {
    let (ipc, loaded, dropped) = (proxy.clone(), proxy.clone(), proxy.clone());
    let builder = WebViewBuilder::new()
        .with_background_color(background(window.theme()))
        .with_custom_protocol(SCHEME.into(), move |_, request| serve(&request, &html))
        .with_ipc_handler(move |request| {
            let _ = ipc.send_event(UserEvent::Ipc(id, request.into_body()));
        })
        .with_navigation_handler(|url| url == HOME || url == HOME_WINDOWS)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |event, _| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = loaded.send_event(UserEvent::PageLoaded(id));
            }
        })
        .with_drag_drop_handler(move |event| {
            if let DragDropEvent::Drop { paths, .. } = event {
                let _ = dropped.send_event(UserEvent::Dropped(id, paths));
            }
            true
        })
        .with_url(HOME);

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    return builder.build(window);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().expect("tao windows have a vbox"))
    }
}

/// Answers the page's requests: its own assets, and local images.
fn serve(request: &Request<Vec<u8>>, html: &Mutex<String>) -> Response<Cow<'static, [u8]>> {
    let respond = |status: u16, mime: &str, body: Cow<'static, [u8]>| {
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CONTENT_SECURITY_POLICY, CSP)
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .body(body)
            .expect("static headers are valid")
    };
    match request.uri().path() {
        "/" => {
            let page = include_str!("../assets/app.html")
                .replacen("{{content}}", &html.lock().unwrap(), 1)
                .into_bytes();
            respond(200, "text/html; charset=utf-8", page.into())
        }
        "/app.css" => respond(
            200,
            "text/css; charset=utf-8",
            include_bytes!("../assets/app.css").into(),
        ),
        "/app.js" => respond(
            200,
            "text/javascript; charset=utf-8",
            include_bytes!("../assets/app.js").into(),
        ),
        path => match path.strip_prefix(LOCAL_PREFIX).and_then(read_image) {
            Some((mime, bytes)) => respond(200, &mime, bytes.into()),
            None => respond(404, "text/plain", Cow::Borrowed(b"")),
        },
    }
}

/// Only files with an image extension are ever served.
fn read_image(encoded: &str) -> Option<(String, Vec<u8>)> {
    let path = percent_decode_str(encoded).decode_utf8().ok()?;
    let path = Path::new(path.as_ref());
    let mime = mime_guess::from_path(path).first()?;
    if mime.type_() != "image" || !path.is_file() {
        return None;
    }
    Some((mime.essence_str().to_owned(), fs::read(path).ok()?))
}

/// Watches the containing folder, since many editors save by replacing the file.
fn watch(
    path: &Path,
    id: WindowId,
    proxy: EventLoopProxy<UserEvent>,
) -> notify::Result<RecommendedWatcher> {
    let name = path.file_name().map(ToOwned::to_owned);
    let pending = Arc::new(AtomicBool::new(false));
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        if matches!(event.kind, EventKind::Access(_))
            || !event.paths.iter().any(|p| p.file_name() == name.as_deref())
            || pending.swap(true, Ordering::AcqRel)
        {
            return;
        }
        let (pending, proxy) = (pending.clone(), proxy.clone());
        thread::spawn(move || {
            thread::sleep(SETTLE);
            pending.store(false, Ordering::Release);
            let _ = proxy.send_event(UserEvent::FileChanged(id));
        });
    })?;
    watcher.watch(&base_dir(Some(path)), RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

fn read(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
}

fn base_dir(path: Option<&Path>) -> PathBuf {
    path.and_then(Path::parent)
        .map(Path::to_owned)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default()
}

fn key(path: &Path) -> Cow<'_, str> {
    path.to_string_lossy()
}

fn title(path: Option<&Path>) -> String {
    path.and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "peekmd".into())
}

fn real_path(path: PathBuf) -> PathBuf {
    path.canonicalize().unwrap_or(path)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn linked_folder_names_match_the_real_one() {
        let root = std::env::temp_dir().join(format!("peekmd-link-{}", std::process::id()));
        let (real, link) = (root.join("real"), root.join("link"));
        fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(real_path(link), real_path(real));
        fs::remove_dir_all(root).unwrap();
    }
}
