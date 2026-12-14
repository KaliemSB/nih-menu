//! Starting programs, detached from the daemon.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// Terminals tried, in order, when the configuration names none, with the arguments
/// that make each run a command.
const TERMINALS: [&[&str]; 7] = [
    &["kitty"],
    &["alacritty", "-e"],
    &["foot"],
    &["wezterm", "start", "--"],
    &["ghostty", "-e"],
    &["i3-sensible-terminal", "-e"],
    &["xterm", "-e"],
];

/// Start `argv` in its own process group, with the home directory (or `directory`) as its
/// working directory. A thread waits for it, so it leaves no zombie behind.
pub fn spawn(argv: &[String], directory: Option<&Path>) -> Result<(), String> {
    let (program, arguments) = argv.split_first().ok_or("nothing to run")?;
    let mut command = Command::new(program);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    let home = std::env::var_os("HOME");
    if let Some(directory) = directory.filter(|directory| directory.is_dir()) {
        command.current_dir(directory);
    } else if let Some(home) = &home {
        command.current_dir(home);
    }
    let mut child = command.spawn().map_err(|error| format!("cannot run {program}: {error}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Run a command line with `sh -c`, so it may have arguments, pipes and `~`.
pub fn shell(command_line: &str) -> Vec<String> {
    vec!["sh".into(), "-c".into(), command_line.into()]
}

/// `argv` made to run inside a terminal.
pub fn in_terminal(argv: Vec<String>, configured: Option<&[String]>) -> Result<Vec<String>, String> {
    let prefix: Vec<String> = match configured {
        Some(prefix) => prefix.to_vec(),
        None => TERMINALS
            .iter()
            .find(|candidate| on_path(candidate[0]))
            .map(|candidate| candidate.iter().map(|word| word.to_string()).collect())
            .ok_or("no terminal found; set `terminal` in the configuration")?,
    };
    Ok(prefix.into_iter().chain(argv).collect())
}

pub fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).any(|directory| directory.join(program).is_file()))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configured_terminal_comes_first() {
        let prefix = ["alacritty".to_string(), "-e".to_string()];
        let argv = in_terminal(vec!["htop".into()], Some(&prefix)).unwrap();
        assert_eq!(argv, ["alacritty", "-e", "htop"]);
    }

    #[test]
    fn command_lines_go_through_the_shell() {
        assert_eq!(shell("ls ~ | wc -l"), ["sh", "-c", "ls ~ | wc -l"]);
    }
}
