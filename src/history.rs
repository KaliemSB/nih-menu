//! How often each application and command was chosen, so frequent ones rank first.
//! Kept in `$XDG_STATE_HOME/nih-menu/history` as `mode<TAB>count<TAB>key` lines.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::protocol::Mode;

#[derive(Debug, Default)]
pub struct History {
    counts: HashMap<(Mode, String), u32>,
    path: Option<PathBuf>,
}

impl History {
    pub fn load() -> Self {
        let path = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
            .map(|base| base.join("nih-menu").join("history"));
        let text = path.as_ref().and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default();
        Self { counts: parse(&text), path }
    }

    pub fn count(&self, mode: Mode, key: &str) -> u32 {
        self.counts.get(&(mode, key.to_string())).copied().unwrap_or(0)
    }

    /// Score added for being chosen `count` times: grows quickly at first, then slowly, so
    /// a good match still beats a habit.
    pub fn bonus(count: u32) -> u32 {
        ((count as f32).ln_1p() * 12.).round() as u32
    }

    pub fn record(&mut self, mode: Mode, key: &str) {
        *self.counts.entry((mode, key.to_string())).or_default() += 1;
        let Some(path) = &self.path else {
            return;
        };
        let mut lines: Vec<String> = self
            .counts
            .iter()
            .map(|((mode, key), count)| format!("{}\t{count}\t{key}", mode.name()))
            .collect();
        lines.sort();
        let text = lines.join("\n") + "\n";
        let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, text));
        if let Err(error) = written {
            eprintln!("nih-menud: cannot save history to {}: {error}", path.display());
        }
    }
}

fn parse(text: &str) -> HashMap<(Mode, String), u32> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, '\t');
            let mode = Mode::parse(fields.next()?)?;
            let count = fields.next()?.parse().ok()?;
            Some(((mode, fields.next()?.to_string()), count))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_and_bad_ones_skipped() {
        let counts = parse("apps\t3\tfirefox.desktop\nrun\tx\thtop\nnonsense\nrun\t2\tls -la\n");
        assert_eq!(counts.get(&(Mode::Apps, "firefox.desktop".into())), Some(&3));
        assert_eq!(counts.get(&(Mode::Run, "ls -la".into())), Some(&2));
        assert_eq!(counts.len(), 2);
    }

    #[test]
    fn the_bonus_grows_slowly() {
        assert_eq!(History::bonus(0), 0);
        assert!(History::bonus(1) < History::bonus(10));
        assert!(History::bonus(1000) < 100);
    }
}
