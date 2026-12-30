//! Tags of notes: those in the text, like `#reading`, and those in the properties at the top,
//! where the tag list adds and removes them.
use crate::markdown::{self, Block};
use std::ops::Range;

/// All tags of a note without their `#`, each once.
pub fn tags(text: &str) -> Vec<String> {
    let unix;
    let text = if text.contains("\r\n") {
        unix = text.replace("\r\n", "\n");
        &unix
    } else {
        text
    };
    let mut found: Vec<String> = Vec::new();
    // Most notes are ruled out without taking them apart.
    let hashes = text.match_indices('#').any(|(at, _)| {
        let before = text[..at].chars().next_back().is_none_or(char::is_whitespace);
        before && text[at + 1..].starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
    });
    if !hashes && !text.starts_with("---\n") {
        return found;
    }
    let contexts = markdown::contexts(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut add = |tag: String| {
        if valid(&tag) && !found.iter().any(|other| same(other, &tag)) {
            found.push(tag);
        }
    };
    if let Some(entry) = entry(&lines, &contexts) {
        entry.items.iter().for_each(|item| add(clean(item)));
    }
    for (line, context) in lines.iter().zip(&contexts) {
        if matches!(context.block, Block::Normal | Block::Quote { .. } | Block::Table { .. }) && line.contains('#') {
            markdown::line_tags(line).into_iter().for_each(&mut add);
        }
    }
    found
}

pub fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Whether a note tagged `tag` belongs to `chosen`: `project/garden` also belongs to `project`.
pub fn belongs(tag: &str, chosen: &str) -> bool {
    let (tag, chosen) = (tag.to_lowercase(), chosen.to_lowercase());
    tag.strip_prefix(&chosen).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Makes a tag of what someone typed: `#To do` becomes `To-do`.
pub fn make(typed: &str) -> Option<String> {
    let words: Vec<_> = typed.trim().trim_start_matches('#').split_whitespace().collect();
    let tag = words.join("-");
    valid(&tag).then_some(tag)
}

fn valid(tag: &str) -> bool {
    let good = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/');
    tag.chars().all(good)
        && tag.chars().any(|c| !c.is_ascii_digit())
        && tag.split('/').all(|part| !part.is_empty())
}

/// The lines of the properties that say which tags there are.
struct Entry {
    lines: Range<usize>,
    /// As they are written.
    items: Vec<String>,
    /// One in each line instead of all behind the name.
    block: bool,
    /// Whether it is simple enough to be changed.
    plain: bool,
}

fn clean(item: &str) -> String {
    item.trim().trim_matches(['"', '\'']).trim().trim_start_matches('#').to_string()
}

fn entry(lines: &[&str], contexts: &[markdown::Context]) -> Option<Entry> {
    let front = contexts.first().filter(|context| context.block == Block::Front)?.group.clone();
    let inner = front.start + 1..front.end - 1;
    let is_name = |line: &str| line.split_once(':').is_some_and(|(name, _)| matches!(name, "tags" | "tag" | "Tags" | "Tag"));
    let first = inner.clone().find(|line| is_name(lines[*line]))?;
    let value = lines[first].split_once(':')?.1.trim();
    let item = |line: usize| lines[line].trim_start().strip_prefix('-').filter(|rest| rest.is_empty() || rest.starts_with(' '));
    let end = (first + 1..inner.end).find(|line| item(*line).is_none()).unwrap_or(inner.end);
    if value.is_empty() && end > first + 1 {
        let items = (first + 1..end).filter_map(item).map(|item| item.trim().to_string()).collect();
        return Some(Entry { lines: first..end, items, block: true, plain: true });
    }
    let list = value.strip_prefix('[');
    let closed = list.and_then(|list| list.strip_suffix(']'));
    let split = |text: &str, at: &dyn Fn(char) -> bool| -> Vec<String> {
        text.split(at).map(|item| item.trim().to_string()).filter(|item| !item.is_empty()).collect()
    };
    let items = match list {
        Some(list) => split(closed.unwrap_or(list), &|c| c == ','),
        None => split(value, &|c| c == ',' || c.is_whitespace()),
    };
    let plain = list.is_some() == closed.is_some() && !value.contains(" #");
    Some(Entry { lines: first..first + 1, items, block: false, plain })
}

/// The change that adds a tag to the properties of a note, or takes it out of them. `None` if
/// there is nothing to do, or no safe way to do it.
pub fn change(text: &str, tag: &str, on: bool) -> Option<(Range<usize>, String)> {
    let contexts = markdown::contexts(text);
    let starts = markdown::line_starts(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let has_front = contexts.first().is_some_and(|context| context.block == Block::Front);
    let Some(mut entry) = entry(&lines, &contexts) else {
        return on.then(|| match has_front {
            true => {
                let close = starts[contexts[0].group.end - 1];
                (close..close, format!("tags: [{tag}]\n"))
            }
            false => (0..0, format!("---\ntags: [{tag}]\n---\n")),
        });
    };
    let known = entry.items.iter().any(|item| same(&clean(item), tag));
    if !entry.plain || known == on {
        return None;
    }
    let range = starts[entry.lines.start]..starts[entry.lines.end];
    if entry.block {
        if on {
            let last = lines[entry.lines.end - 1];
            let indent = &last[..last.len() - last.trim_start().len()];
            return Some((range.end..range.end, format!("{indent}- {tag}\n")));
        }
        if entry.items.len() > 1 {
            let at = entry.items.iter().position(|item| same(&clean(item), tag))? + entry.lines.start + 1;
            return Some((starts[at]..starts[at + 1], String::new()));
        }
    }
    entry.items.retain(|item| !same(&clean(item), tag));
    if on {
        entry.items.push(tag.to_string());
    }
    if entry.items.is_empty() {
        // Properties with nothing in them go too.
        let front = contexts[0].group.clone();
        let alone = entry.lines.len() == front.len() - 2;
        let all = 0..starts.get(front.end).copied().unwrap_or(text.len());
        return Some((if alone { all } else { range }, String::new()));
    }
    let name = lines[entry.lines.start].split(':').next()?;
    Some((range, format!("{name}: [{}]\n", entry.items.join(", "))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_found_where_they_count() {
        let text = "---\ntitle: x\ntags: [todo, \"b c\", '#Home/garden']\n---\n# Title #one\n- #two, #Todo #12 a#no\n\
            > see #three\n`#code` [x](http://a.b/#no) [[Note#no]] \\#no\n```\n#no\n```\n| #four | b |\n| --- | --- |\n";
        assert_eq!(tags(text), ["todo", "Home/garden", "one", "two", "three", "four"]);
        assert_eq!(tags(&text.replace('\n', "\r\n")), tags(text));
        assert_eq!(tags("---\ntags:\n  - a\n  - b\nx: 1\n---\n"), ["a", "b"]);
        assert_eq!(tags("---\ntags: a, b c\n---\n"), ["a", "b", "c"]);
        assert_eq!(tags("---\ntags:\n---\n"), [""; 0]);
        assert_eq!(tags("# Title\n## Other"), [""; 0]);
    }

    #[test]
    fn typed_words_become_tags() {
        assert_eq!(make(" #To do ").as_deref(), Some("To-do"));
        assert_eq!(make("été/2026").as_deref(), Some("été/2026"));
        assert!([" ", "#", "12", "a,b", "a//b", "/a"].iter().all(|typed| make(typed).is_none()));
        assert!(belongs("Project/a", "project") && belongs("a", "A") && !belongs("projects", "project"));
    }

    #[test]
    fn tags_are_added_and_removed() {
        let apply = |text: &str, tag: &str, on: bool| {
            let (range, new) = change(text, tag, on)?;
            let mut text = text.to_string();
            text.replace_range(range, &new);
            Some(text)
        };
        // Added, and taken away again without a trace.
        for (before, after) in [
            ("text", "---\ntags: [x]\n---\ntext"),
            ("", "---\ntags: [x]\n---\n"),
            ("---\na: 1\n---\ntext", "---\na: 1\ntags: [x]\n---\ntext"),
            ("---\ntags: [a, \"b\"]\n---\n", "---\ntags: [a, \"b\", x]\n---\n"),
            ("---\ntags:\n  - a\nb: 1\n---\n", "---\ntags:\n  - a\n  - x\nb: 1\n---\n"),
        ] {
            assert_eq!(apply(before, "x", true).as_deref(), Some(after));
            assert_eq!(apply(after, "X", false).as_deref(), Some(before));
            assert_eq!((apply(after, "x", true), apply(before, "x", false)), (None, None));
        }
        assert_eq!(apply("---\ntags: \n---\n", "x", true).unwrap(), "---\ntags: [x]\n---\n");
        assert_eq!(apply("---\ntags: a b\n---\n", "a", false).unwrap(), "---\ntags: [b]\n---\n");
        assert_eq!(apply("---\ntags:\n- x\nb: 1\n---\n", "x", false).unwrap(), "---\nb: 1\n---\n");
        // A list over several lines is left alone.
        assert_eq!(apply("---\ntags: [a,\n b]\n---\n", "x", true), None);
    }
}
