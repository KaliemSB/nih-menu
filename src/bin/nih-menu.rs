//! `nih-menu`: what scripts and key bindings run. Reads the items, hands them to the
//! daemon, which draws the menu, and prints the choice. Starts the daemon if needed.

// Shared with the daemon, which uses the other half: reading requests, writing answers.
#[allow(dead_code)]
#[path = "../protocol.rs"]
mod protocol;

use std::io::{BufReader, Read};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use protocol::{Mode, Request, Response};

const USAGE: &str = "\
Usage: nih-menu [OPTIONS]
       ls | nih-menu -p 'Open'
       nih-menu -show apps

A menu that looks like the shadcn/ui command menu. Without -show, items are read from
standard input and the one chosen is printed, as dmenu does.

Options:
  -show MODE        apps (or drun), run, windows (or window), dmenu
  -p, --prompt TEXT text shown in the empty search field
  -l, --lines N     show at most N rows
  -q, --query TEXT  start with this text in the search field
  -h, --help        print this help
  -v, --version     print the version

dmenu's other options (-i, -b, -fn, -nb, -nf, -sb, -sf, -m, -w) are accepted and
ignored, so existing scripts keep working; search is always case-insensitive unless
the query has capitals.

Keys: Up/Down or Ctrl+P/N move, Enter chooses, Shift+Enter uses the typed text as
is, Ctrl+Enter runs in a terminal (apps, run), Escape closes.

Exit status: 0 chosen, 1 closed without a choice, 2 error.";

fn fail(message: &str) -> ExitCode {
    eprintln!("nih-menu: {message}");
    ExitCode::from(2)
}

fn parse_arguments() -> Result<Request, String> {
    let mut request = Request::default();
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut value = |name: &str| arguments.next().ok_or_else(|| format!("{name} needs a value"));
        match argument.as_str() {
            "-show" | "--show" | "-modi" => {
                let mode = value(&argument)?;
                request.mode = Mode::parse(&mode).ok_or_else(|| format!("unknown mode {mode:?}"))?;
            }
            "-dmenu" | "--dmenu" => request.mode = Mode::Dmenu,
            "-p" | "--prompt" => request.prompt = Some(value(&argument)?),
            "-l" | "--lines" => {
                let lines = value(&argument)?;
                request.lines = Some(lines.parse().map_err(|_| format!("{argument}: {lines:?} is not a number"))?);
            }
            "-q" | "--query" | "-filter" => request.query = Some(value(&argument)?),
            // dmenu options that do not apply.
            "-i" | "-b" | "-f" | "-c" => {}
            "-fn" | "-nb" | "-nf" | "-sb" | "-sf" | "-m" | "-w" => {
                value(&argument)?;
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "-v" | "--version" => {
                println!("nih-menu {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => return Err(format!("unknown option {other:?}\n\n{USAGE}")),
        }
    }
    Ok(request)
}

/// The daemon next to this program, as installed together, or the one on PATH.
fn daemon_program() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|me| Some(me.parent()?.join("nih-menud")))
        .filter(|path| path.exists())
        .unwrap_or_else(|| PathBuf::from("nih-menud"))
}

/// Where a daemon started from here writes its messages: `$XDG_STATE_HOME/nih-menu/daemon.log`,
/// not the terminal of whichever script happened to start it.
fn daemon_log() -> Stdio {
    let path = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .map(|base| base.join("nih-menu"));
    let file = path.and_then(|directory| {
        std::fs::create_dir_all(&directory).ok()?;
        std::fs::File::create(directory.join("daemon.log")).ok()
    });
    file.map_or_else(Stdio::null, Stdio::from)
}

/// Connect to the daemon, starting it first if nothing answers.
fn connect() -> Result<UnixStream, String> {
    let socket = protocol::socket_path();
    if let Ok(stream) = UnixStream::connect(&socket) {
        return Ok(stream);
    }
    let program = daemon_program();
    Command::new(&program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(daemon_log())
        // Its own session, so it outlives this client and the terminal.
        .process_group(0)
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", program.display()))?;
    // The first start sets up the GPU, which takes a moment.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match UnixStream::connect(&socket) {
            Ok(stream) => return Ok(stream),
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(format!("the daemon did not start ({error})")),
        }
    }
}

fn main() -> ExitCode {
    let mut request = match parse_arguments() {
        Ok(request) => request,
        Err(message) => return fail(&message),
    };
    if request.mode == Mode::Dmenu {
        let mut input = String::new();
        if let Err(error) = std::io::stdin().read_to_string(&mut input) {
            return fail(&format!("cannot read standard input: {error}"));
        }
        request.items = input.lines().map(str::to_string).collect();
    }

    let stream = match connect() {
        Ok(stream) => stream,
        Err(message) => return fail(&message),
    };
    let mut writer = &stream;
    if let Err(error) = request.write(&mut writer) {
        return fail(&format!("cannot talk to the daemon: {error}"));
    }
    stream.shutdown(std::net::Shutdown::Write).ok();

    let mut reader = BufReader::new(&stream);
    match Response::read(&mut reader) {
        Ok(Response::Selected(text)) => {
            if request.mode == Mode::Dmenu {
                println!("{text}");
            }
            ExitCode::SUCCESS
        }
        Ok(Response::Cancelled) => ExitCode::from(1),
        Ok(Response::Error(message)) | Err(message) => fail(&message),
    }
}
