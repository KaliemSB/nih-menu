//! What the client and the daemon say to each other over a Unix socket.
//!
//! Plain text, so the client needs nothing beyond the standard library:
//!
//! ```text
//! nih-menu 1          request: a header line,
//! mode dmenu          then settings, one per line,
//! prompt Pick one
//! lines 10
//!                     an empty line,
//! first item          then, in dmenu mode, the items, one per line.
//! second item
//! ```
//!
//! The daemon answers `selected` and the chosen text on the next line, `cancelled`, or
//! `error` and a message.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

pub const HEADER: &str = "nih-menu 1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Items from standard input; the choice is printed.
    #[default]
    Dmenu,
    /// Desktop applications.
    Apps,
    /// Programs on PATH.
    Run,
    /// Open windows.
    Windows,
}

impl Mode {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "dmenu" => Some(Self::Dmenu),
            "apps" | "drun" => Some(Self::Apps),
            "run" => Some(Self::Run),
            "windows" | "window" => Some(Self::Windows),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dmenu => "dmenu",
            Self::Apps => "apps",
            Self::Run => "run",
            Self::Windows => "windows",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub mode: Mode,
    /// Shown in the empty search field.
    pub prompt: Option<String>,
    /// How many rows the list shows at most.
    pub lines: Option<usize>,
    /// Text the search field starts with.
    pub query: Option<String>,
    pub items: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Response {
    Selected(String),
    Cancelled,
    Error(String),
}

/// `$XDG_RUNTIME_DIR/nih-menu.sock`, or one per user under /tmp without it.
pub fn socket_path() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => PathBuf::from(dir).join("nih-menu.sock"),
        None => {
            let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
            PathBuf::from(format!("/tmp/nih-menu-{user}.sock"))
        }
    }
}

/// One line of a setting: no line breaks may get in.
fn single_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

impl Request {
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        writeln!(out, "{HEADER}")?;
        writeln!(out, "mode {}", self.mode.name())?;
        if let Some(prompt) = &self.prompt {
            writeln!(out, "prompt {}", single_line(prompt))?;
        }
        if let Some(lines) = self.lines {
            writeln!(out, "lines {lines}")?;
        }
        if let Some(query) = &self.query {
            writeln!(out, "query {}", single_line(query))?;
        }
        writeln!(out)?;
        for item in &self.items {
            writeln!(out, "{}", single_line(item))?;
        }
        out.flush()
    }

    pub fn read(input: &mut impl BufRead) -> Result<Self, String> {
        let mut lines = input.lines();
        let mut next = || -> Result<Option<String>, String> {
            lines.next().transpose().map_err(|error| error.to_string())
        };
        if next()?.as_deref() != Some(HEADER) {
            return Err("not a nih-menu request, or from a different version".into());
        }
        let mut request = Request::default();
        while let Some(line) = next()? {
            if line.is_empty() {
                break;
            }
            let (key, value) = line.split_once(' ').unwrap_or((&line, ""));
            match key {
                "mode" => request.mode = Mode::parse(value).ok_or_else(|| format!("unknown mode {value:?}"))?,
                "prompt" => request.prompt = Some(value.to_string()),
                "lines" => request.lines = Some(value.parse().map_err(|_| format!("lines: {value:?} is not a number"))?),
                "query" => request.query = Some(value.to_string()),
                // Settings from newer clients are skipped.
                _ => {}
            }
        }
        while let Some(line) = next()? {
            request.items.push(line);
        }
        Ok(request)
    }
}

impl Response {
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Selected(text) => writeln!(out, "selected\n{text}")?,
            Self::Cancelled => writeln!(out, "cancelled")?,
            Self::Error(message) => writeln!(out, "error\n{}", single_line(message))?,
        }
        out.flush()
    }

    pub fn read(input: &mut impl BufRead) -> Result<Self, String> {
        let mut status = String::new();
        input.read_line(&mut status).map_err(|error| error.to_string())?;
        let mut rest = String::new();
        input.read_line(&mut rest).map_err(|error| error.to_string())?;
        let rest = rest.strip_suffix('\n').unwrap_or(&rest).to_string();
        match status.trim_end() {
            "selected" => Ok(Self::Selected(rest)),
            "cancelled" => Ok(Self::Cancelled),
            "error" => Ok(Self::Error(rest)),
            "" => Err("the daemon closed the connection without an answer".into()),
            other => Err(format!("unexpected answer {other:?}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_survive_the_trip() {
        let request = Request {
            mode: Mode::Dmenu,
            prompt: Some("Pick\none".into()),
            lines: Some(5),
            query: Some("fi".into()),
            items: vec!["firefox".into(), "".into(), "files with spaces".into()],
        };
        let mut bytes = Vec::new();
        request.write(&mut bytes).unwrap();
        let read = Request::read(&mut bytes.as_slice()).unwrap();
        assert_eq!(read.prompt.as_deref(), Some("Pick one"));
        assert_eq!(read, Request { prompt: Some("Pick one".into()), ..request });
    }

    #[test]
    fn responses_survive_the_trip() {
        for response in [Response::Selected("a b".into()), Response::Cancelled, Response::Error("no".into())] {
            let mut bytes = Vec::new();
            response.write(&mut bytes).unwrap();
            assert_eq!(Response::read(&mut bytes.as_slice()).unwrap(), response);
        }
    }

    #[test]
    fn other_versions_are_refused() {
        assert!(Request::read(&mut "nih-menu 2\n\n".as_bytes()).is_err());
    }
}
