//! nih-menud: the daemon behind `nih-menu`. It keeps GPUI and the GPU ready and the lists
//! of applications and commands loaded, so a menu opens in about 50 ms.

mod color;
mod config;
mod entry;
mod history;
mod icon;
mod input;
mod launch;
mod matcher;
mod menu;
// Shared with the client, which uses the other half: writing requests, reading answers.
#[allow(dead_code)]
mod protocol;
mod sources;
mod theme;
mod x11;

use std::borrow::Cow;
use std::io::BufReader;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_channel::{Receiver, Sender};
use gpui::{
    App, AssetSource, AsyncApp, Bounds, Context, Font, FontStyle, FontWeight, QuitMode, Render,
    SharedString, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, font, point, prelude::*, px, size,
};
use gpui_platform::application;

use config::Config;
use entry::{Action, Entry};
use history::History;
use menu::{Menu, Outcome, Spec};
use protocol::{Mode, Request, Response};

const USAGE: &str = "\
Usage: nih-menud [OPTIONS]

The daemon behind nih-menu. nih-menu starts it when needed; start it yourself (for
example from your i3 configuration) and even the first menu opens at once.

Options:
  -c, --config PATH  Read this configuration file instead of
                     $XDG_CONFIG_HOME/nih/menu/config.toml. The file
                     shared by the nih programs, $XDG_CONFIG_HOME/nih/config.toml,
                     is read either way
  -h, --help         Print this help
  -V, --version      Print the version";

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "icons/search.svg" => Some(include_bytes!("../assets/icons/search.svg")),
            "icons/square-terminal.svg" => Some(include_bytes!("../assets/icons/square-terminal.svg")),
            "icons/app-window.svg" => Some(include_bytes!("../assets/icons/app-window.svg")),
            _ => None,
        };
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

enum Command {
    /// A client asks for a menu; the answer goes to `reply`.
    Open(Request, Sender<Response>),
    /// The open menu ended.
    Ended(Outcome),
}

/// Lists that take a moment to build, refreshed in the background after each menu.
#[derive(Default)]
struct Caches {
    apps: Option<Arc<Vec<Entry>>>,
    run: Option<Arc<Vec<Entry>>>,
}

type SharedCaches = Arc<Mutex<Caches>>;

fn refresh(caches: &SharedCaches, icon_theme: Option<String>) {
    let caches = caches.clone();
    std::thread::spawn(move || {
        let apps = Arc::new(sources::apps::load(icon_theme.as_deref()));
        let run = Arc::new(sources::run::load());
        let mut caches = caches.lock().unwrap();
        caches.apps = Some(apps);
        caches.run = Some(run);
    });
}

/// The menu on screen, and what is needed to act on its outcome.
struct Current {
    window: WindowHandle<Menu>,
    reply: Sender<Response>,
    mode: Mode,
    entries: Arc<Vec<Entry>>,
    terminal: Option<Vec<String>>,
}

struct Daemon {
    config_path: PathBuf,
    caches: SharedCaches,
    history: History,
    current: Option<Current>,
    commands: Sender<Command>,
}

impl Daemon {
    async fn run(mut self, commands: Receiver<Command>, cx: &mut AsyncApp) {
        while let Ok(command) = commands.recv().await {
            match command {
                Command::Open(request, reply) => self.open(request, reply, cx).await,
                Command::Ended(outcome) => self.ended(outcome),
            }
        }
    }

    async fn open(&mut self, request: Request, reply: Sender<Response>, cx: &mut AsyncApp) {
        // A second request while a menu is open closes it: one key binding toggles the menu.
        // Not before the menu has the keyboard, though: until then the binding may still be
        // held down, and its key repeat would close the menu it just opened.
        if self.current.is_some() && !x11::has_keyboard() {
            reply.try_send(Response::Cancelled).ok();
            return;
        }
        if let Some(current) = self.current.take() {
            current.window.update(cx, |_, window, _| window.remove_window()).ok();
            current.reply.try_send(Response::Cancelled).ok();
            reply.try_send(Response::Cancelled).ok();
            x11::release_keyboard();
            return;
        }
        let config = match Config::load(&self.config_path) {
            Ok(config) => config,
            Err(error) => {
                reply.try_send(Response::Error(error)).ok();
                return;
            }
        };
        let entries = match self.entries(&request, &config) {
            Ok(entries) => Arc::new(entries),
            Err(error) => {
                reply.try_send(Response::Error(error)).ok();
                return;
            }
        };
        let bonus = entries
            .iter()
            .map(|entry| entry.history_key().map_or(0, |key| History::bonus(self.history.count(request.mode, key))))
            .collect();
        let (heading, placeholder) = match request.mode {
            Mode::Dmenu => (None, "Type to search..."),
            Mode::Apps => (Some("Applications"), "Search applications..."),
            Mode::Run => (Some("Commands"), "Run a command..."),
            Mode::Windows => (Some("Windows"), "Search windows..."),
        };
        let font_family = cx.update(|cx| choose_font(cx, config.font.as_deref()));
        let spec = Spec {
            entries: entries.clone(),
            bonus,
            heading: heading.map(Into::into),
            placeholder: request.prompt.clone().map_or(placeholder.into(), Into::into),
            query: request.query.clone().unwrap_or_default(),
            lines: request.lines.unwrap_or(config.lines).max(1),
            theme: config.theme,
            font_family,
            width: config.width,
            overlay: config.overlay,
        };

        let Some(screen) = cx.update(|cx| cx.primary_display().map(|display| display.bounds())) else {
            reply.try_send(Response::Error("no display to show the menu on".into())).ok();
            return;
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(screen)),
            titlebar: None,
            window_background: WindowBackgroundAppearance::Transparent,
            focus: true,
            show: true,
            // Override-redirect, as dmenu and rofi: no border, above everything, and not
            // something the window manager moves or tiles.
            kind: WindowKind::PopUp,
            is_movable: false,
            app_id: Some("nih-menu".into()),
            inactive_frame_interval: None,
            ..Default::default()
        };
        let (outcome_sender, outcome) = async_channel::bounded(1);
        let opened = cx.open_window(options, move |_, cx| cx.new(|cx| Menu::new(spec, outcome_sender, cx)));
        let window = match opened.await {
            Ok(window) => window,
            Err(error) => {
                reply.try_send(Response::Error(format!("cannot open the menu window: {error}"))).ok();
                return;
            }
        };
        let commands = self.commands.clone();
        cx.spawn(async move |_| {
            if let Ok(outcome) = outcome.recv().await {
                commands.send(Command::Ended(outcome)).await.ok();
            }
        })
        .detach();
        self.current = Some(Current { window, reply, mode: request.mode, entries, terminal: config.terminal });
    }

    fn entries(&self, request: &Request, config: &Config) -> Result<Vec<Entry>, String> {
        let cached = |pick: fn(&Caches) -> Option<Arc<Vec<Entry>>>| pick(&self.caches.lock().unwrap());
        let apps = || cached(|caches| caches.apps.clone()).unwrap_or_else(|| Arc::new(sources::apps::load(config.icon_theme.as_deref())));
        Ok(match request.mode {
            Mode::Dmenu => sources::dmenu(request.items.clone()),
            Mode::Apps => apps().as_ref().clone(),
            Mode::Run => cached(|caches| caches.run.clone()).map_or_else(sources::run::load, |run| run.as_ref().clone()),
            Mode::Windows => sources::windows::load(&apps())?,
        })
    }

    fn ended(&mut self, outcome: Outcome) {
        let Some(current) = self.current.take() else {
            return;
        };
        // First, so a launched program or a focused window gets the keyboard.
        x11::release_keyboard();
        let response = match self.act(&current, outcome) {
            Ok(Some(text)) => Response::Selected(text),
            Ok(None) => Response::Cancelled,
            Err(error) => Response::Error(error),
        };
        current.reply.try_send(response).ok();
        // Pick up applications installed or removed meanwhile, for the next menu.
        if matches!(current.mode, Mode::Apps | Mode::Run | Mode::Windows) {
            let icon_theme = Config::load(&self.config_path).ok().and_then(|config| config.icon_theme);
            refresh(&self.caches, icon_theme);
        }
    }

    /// Do what the menu's outcome asks. Returns the text chosen, or `None` for nothing.
    fn act(&mut self, current: &Current, outcome: Outcome) -> Result<Option<String>, String> {
        let terminal = current.terminal.as_deref();
        let maybe_in_terminal =
            |argv: Vec<String>, wanted: bool| if wanted { launch::in_terminal(argv, terminal) } else { Ok(argv) };
        match outcome {
            Outcome::Cancelled => Ok(None),
            Outcome::Chosen { index, terminal: wanted } => {
                let entry = &current.entries[index];
                match &entry.action {
                    Action::Print(text) => Ok(Some(text.clone())),
                    Action::Launch { id, argv, terminal: needs_terminal, directory } => {
                        launch::spawn(&maybe_in_terminal(argv.clone(), *needs_terminal || wanted)?, directory.as_deref())?;
                        self.history.record(current.mode, id);
                        Ok(Some(entry.label.to_string()))
                    }
                    Action::Run(command) => {
                        launch::spawn(&maybe_in_terminal(launch::shell(command), wanted)?, None)?;
                        self.history.record(current.mode, command);
                        Ok(Some(command.clone()))
                    }
                    Action::Focus(window) => {
                        sources::windows::focus(*window)?;
                        Ok(Some(entry.label.to_string()))
                    }
                }
            }
            Outcome::Typed { text, terminal: wanted } => {
                if text.trim().is_empty() {
                    return Ok(None);
                }
                match current.mode {
                    Mode::Dmenu => Ok(Some(text)),
                    // Typed text runs as a command line, as dmenu_run does.
                    Mode::Run | Mode::Apps => {
                        launch::spawn(&maybe_in_terminal(launch::shell(&text), wanted)?, None)?;
                        if current.mode == Mode::Run {
                            self.history.record(Mode::Run, &text);
                        }
                        Ok(Some(text))
                    }
                    Mode::Windows => Ok(None),
                }
            }
        }
    }
}

/// Pick the font: the configured one if installed, otherwise Geist (shadcn/ui's typeface,
/// or its Nerd Font build), otherwise the system UI font if it has a bold face.
fn choose_font(cx: &App, configured: Option<&str>) -> SharedString {
    const SYSTEM: &str = ".SystemUIFont";
    const PREFERRED: [&str; 3] = ["Geist", "GeistMono Nerd Font Propo", "GeistMono Nerd Font"];
    const FALLBACKS: [&str; 5] = ["Inter", "Noto Sans", "Cantarell", "DejaVu Sans", "Liberation Sans"];

    let text_system = cx.text_system();
    let installed = text_system.all_font_names();
    if let Some(family) = configured {
        if installed.iter().any(|name| name == family) {
            return family.to_string().into();
        }
        eprintln!("nih-menud: font {family:?} is not installed, using the default");
    }
    let has_bold = |family: &str| {
        let regular = font(family.to_string());
        let bold = Font { weight: FontWeight::SEMIBOLD, style: FontStyle::Normal, ..regular.clone() };
        text_system.resolve_font(&regular) != text_system.resolve_font(&bold)
    };
    let usable = |family: &&str| installed.iter().any(|name| name == family) && has_bold(family);
    if let Some(family) = PREFERRED.into_iter().find(usable) {
        return family.into();
    }
    if has_bold(SYSTEM) {
        return SYSTEM.into();
    }
    FALLBACKS.into_iter().find(usable).unwrap_or(SYSTEM).into()
}

/// An invisible window, opened once at start and closed again: the first window pays for
/// setting up the GPU surface, so the first real menu does not.
struct Prewarm;

impl Render for Prewarm {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn prewarm(cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(-64.), px(-64.)), size(px(1.), px(1.))))),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        kind: WindowKind::PopUp,
        app_id: Some("nih-menu".into()),
        ..Default::default()
    };
    let opening = cx.open_window(options, |_, cx| cx.new(|_| Prewarm));
    cx.spawn(async move |cx| {
        let Ok(window) = opening.await else {
            return;
        };
        cx.background_executor().timer(Duration::from_millis(500)).await;
        window.update(cx, |_, window, _| window.remove_window()).ok();
    })
    .detach();
}

/// Answer one client: read its request, wait for the menu, write the outcome.
fn serve(stream: UnixStream, commands: Sender<Command>) {
    let response = match Request::read(&mut BufReader::new(&stream)) {
        Err(error) => Response::Error(error),
        Ok(request) => {
            let (reply, answer) = async_channel::bounded(1);
            if commands.send_blocking(Command::Open(request, reply)).is_err() {
                Response::Error("the daemon is shutting down".into())
            } else {
                answer.recv_blocking().unwrap_or(Response::Error("the daemon is shutting down".into()))
            }
        }
    };
    let mut writer = &stream;
    response.write(&mut writer).ok();
}

fn fail(message: &str) -> ! {
    eprintln!("nih-menud: {message}");
    std::process::exit(1);
}

fn main() {
    let mut config_path = Config::default_path();
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-c" | "--config" => {
                config_path = arguments.next().map(PathBuf::from).unwrap_or_else(|| fail("--config needs a path"))
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            "-V" | "--version" => {
                println!("nih-menud {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            other => fail(&format!("unknown argument {other:?}\n\n{USAGE}")),
        }
    }

    let socket = protocol::socket_path();
    if UnixStream::connect(&socket).is_ok() {
        fail(&format!("already running ({} answers)", socket.display()));
    }
    // Left behind by a daemon that did not exit cleanly.
    std::fs::remove_file(&socket).ok();
    let listener = UnixListener::bind(&socket).unwrap_or_else(|error| fail(&format!("cannot listen on {}: {error}", socket.display())));

    // A broken configuration is reported when a menu opens; here only the icon theme matters.
    let config = Config::load(&config_path).unwrap_or_else(|error| {
        eprintln!("nih-menud: {error}");
        Config::default()
    });
    let caches = SharedCaches::default();
    refresh(&caches, config.icon_theme.clone());

    let (commands, inbox) = async_channel::unbounded::<Command>();
    let daemon = Daemon { config_path, caches, history: History::load(), current: None, commands: commands.clone() };

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let commands = commands.clone();
            std::thread::spawn(move || serve(stream, commands));
        }
    });

    application().with_assets(Assets).with_quit_mode(QuitMode::Explicit).run(move |cx: &mut App| {
        input::bind_keys(cx);
        menu::bind_keys(cx);
        prewarm(cx);
        cx.spawn(async move |cx| daemon.run(inbox, cx).await).detach();
    });
}
