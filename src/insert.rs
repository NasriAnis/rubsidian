//! More `impl Editor`: putting Markdown into a note by command, such as headings and code blocks.
use crate::editor::Editor;
use crate::markdown::{self, Block, Marker};
use gpui::Context;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Insert {
    /// What lines start with. Where they all have it already, it is taken away.
    Heading(usize),
    Bullets,
    Numbers,
    Tasks,
    Quote,
    /// Lines of their own.
    CodeBlock,
    MathBlock,
    Callout(&'static str),
    Divider,
    Properties,
    /// Parts of a line.
    Link,
    WebLink,
    Picture,
    Tag,
    /// The same characters on both sides of the selection.
    Wrap(&'static str),
}

/// Where the part of a line starts that quotes and list or heading marks come before, and where
/// the text itself does.
fn parts(line: &str) -> (usize, usize) {
    let quote = if line.trim_start().starts_with('>') { line.len() - line.trim_start_matches(['>', ' ']).len() } else { 0 };
    let rest = &line[quote..];
    let indent = rest.len() - rest.trim_start().len();
    let mark = markdown::heading(rest).map(|level| level + 1).or_else(|| Some(indent + markdown::list_marker(&rest[indent..])?.1));
    (quote, quote + mark.unwrap_or(indent))
}

fn has(line: &str, kind: Insert) -> bool {
    let rest = &line[parts(line).0..];
    let marker = markdown::list_marker(rest.trim_start()).map(|(marker, _)| marker);
    match kind {
        Insert::Heading(level) => markdown::heading(rest) == Some(level),
        Insert::Bullets => matches!(marker, Some(Marker::Bullet)),
        Insert::Numbers => matches!(marker, Some(Marker::Number(_))),
        Insert::Tasks => matches!(marker, Some(Marker::Task(..))),
        Insert::Quote => line.trim_start().starts_with('>'),
        _ => false,
    }
}

/// The start of a line with another mark, and how much of the old start it replaces.
fn marked(line: &str, kind: Insert, on: bool, number: usize) -> (String, usize) {
    let (quote, text) = parts(line);
    if kind == Insert::Quote {
        let first = line.len() - line.trim_start().len();
        return match on {
            true => ("> ".into(), 0),
            false => (line[..first].into(), first + 1 + line[first + 1..].starts_with(' ') as usize),
        };
    }
    let rest = &line[quote..];
    let indent = if matches!(kind, Insert::Heading(_)) { "" } else { &rest[..rest.len() - rest.trim_start().len()] };
    let mark = match kind {
        _ if !on => String::new(),
        Insert::Heading(level) => "#".repeat(level) + " ",
        Insert::Bullets => "- ".into(),
        Insert::Numbers => format!("{number}. "),
        _ => "- [ ] ".into(),
    };
    (format!("{}{indent}{mark}", &line[..quote]), text)
}

impl Editor {
    /// Whether this makes sense where the caret is.
    pub fn can_insert(&self, what: Insert) -> bool {
        if self.reading {
            return false;
        }
        let lines = self.line_of(self.selected.start)..=self.line_of(self.selected.end);
        match what {
            Insert::Properties => true,
            Insert::Link | Insert::WebLink | Insert::Picture | Insert::Tag | Insert::Wrap(_) => {
                let cell = |at| self.cell_at(at).map(|cell| (cell.line, cell.column));
                cell(self.selected.start) == cell(self.selected.end)
                    && lines.clone().all(|line| {
                        matches!(self.contexts[line].block, Block::Normal | Block::Quote { .. } | Block::Table { .. })
                    })
            }
            _ => lines.clone().all(|line| matches!(self.contexts[line].block, Block::Normal | Block::Quote { .. })),
        }
    }

    pub(crate) fn insert_markdown(&mut self, what: Insert, cx: &mut Context<Self>) {
        if !self.can_insert(what) {
            return;
        }
        let writes = match what {
            Insert::Heading(_) | Insert::Bullets | Insert::Numbers | Insert::Tasks | Insert::Quote => self.mark_lines(what, cx),
            Insert::CodeBlock | Insert::MathBlock | Insert::Callout(_) | Insert::Divider => {
                self.insert_block(what, cx);
                true
            }
            Insert::Properties => {
                self.insert_properties(cx);
                true
            }
            Insert::Wrap(mark) => {
                self.toggle_wrap(mark, cx);
                return;
            }
            Insert::Link | Insert::WebLink | Insert::Picture | Insert::Tag => {
                self.insert_inline(what, cx);
                true
            }
        };
        if writes && self.selected.is_empty() {
            self.vim_start_insert(cx);
        }
        self.update_suggestions();
    }

    /// Says whether the line is still to be written.
    fn mark_lines(&mut self, kind: Insert, cx: &mut Context<Self>) -> bool {
        let (first, last) = (self.line_of(self.selected.start), self.line_of(self.selected.end));
        let single = first == last;
        // The title of a callout has to stay the first thing in its line.
        let title = |line: usize| {
            matches!(self.contexts[line].block, Block::Quote { callout: Some(_) }) && self.contexts[line].group.start == line
        };
        let lines: Vec<usize> = (first..=last)
            .filter(|line| single || !self.line_text(*line).trim().is_empty())
            .filter(|line| kind == Insert::Quote || !title(*line))
            .collect();
        let on = !lines.iter().all(|line| has(self.line_text(*line), kind));
        let (from, to) = (self.starts[first], self.line_end(last));
        let (mut new, mut selected) = (String::new(), self.selected.clone());
        let mut number = 0;
        for line in first..=last {
            if line > first {
                new.push('\n');
            }
            let text = self.line_text(line);
            // Lines that have it keep it as it is, such as a ticked task. Numbers are counted anew.
            if !lines.contains(&line) || on && kind != Insert::Numbers && has(text, kind) {
                new.push_str(text);
                continue;
            }
            number += 1;
            let (start, old) = marked(text, kind, on, number);
            if single {
                let place = |at: usize| from + start.len() + (at - from).saturating_sub(old);
                selected = place(selected.start)..place(selected.end);
            }
            new.push_str(&start);
            new.push_str(&text[old..]);
        }
        if new != self.text[from..to] {
            let end = from + new.len();
            self.replace(from..to, &new, false, cx);
            self.selected = if single { selected } else { from..end };
        }
        single && new[parts(&new).1..].trim().is_empty()
    }

    /// What has to come before and after a block placed under `line`, so that an empty line is on
    /// both sides.
    pub(crate) fn around_block(&self, line: usize) -> (&'static str, &'static str) {
        let blank =
            |line: Option<usize>| line.filter(|l| *l < self.starts.len()).is_none_or(|l| self.line_text(l).trim().is_empty());
        let before = match (blank(Some(line)), blank(line.checked_sub(1))) {
            (true, true) => "",
            (true, false) => "\n",
            _ => "\n\n",
        };
        (before, if line + 1 == self.starts.len() || !blank(Some(line + 1)) { "\n" } else { "" })
    }

    fn insert_block(&mut self, what: Insert, cx: &mut Context<Self>) {
        let (first, last) = (self.line_of(self.selected.start), self.line_of(self.selected.end));
        let selected = self.starts[first]..self.line_end(last);
        let plain = (first..=last).all(|line| self.contexts[line].block == Block::Normal);
        let inner = self.text[selected.clone()].to_string();
        let wraps = !self.selected.is_empty()
            && plain
            && what != Insert::Divider
            && !(what == Insert::MathBlock && inner.contains("$$"));
        let inner = if wraps { inner } else { String::new() };
        // Text and where the caret goes in it.
        let (block, caret) = match what {
            Insert::CodeBlock => {
                // Longer than any fence inside.
                let ticks = inner.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                let fence = "`".repeat(ticks.max(2) + 1);
                (format!("{fence}\n{inner}\n{fence}"), fence.len() + 1 + inner.len())
            }
            Insert::MathBlock => (format!("$$\n{inner}\n$$"), 3 + inner.len()),
            Insert::Callout(kind) => {
                let text = format!("> [!{kind}]\n> {}", inner.replace('\n', "\n> "));
                let end = text.len();
                (text, end)
            }
            // Dashes in the first line could begin the properties of the note.
            _ => (if last == 0 && inner.is_empty() && self.line_text(0).trim().is_empty() { "***" } else { "---" }.into(), 4),
        };
        let (range, before, after) = if wraps {
            let blank = |line: Option<usize>| line.is_none_or(|line| self.line_text(line).trim().is_empty());
            let next = Some(last + 1).filter(|line| *line < self.starts.len());
            let before = if blank(first.checked_sub(1)) { "" } else { "\n" };
            (selected, before, if next.is_none() || !blank(next) { "\n" } else { "" })
        } else {
            // Not into the middle of a quote.
            let line = match self.contexts[last].block {
                Block::Quote { .. } => self.contexts[last].group.end - 1,
                _ => last,
            };
            let (before, after) = self.around_block(line);
            (self.line_end(line)..self.line_end(line), before, after)
        };
        let at = range.start + before.len() + caret;
        self.replace(range, &format!("{before}{block}{after}"), false, cx);
        self.selected = at..at;
        self.reveal = Some(at);
    }

    fn insert_properties(&mut self, cx: &mut Context<Self>) {
        let at = match self.contexts.first() {
            // There already: go to the last one.
            Some(ctx) if ctx.block == Block::Front => self.line_end(ctx.group.end.saturating_sub(2)),
            _ => {
                self.replace(0..0, "---\ntags: \n---\n", false, cx);
                "---\ntags: ".len()
            }
        };
        self.selected = at..at;
        self.reveal = Some(at);
        cx.notify();
    }

    fn insert_inline(&mut self, what: Insert, cx: &mut Context<Self>) {
        self.vim_step_behind();
        let Range { start, end } = self.selected.clone();
        // Links stay within a line.
        let range = if self.text[start..end].contains('\n') { end..end } else { start..end };
        let inner = self.text[range.clone()].to_string();
        let web = inner.starts_with("https://") || inner.starts_with("http://");
        let (new, behind) = match what {
            Insert::Link => (format!("[[{inner}]]"), 2),
            Insert::Picture => (format!("![[{inner}]]"), 2),
            Insert::WebLink if web => (format!("[]({inner})"), inner.len() + 3),
            Insert::WebLink if inner.is_empty() => ("[]()".into(), 3),
            Insert::WebLink => (format!("[{inner}]()"), 1),
            _ => {
                let joined = self.text[..range.start].chars().next_back().is_some_and(|c| !c.is_whitespace());
                (format!("{}#{inner}", if joined { " " } else { "" }), 0)
            }
        };
        let at = self.input(range, &new, false, cx).end - behind;
        self.selected = at..at;
        self.reveal = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_change_their_marks() {
        let change = |line: &str, kind| {
            let (start, old) = marked(line, kind, !has(line, kind), 1);
            start + &line[old..]
        };
        assert_eq!(change("text", Insert::Heading(2)), "## text");
        assert_eq!(change("# text", Insert::Heading(2)), "## text");
        assert_eq!(change("## text", Insert::Heading(2)), "text");
        assert_eq!(change("#tag", Insert::Heading(1)), "# #tag");
        assert_eq!(change("  - text", Insert::Tasks), "  - [ ] text");
        assert_eq!(change("- [x] text", Insert::Numbers), "1. text");
        assert_eq!(change("> - text", Insert::Heading(3)), "> ### text");
        assert_eq!(change("- text", Insert::Quote), "> - text");
        assert_eq!(change("> - text", Insert::Quote), "- text");
        assert_eq!(change(">é", Insert::Quote), "é");
        assert_eq!(change("", Insert::Bullets), "- ");
    }
}
