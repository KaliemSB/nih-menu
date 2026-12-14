//! Fuzzy matching and ranking, with the matcher of the Helix editor.
//!
//! Queries follow fzf's syntax: words match in any order, `^word` at the start, `word$` at
//! the end, `'word` exactly, `!word` excludes. Capitals make the match case-sensitive.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::entry::Entry;

#[derive(Clone, Debug, PartialEq)]
pub struct Matched {
    /// Index into the entries.
    pub index: usize,
    /// Byte ranges of the label that matched, for highlighting.
    pub highlights: Vec<std::ops::Range<usize>>,
}

/// The entries that match `query`, best first. `bonus` is added to every score; with an
/// empty query it alone orders the entries. Ties keep the entries' own order.
pub fn filter(entries: &[Entry], query: &str, bonus: &[u32]) -> Vec<Matched> {
    let bonus_of = |index: usize| bonus.get(index).copied().unwrap_or(0);
    if query.trim().is_empty() {
        let mut all: Vec<usize> = (0..entries.len()).collect();
        all.sort_by_key(|&index| std::cmp::Reverse(bonus_of(index)));
        return all.into_iter().map(|index| Matched { index, highlights: Vec::new() }).collect();
    }

    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buffer = Vec::new();
    let mut indices = Vec::new();
    let mut scored: Vec<(u32, Matched)> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        indices.clear();
        let label = Utf32Str::new(&entry.label, &mut buffer);
        let (score, highlights) = match pattern.indices(label, &mut matcher, &mut indices) {
            Some(score) => (score, char_ranges(&entry.label, &mut indices)),
            None if entry.keywords.is_empty() => continue,
            None => {
                // Found by its keywords only: ranked below a label match of the same quality.
                let keywords = Utf32Str::new(&entry.keywords, &mut buffer);
                match pattern.score(keywords, &mut matcher) {
                    Some(score) => (score * 3 / 4, Vec::new()),
                    None => continue,
                }
            }
        };
        scored.push((score + bonus_of(index), Matched { index, highlights }));
    }
    // Stable, so equal scores keep the entries' order.
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, matched)| matched).collect()
}

/// Byte ranges of `text` for the matcher's character indices, merged where adjacent.
fn char_ranges(text: &str, indices: &mut Vec<u32>) -> Vec<std::ops::Range<usize>> {
    indices.sort_unstable();
    indices.dedup();
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut wanted = indices.iter().peekable();
    for (position, (byte, character)) in text.char_indices().enumerate() {
        if wanted.peek().is_none() {
            break;
        }
        if **wanted.peek().unwrap() as usize != position {
            continue;
        }
        wanted.next();
        let end = byte + character.len_utf8();
        match ranges.last_mut() {
            Some(last) if last.end == byte => last.end = end,
            _ => ranges.push(byte..end),
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::Action;

    fn entries(labels: &[&str]) -> Vec<Entry> {
        labels.iter().map(|label| Entry::text(label.to_string(), Action::Print(label.to_string()))).collect()
    }

    fn labels(entries: &[Entry], matched: &[Matched]) -> Vec<String> {
        matched.iter().map(|m| entries[m.index].label.to_string()).collect()
    }

    #[test]
    fn best_matches_come_first() {
        let entries = entries(&["Files", "Firefox", "LibreOffice Writer", "foot"]);
        // "LibreOf-fi-ce W-r-it-e-r" matches too, far below.
        let matched = filter(&entries, "fire", &[]);
        assert_eq!(labels(&entries, &matched), ["Firefox", "LibreOffice Writer"]);
        assert_eq!(matched[0].highlights, [0..4]);
        let matched = filter(&entries, "fo", &[]);
        assert_eq!(labels(&entries, &matched)[0], "foot");
    }

    #[test]
    fn an_empty_query_keeps_the_order_unless_history_says_otherwise() {
        let entries = entries(&["a", "b", "c"]);
        assert_eq!(labels(&entries, &filter(&entries, "", &[])), ["a", "b", "c"]);
        assert_eq!(labels(&entries, &filter(&entries, " ", &[0, 5, 1])), ["b", "c", "a"]);
    }

    #[test]
    fn keywords_find_entries_without_highlights() {
        let mut found = entries(&["Firefox"]);
        found[0].keywords = "web browser internet".into();
        let matched = filter(&found, "browser", &[]);
        assert_eq!(matched.len(), 1);
        assert!(matched[0].highlights.is_empty());
    }

    #[test]
    fn highlights_are_byte_ranges_of_the_label() {
        let entries = entries(&["São Paulo"]);
        let matched = filter(&entries, "sp", &[]);
        let label = entries[0].label.as_ref();
        let picked: String = matched[0].highlights.iter().map(|range| &label[range.clone()]).collect();
        assert_eq!(picked, "SP");
    }

    #[test]
    fn fzf_syntax_works() {
        let entries = entries(&["firefox", "foot", "thunderbird"]);
        assert_eq!(labels(&entries, &filter(&entries, "!fire f", &[])), ["foot"]);
        assert_eq!(labels(&entries, &filter(&entries, "^th", &[])), ["thunderbird"]);
    }
}
