//! Finding commands in the palette.

use crate::protocol::CommandInfo;

/// Indexes of the commands matching `query`, best first. Every word of the
/// query must match the title, group or keywords: as a substring, or failing
/// that as letters in order ("opset" finds "Open settings").
pub fn rank(query: &str, commands: &[CommandInfo]) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut scored: Vec<(i32, usize)> = commands
        .iter()
        .enumerate()
        .filter_map(|(i, c)| score(&words, c).map(|s| (s, i)))
        .collect();
    // Best score first; ties keep the order commands were added in.
    scored.sort_by_key(|&(s, i)| (-s, i));
    scored.into_iter().map(|(_, i)| i).collect()
}

fn score(words: &[String], c: &CommandInfo) -> Option<i32> {
    let title = c.title.to_lowercase();
    let group = c.group.to_lowercase();
    let keywords = c.keywords.join(" ").to_lowercase();
    let mut total = 0;
    for w in words {
        total += if let Some(at) = title.find(w.as_str()) {
            let word_start = at == 0 || !title.as_bytes()[at - 1].is_ascii_alphanumeric();
            if word_start { 100 } else { 60 }
        } else if group.contains(w.as_str()) {
            40
        } else if keywords.contains(w.as_str()) {
            35
        } else if in_order(w, &title) {
            10
        } else {
            return None;
        };
    }
    Some(total)
}

/// The letters of `needle` in order in `hay`, starting at the start of a word.
fn in_order(needle: &str, hay: &str) -> bool {
    let mut chars = needle.chars();
    let Some(first) = chars.next() else {
        return true;
    };
    let rest: Vec<char> = chars.collect();
    hay.match_indices(first)
        .filter(|&(at, _)| at == 0 || !hay.as_bytes()[at - 1].is_ascii_alphanumeric())
        .any(|(at, _)| {
            let mut after = hay[at + first.len_utf8()..].chars();
            rest.iter().all(|n| after.any(|h| h == *n))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands() -> Vec<CommandInfo> {
        vec![
            CommandInfo::new("a", "Ashcord", "Show what Ashcord changed").keywords(&["status"]),
            CommandInfo::new("b", "Ashcord", "Open Ashcord Settings").keywords(&["preferences"]),
            CommandInfo::new("c", "Ashcord", "Open the log"),
            CommandInfo::new("d", "CustomRPC", "Reconnect rich presence"),
        ]
    }

    #[test]
    fn ranks_commands() {
        let c = commands();
        assert_eq!(rank("", &c), vec![0, 1, 2, 3]);
        assert_eq!(rank("settings", &c), vec![1]);
        assert_eq!(rank("open", &c), vec![1, 2]);
        assert_eq!(rank("prefs", &c), Vec::<usize>::new());
        assert_eq!(rank("preferences", &c), vec![1]);
        assert_eq!(rank("status", &c), vec![0]);
        assert_eq!(rank("rpc", &c), vec![3]);
        assert_eq!(rank("opset", &c), vec![1]);
        assert_eq!(rank("open log", &c), vec![2]);
        assert_eq!(rank("zzz", &c), Vec::<usize>::new());
    }
}
